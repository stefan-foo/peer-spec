import CoreServices
import Foundation

/// Owns the FSEvents stream for one project and coalesces changes before requesting a scan.
@MainActor
private final class ProjectDirectoryWatcher {
    let projectID: String
    let paths: [String]

    private let onChange: (String) -> Void
    // The stream address is stored as a Sendable integer so nonisolated deinit can close it safely.
    private var streamAddress: UInt?
    private var coalescingTask: Task<Void, Never>?

    init?(projectID: String, paths: [String], onChange: @escaping (String) -> Void) {
        guard !paths.isEmpty else { return nil }
        self.projectID = projectID
        self.paths = paths
        self.onChange = onChange

        var context = FSEventStreamContext(
            version: 0,
            info: Unmanaged.passUnretained(self).toOpaque(),
            retain: nil,
            release: nil,
            copyDescription: nil
        )
        let callback: FSEventStreamCallback = { _, info, _, _, _, _ in
            guard let info else { return }
            // The stream is bound to the main dispatch queue below, so this actor assertion is guaranteed.
            MainActor.assumeIsolated {
                Unmanaged<ProjectDirectoryWatcher>.fromOpaque(info)
                    .takeUnretainedValue()
                    .observedChange()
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
        coalescingTask = Task { [projectID, onChange] in
            do {
                try await Task.sleep(for: .milliseconds(300))
                guard !Task.isCancelled else { return }
                onChange(projectID)
            } catch {
                return
            }
        }
    }
}

/// Replaces per-project native watches whenever the authoritative catalog root configuration changes.
@MainActor
final class ProjectWatchSet {
    private var watchers: [String: ProjectDirectoryWatcher] = [:]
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
            if watchers[project.id]?.paths == paths { continue }
            watchers[project.id] = ProjectDirectoryWatcher(
                projectID: project.id,
                paths: paths,
                onChange: onChange
            )
        }
    }

    private func watchPaths(for project: ProjectRow) -> [String] {
        let projectURL = URL(fileURLWithPath: project.path, isDirectory: true).standardizedFileURL
        let configured = project.roots.map {
            projectURL.appendingPathComponent($0, isDirectory: true).standardizedFileURL
        }
        let existing = configured.compactMap { url in
            nearestExistingDirectory(url)
        }
        return Array(Set(existing)).sorted()
    }

    private func nearestExistingDirectory(_ requestedURL: URL) -> String? {
        var candidate = requestedURL
        while true {
            var isDirectory: ObjCBool = false
            if fileManager.fileExists(atPath: candidate.path, isDirectory: &isDirectory), isDirectory.boolValue {
                if let values = try? candidate.resourceValues(forKeys: [.isSymbolicLinkKey]),
                   values.isSymbolicLink != true {
                    return candidate.standardizedFileURL.path
                }
            }
            let parent = candidate.deletingLastPathComponent()
            if parent.path == candidate.path { return nil }
            candidate = parent
        }
    }
}
