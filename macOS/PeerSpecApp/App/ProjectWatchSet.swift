import CoreServices
import Foundation

/// Owns one FSEvents stream and coalesces changes before notifying its native owner.
@MainActor
private final class DirectoryWatcher {
    let ownerID: String
    let paths: [String]
    let sourcePaths: [String]

    private let onChange: (String) -> Void
    // The stream address is stored as a Sendable integer so nonisolated deinit can close it safely.
    private var streamAddress: UInt?
    private var coalescingTask: Task<Void, Never>?

    init?(ownerID: String, paths: [String], sourcePaths: [String] = [], onChange: @escaping (String) -> Void) {
        guard !paths.isEmpty else { return nil }
        self.ownerID = ownerID
        self.paths = paths
        self.sourcePaths = sourcePaths
        self.onChange = onChange

        var context = FSEventStreamContext(
            version: 0,
            info: Unmanaged.passUnretained(self).toOpaque(),
            retain: nil,
            release: nil,
            copyDescription: nil
        )
        let callback: FSEventStreamCallback = { _, info, count, rawPaths, flags, _ in
            guard let info else { return }
            // The stream is bound to the main dispatch queue below, so this actor assertion is guaranteed.
            MainActor.assumeIsolated {
                let watcher = Unmanaged<DirectoryWatcher>.fromOpaque(info).takeUnretainedValue()
                // UseCFTypes makes rawPaths a borrowed CFArray for this callback's lifetime.
                guard let eventPaths = Unmanaged<CFArray>.fromOpaque(rawPaths).takeUnretainedValue() as? [String],
                      eventPaths.count == count else {
                    watcher.observedChange()
                    return
                }
                let lostEvents = FSEventStreamEventFlags(kFSEventStreamEventFlagMustScanSubDirs
                    | kFSEventStreamEventFlagUserDropped | kFSEventStreamEventFlagKernelDropped
                    | kFSEventStreamEventFlagRootChanged)
                let relevant = watcher.sourcePaths.isEmpty || (0..<count).contains { index in
                    if flags[index] & lostEvents != 0 { return true }
                    // Use the same lexical URL normalization on both sides; macOS reports
                    // /private/var events for locators Foundation may spell as /var.
                    let eventPath = URL(fileURLWithPath: eventPaths[index]).standardizedFileURL.path
                    return watcher.sourcePaths.contains { source in
                        let sourcePath = URL(fileURLWithPath: source).standardizedFileURL.path
                        return eventPath == sourcePath || eventPath.hasPrefix(sourcePath + "/")
                            || sourcePath.hasPrefix(eventPath + "/")
                    }
                }
                if relevant { watcher.observedChange() }
            }
        }
        let flags = FSEventStreamCreateFlags(
            kFSEventStreamCreateFlagWatchRoot
                | kFSEventStreamCreateFlagFileEvents
                | kFSEventStreamCreateFlagUseCFTypes
        )
        guard let stream = FSEventStreamCreate(
            nil,
            callback,
            &context,
            paths as CFArray,
            FSEventStreamEventId(kFSEventStreamEventIdSinceNow),
            0.3,
            flags
        ) else { return nil }
        streamAddress = UInt(bitPattern: stream)
        FSEventStreamSetDispatchQueue(stream, .main)
        guard FSEventStreamStart(stream) else {
            FSEventStreamInvalidate(stream)
            FSEventStreamRelease(stream)
            streamAddress = nil
            return nil
        }
    }

    deinit {
        coalescingTask?.cancel()
        if let streamAddress, let stream = OpaquePointer(bitPattern: streamAddress) {
            FSEventStreamStop(stream)
            FSEventStreamInvalidate(stream)
            FSEventStreamRelease(stream)
        }
    }

    private func observedChange() {
        coalescingTask?.cancel()
        coalescingTask = Task { [ownerID, onChange] in
            do {
                try await Task.sleep(for: .milliseconds(300))
                guard !Task.isCancelled else { return }
                onChange(ownerID)
            } catch {
                return
            }
        }
    }
}

/// Replaces per-project native watches whenever the authoritative catalog root configuration changes.
@MainActor
final class ProjectWatchSet {
    private var watchers: [String: DirectoryWatcher] = [:]
    private let onChange: (String) -> Void
    private let fileManager: FileManager

    init(fileManager: FileManager = .default, onChange: @escaping (String) -> Void) {
        self.fileManager = fileManager
        self.onChange = onChange
    }

