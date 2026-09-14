import AppKit
import Foundation

/// Exercises native project actions and shared drafts through the production async bridge.
/// This proves persistence and lifecycle behavior; the separate control walkthrough proves UI interaction.
@main
struct ProjectLifecycleDriver {
    @MainActor
    static func main() async throws {
        let fixture = FileManager.default.temporaryDirectory.resolvingSymlinksInPath()
            .appendingPathComponent("peer-spec-native-projects-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: fixture) }
        let alpha = fixture.appendingPathComponent("alpha")
        let beta = fixture.appendingPathComponent("beta")
        for project in [alpha, beta] {
            try FileManager.default.createDirectory(at: project.appendingPathComponent(".specs/example"), withIntermediateDirectories: true)
            try Data("# Project review\n\nRetained source.\n".utf8)
                .write(to: project.appendingPathComponent(".specs/example/README.md"))
        }
        let storage = fixture.appendingPathComponent("state").path
        let setup = try await Workbench(dataDirectory: storage)
        let addedAlpha = try await setup.addProject(path: alpha.path, label: "Alpha")
        let addedBeta = try await setup.addProject(path: beta.path, label: "Beta")
        let model = WorkbenchViewModel(arguments: ["ProjectLifecycleDriver", "--data-directory", storage])
        await model.start()
        guard let project = model.catalog?.projects.first(where: { $0.id == addedAlpha.projectId }),
              let specification = project.specifications.first,
              let otherProject = model.catalog?.projects.first(where: { $0.id == addedBeta.projectId }),
              let otherSpecification = otherProject.specifications.first,
              let workspace = model.conversations else { fatalError("fixture catalog missing") }
        guard let draftID = await workspace.newChat(specificationID: specification.id),
              let session = workspace.sessions[draftID],
              let otherDraftID = await workspace.newChat(specificationID: otherSpecification.id),
              let otherSession = workspace.sessions[otherDraftID] else { fatalError("fixture drafts missing") }
        session.title = "Project discussion"
        session.body = "Original message"
        session.send()
        try await waitUntil("message submission") { !session.isSending }
        guard let original = session.messages.first else { fatalError("fixture submission failed") }
        model.select(.document(specificationID: specification.id, relativePath: "README.md"))
        try await waitUntil("initial document") { model.documentSnapshot != nil }
        let documentKey = DocumentKey(specificationID: specification.id, relativePath: "README.md")
        model.setReadingPosition(CGPoint(x: 0, y: 120), for: documentKey, mode: .read)

        model.showRenameProject(project)
        model.renameProjectDraft?.label = "Renamed Alpha"
        await model.renameProject()
        guard model.catalog?.projects.first(where: { $0.id == project.id })?.label == "Renamed Alpha" else {
            fatalError("native Rename did not refresh the saved label")
        }
        model.setSearchQuery("renamed")
        try await waitUntil("renamed filter") { model.visibleCatalog?.projects.first?.label == "Renamed Alpha" }
        guard model.selectedSpecification?.id == specification.id else { fatalError("rename/filter lost source selection") }
        model.setSearchQuery("")

        session.edit(original)
        session.correctionText = "Unsaved correction"
        guard let renamed = model.catalog?.projects.first(where: { $0.id == project.id }) else { fatalError("renamed project missing") }
        guard !(await model.removeProject(renamed)) else { fatalError("removal discarded an unsaved correction") }
        guard session.correctionText == "Unsaved correction", !session.isClosing, !otherSession.isClosing,
              model.catalog?.projects.contains(where: { $0.id == project.id }) == true else {
            fatalError("blocked removal failed to restore editable project state")
        }
        session.editingMessage = nil
        session.body = "Last edit immediately before removal"
        otherSession.title = "Other project"
        otherSession.body = "Unrelated draft remains editable"
        model.alert = nil
        guard await model.removeProject(renamed) else { fatalError("native removal failed: \(String(describing: model.alert))") }
        guard model.catalog?.projects.map(\.id) == [otherProject.id], model.selection == nil,
              model.documentSnapshot == nil, !otherSession.isClosing else { fatalError("removal did not isolate affected presentation") }
        let reopened = try await Workbench(dataDirectory: storage)
        let afterRemoval = try await reopened.listCatalog()
        guard afterRemoval.projects.map(\.id) == [otherProject.id] else { fatalError("restart resurrected a removed project") }
        let retainedDraft = try await reopened.readDraft(draftId: draftID)
        guard retainedDraft.body == "Last edit immediately before removal",
              retainedDraft.conversationId == session.saved.conversationId else { fatalError("removal lost latest draft or identity") }

        model.addProjectDraft.path = alpha.path
        model.addProjectDraft.label = "Must not replace saved label"
        await model.addProject()
        guard let restored = model.catalog?.projects.first(where: { $0.id == project.id }),
              restored.label == "Renamed Alpha", restored.specifications.first?.id == specification.id,
              model.catalog?.projects.count == 2 else { fatalError("reopen duplicated or relabelled retained state") }
        model.select(.document(specificationID: specification.id, relativePath: "README.md"))
        try await waitUntil("reopened document") { model.documentSnapshot?.specificationId == specification.id }
        await workspace.load(specificationID: specification.id)
        guard workspace.sessions[draftID]?.body == retainedDraft.body,
              model.readingPosition(for: documentKey, mode: .read).y == 120 else { fatalError("reopen lost draft/reading position") }
        guard let conversationID = retainedDraft.conversationId else { fatalError("retained conversation missing") }
        let messages = try await reopened.listMessages(conversationId: conversationID, after: 0)
        guard messages.count == 1, messages[0].id == original.id,
              try String(contentsOf: alpha.appendingPathComponent(".specs/example/README.md"), encoding: .utf8) == "# Project review\n\nRetained source.\n" else { fatalError("project actions changed history/source") }
        var observedEvents = 0
        let watches = ProjectWatchSet { _ in observedEvents += 1 }
        watches.replaceProjects([restored])
        let watchedFile = alpha.appendingPathComponent(".specs/watch-probe.txt")
        try Data("before removal".utf8).write(to: watchedFile)
        try await waitUntil("watch event") { observedEvents > 0 }
        watches.replaceProjects([])
        observedEvents = 0
        try Data("after removal".utf8).write(to: watchedFile)
        try await Task.sleep(for: .seconds(1))
        guard observedEvents == 0 else { fatalError("removed project watch delivered a later event") }
        watches.replaceProjects([restored])
        try Data("after reopening".utf8).write(to: watchedFile)
        try await waitUntil("watch event") { observedEvents > 0 }
        watches.replaceProjects([])
        guard await workspace.prepareToClose() else { fatalError("fixture could not flush drafts") }
        print("NATIVE_PROJECT_RENAME_FILTER=PASS REMOVAL_CORRECTION_BLOCK=PASS REMOVAL_DRAFT_FLUSH=PASS REOPEN_IDENTITY_HISTORY=PASS PROJECT_ISOLATION=PASS WATCH_REMOVE_REOPEN=PASS")
    }

    @MainActor
    private static func waitUntil(_ stage: String, _ predicate: @MainActor () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(10))
        while !predicate() {
            guard ContinuousClock.now < deadline else { fatalError("native project action timed out: \(stage)") }
            try await Task.sleep(for: .milliseconds(10))
        }
    }
}
