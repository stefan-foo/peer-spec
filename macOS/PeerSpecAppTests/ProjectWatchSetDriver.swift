import Foundation

/// Minimal generated-boundary shape consumed by the production watch adapter.
struct ProjectRow {
    let id: String
    var path: String
    let roots: [String]
}

/// Minimal generated-boundary shape consumed by the standalone source watch adapter.
struct SpecificationRow {
    let id: String
    let projectId: String?
    let path: String
    let available: Bool
}

/// Compiled CLI regression for project-contained native watch selection.
@main
struct ProjectWatchSetDriver {
    @MainActor
    static func main() async throws {
        let fileManager = FileManager.default
        let fixture = fileManager.temporaryDirectory.resolvingSymlinksInPath()
            .appendingPathComponent("peer-spec-watch-\(UUID().uuidString)", isDirectory: true)
        let project = fixture.appendingPathComponent("project", isDirectory: true)
        let outside = fixture.appendingPathComponent("outside", isDirectory: true)
        try fileManager.createDirectory(at: project, withIntermediateDirectories: true)
        try fileManager.createDirectory(at: outside, withIntermediateDirectories: true)
        defer { try? fileManager.removeItem(at: fixture) }

        let watchSet = ProjectWatchSet(fileManager: fileManager) { _ in }
        let row = ProjectRow(
            id: "project",
            path: project.path,
            roots: ["missing/specs"]
        )
        guard watchSet.watchPaths(for: row) == [project.path] else {
            fatalError("a missing nested location must watch its nearest project-contained ancestor")
        }

        let missing = project.appendingPathComponent("missing", isDirectory: true)
        try fileManager.createSymbolicLink(at: missing, withDestinationURL: outside)
        guard watchSet.watchPaths(for: row).isEmpty else {
            fatalError("an ancestor symlink must not expand the native watch scope")
        }

        let projectAlias = fixture.appendingPathComponent("project-alias", isDirectory: true)
        try fileManager.createSymbolicLink(at: projectAlias, withDestinationURL: project)
        var aliasedRow = row
        aliasedRow.path = projectAlias.path
        guard watchSet.watchPaths(for: aliasedRow).isEmpty else {
            fatalError("a symlinked project locator must not become watch authority")
        }

        let standalone = fixture.appendingPathComponent("standalone", isDirectory: true)
        try fileManager.createDirectory(at: standalone, withIntermediateDirectories: true)
        let standaloneWatches = StandaloneSpecificationWatchSet(fileManager: fileManager) { _ in }
        let standaloneRow = SpecificationRow(
            id: "standalone",
            projectId: nil,
            path: standalone.path,
            available: true
        )
        guard standaloneWatches.watchPaths(for: standaloneRow) == [standalone.deletingLastPathComponent().path] else {
            fatalError("an open standalone specification must register its source path")
        }
        let projectOwnedRow = SpecificationRow(
            id: "project-owned",
            projectId: "project",
            path: standalone.path,
            available: true
        )
        guard standaloneWatches.watchPaths(for: projectOwnedRow).isEmpty else {
            fatalError("project-owned specifications must not duplicate project watches")
        }

        try fileManager.removeItem(at: missing)
        var events = 0
        let activeWatch = ProjectWatchSet(fileManager: fileManager) { _ in events += 1 }
        activeWatch.replaceProjects([row])
        try await Task.sleep(for: .seconds(1))
        events = 0
        try Data("unrelated".utf8).write(to: project.appendingPathComponent("unrelated.swift"))
        try await Task.sleep(for: .seconds(1))
        guard events == 0 else { fatalError("ancestor watch must filter unrelated repository files") }
        try fileManager.createDirectory(at: missing.appendingPathComponent("specs"), withIntermediateDirectories: true)
        let deadline = ContinuousClock.now.advanced(by: .seconds(5))
        while events == 0, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        guard events > 0 else { fatalError("ancestor watch must detect creation of a configured root") }
        withExtendedLifetime(activeWatch) {}
        print("PROJECT_WATCH_SCOPE=PASS STANDALONE_SOURCE_WATCH=PASS UNRELATED_EVENTS_FILTERED=PASS MISSING_ROOT_CREATION=PASS")
    }
}