    func replaceProjects(_ projects: [ProjectRow]) {
        let activeIDs = Set(projects.map(\.id))
        let removedIDs = watchers.keys.filter { !activeIDs.contains($0) }
        for projectID in removedIDs { watchers[projectID] = nil }

        for project in projects {
            let paths = watchPaths(for: project)
            let sources = project.roots.compactMap { root -> String? in
                guard let components = relativeComponents(root) else { return nil }
                return (project.path as NSString).appendingPathComponent(components.joined(separator: "/"))
            }.sorted()
            if watchers[project.id]?.paths == paths, watchers[project.id]?.sourcePaths == sources { continue }
            watchers[project.id] = DirectoryWatcher(
                ownerID: project.id,
                paths: paths,
                sourcePaths: sources,
                onChange: onChange
            )
        }
    }

    func watchPaths(for project: ProjectRow) -> [String] {
        guard let projectPath = verifiedDirectoryPath(project.path, fileManager: fileManager) else {
            return []
        }
        let projectURL = URL(fileURLWithPath: projectPath, isDirectory: true)
        let existing = project.roots.compactMap { root -> String? in
            guard let components = relativeComponents(root) else { return nil }
            return nearestExistingDirectory(
                below: projectURL,
                components: components
            )
        }
        return Array(Set(existing)).sorted()
    }

    private func relativeComponents(_ root: String) -> [String]? {
        let path = NSString(string: root)
        guard !path.isAbsolutePath else { return nil }
        let components = path.pathComponents
        guard !components.isEmpty,
              components.allSatisfy({ !$0.isEmpty && $0 != "." && $0 != ".." && $0 != "/" }) else {
            return nil
        }
        return components
    }

    private func nearestExistingDirectory(below projectURL: URL, components: [String]) -> String? {
        var current = projectURL
        for component in components {
            let candidate = current
                .appendingPathComponent(component, isDirectory: true)
                .standardizedFileURL
            guard isWithinProject(candidate, projectURL: projectURL) else { return nil }

            do {
                let attributes = try fileManager.attributesOfItem(atPath: candidate.path)
                guard attributes[.type] as? FileAttributeType == .typeDirectory else { return nil }
                let resolved = candidate.resolvingSymlinksInPath().standardizedFileURL
                guard resolved.path == candidate.path,
                      isWithinProject(resolved, projectURL: projectURL) else { return nil }
                current = candidate
            } catch {
                let error = error as NSError
                if (error.domain == NSCocoaErrorDomain
                    && (error.code == NSFileNoSuchFileError
                        || error.code == NSFileReadNoSuchFileError))
                    || (error.domain == NSPOSIXErrorDomain && error.code == 2) {
                    return current.path
                }
                return nil
            }
        }
        return current.path
    }

    private func isWithinProject(_ candidate: URL, projectURL: URL) -> Bool {
        let root = projectURL.standardizedFileURL.path
        let path = candidate.standardizedFileURL.path
        return path == root || path.hasPrefix(root == "/" ? "/" : root + "/")
    }

}

/// Watches registered standalone locators, including their immediate parent for removal and recreation.
/// Parent events only trigger a core check of those exact locators; no sibling source is enumerated.
@MainActor
final class StandaloneSpecificationWatchSet {
    private var watchers: [String: DirectoryWatcher] = [:]
    private let onChange: (String) -> Void
    private let fileManager: FileManager

    init(fileManager: FileManager = .default, onChange: @escaping (String) -> Void) {
        self.fileManager = fileManager
        self.onChange = onChange
    }

    func replaceSpecifications(_ specifications: [SpecificationRow]) {
        let groups = Dictionary(grouping: specifications.filter { $0.projectId == nil }) {
            watchPaths(for: $0)
        }
        let retained = Set(groups.keys.compactMap(\.first))
        for id in watchers.keys.filter({ !retained.contains($0) }) { watchers[id] = nil }
        for (paths, group) in groups {
            guard let parent = paths.first else { continue }
            let sources = Array(Set(group.map(\.path))).sorted()
            if watchers[parent]?.paths == paths, watchers[parent]?.sourcePaths == sources { continue }
            watchers[parent] = DirectoryWatcher(
                ownerID: parent, paths: paths, sourcePaths: sources, onChange: onChange
            )
        }
    }

    func watchPaths(for specification: SpecificationRow) -> [String] {
        guard specification.projectId == nil else { return [] }
        let parent = URL(fileURLWithPath: specification.path).deletingLastPathComponent().path
        if let path = verifiedDirectoryPath(parent, fileManager: fileManager) { return [path] }
        if let path = verifiedDirectoryPath(specification.path, fileManager: fileManager) { return [path] }
        return []
    }
}

private func verifiedDirectoryPath(_ path: String, fileManager: FileManager) -> String? {
    guard NSString(string: path).isAbsolutePath else { return nil }
    let url = URL(fileURLWithPath: path, isDirectory: true).standardizedFileURL
    guard let attributes = try? fileManager.attributesOfItem(atPath: url.path),
          attributes[.type] as? FileAttributeType == .typeDirectory else { return nil }
    let resolved = url.resolvingSymlinksInPath().standardizedFileURL
    guard resolved.path == url.path else { return nil }
    return url.path
}
