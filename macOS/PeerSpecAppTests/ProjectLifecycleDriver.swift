import AppKit
import Foundation

/// Exercises native project actions and shared drafts through the production async bridge.
/// This proves persistence and lifecycle behavior; the separate control walkthrough proves UI interaction.
@main
struct ProjectLifecycleDriver {
    @MainActor
    static func main() async throws {
        _ = NSApplication.shared
        if CommandLine.arguments.contains("--location-completion-only") {
            try await LocationCompletionChecks.run()
            return
        }
        // Without an explicit directory the core chooses it; the app never computes a default.
        let defaultLaunch = try WorkbenchLaunchConfiguration(arguments: ["PeerSpec"])
        precondition(defaultLaunch.dataDirectory == nil)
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
        // The core allows one workbench per data directory, so seed it in a scope that ends before the model opens it.
        let (addedAlpha, addedBeta) = try await { () async throws -> (AddProjectResult, AddProjectResult) in
            let setup = try await Workbench(dataDirectory: storage, interface: "ProjectLifecycleDriver setup")
            return (try await setup.addProject(operationId: UUID().uuidString, path: alpha.path, label: "Alpha", trust: .trusted),
                    try await setup.addProject(operationId: UUID().uuidString, path: beta.path, label: "Beta", trust: .trusted))
        }()
        let model = WorkbenchViewModel(arguments: ["ProjectLifecycleDriver", "--data-directory", storage])
        await model.start()
        guard let core = model.workbench else { fatalError("model did not open the data directory: \(String(describing: model.storeRefusal))") }
        model.savePreferences(appearance: .dark, externalApplicationPath: "/Applications/TextEdit.app")
        try await waitUntil("preference persistence") { !model.isSavingPreferences }
        precondition(model.appearancePreference == .dark)
        let preferences = try await core.presentationPreferences()
        precondition(preferences.appearance == "dark")
        precondition(preferences.externalApplicationPath == "/Applications/TextEdit.app")
        precondition(FileManager.default.fileExists(atPath: fixture.appendingPathComponent("state/presentation.json").path))

        guard let project = model.catalog?.projects.first(where: { $0.id == addedAlpha.projectId }),
              let specification = project.specifications.first,
              let otherProject = model.catalog?.projects.first(where: { $0.id == addedBeta.projectId }),
              let otherSpecification = otherProject.specifications.first,
              let workspace = model.conversations else { fatalError("fixture catalog missing") }
        guard let draftID = await workspace.newGlobalDiscussion(specificationID: specification.id),
              let session = workspace.sessions[draftID],
              let otherDraftID = await workspace.newGlobalDiscussion(specificationID: otherSpecification.id),
              let otherSession = workspace.sessions[otherDraftID] else { fatalError("fixture drafts missing") }
        session.title = "Project discussion"
        session.body = "Original message"
        session.postComment()
        try await waitUntil("message submission") { !session.isPosting }
        guard let original = session.messages.first else { fatalError("fixture submission failed") }
        model.select(.document(specificationID: specification.id, relativePath: "README.md"))
        try await waitUntil("initial document") { model.documentSnapshot != nil }
        let documentKey = DocumentKey(specificationID: specification.id, relativePath: "README.md")
        model.setReadingPosition(CGPoint(x: 0, y: 120), for: documentKey, mode: .read)

        let initialSpecFolder = alpha.appendingPathComponent(".specs/example")
        let renamedSpecFolder = alpha.appendingPathComponent(".specs/renamed")
        try FileManager.default.moveItem(at: initialSpecFolder, to: renamedSpecFolder)
        try await waitUntil("filesystem specification name") { model.selectedSpecification?.title == "renamed" }
        model.showRenameSpecification(model.selectedSpecification ?? specification)
        model.renameSpecificationDraft?.title = "Pinned specification"
        await model.renameSpecification()
        guard model.renameSpecificationDraft == nil, model.renameSpecificationFailure == nil,
              model.selectedSpecification?.title == "Pinned specification" else {
            fatalError("manual specification rename failed")
        }
        try FileManager.default.moveItem(at: renamedSpecFolder, to: initialSpecFolder)
        try await waitUntil("manual name after filesystem rename") {
            model.selectedSpecification?.relativePath == ".specs/example"
        }
        guard model.selectedSpecification?.title == "Pinned specification",
              model.selectedSpecification?.id == specification.id,
              model.readingPosition(for: documentKey, mode: .read) == CGPoint(x: 0, y: 120) else {
            fatalError("filesystem rename lost the manual name, identity or reading position")
        }
        let reopenedNames = try await core.listCatalog()
        precondition(reopenedNames.projects.first { $0.id == project.id }?.specifications.first?.title == "Pinned specification")
        print("SPECIFICATION_FILESYSTEM_NAME_AND_MANUAL_OVERRIDE=PASS")

        let initialGeneration = model.documentGeneration
        let initialSnapshot = model.documentSnapshot
        let unrelatedFile = alpha.appendingPathComponent("source.swift")
        try Data("// unrelated repository change\n".utf8).write(to: unrelatedFile)
        try await Task.sleep(for: .seconds(2))
        guard model.documentGeneration == initialGeneration, !model.documentChangedOnDisk else {
            fatalError("unrelated repository changes must not reload the document or show a notice")
        }
        try Data("# Other document\n".utf8).write(to: alpha.appendingPathComponent(".specs/example/other.md"))
        try await waitUntil("background inventory refresh") { model.documents.contains { $0.relativePath == "other.md" } }
        guard model.documentSnapshot == initialSnapshot, model.documentGeneration == initialGeneration,
              !model.documentChangedOnDisk else { fatalError("another document changed the open reader") }
        model.reloadAcceptedSource(specificationID: specification.id, relativePaths: ["other.md"])
        try await Task.sleep(for: .milliseconds(100))
        guard model.documentSnapshot == initialSnapshot, model.documentGeneration == initialGeneration,
              model.readingPosition(for: documentKey, mode: .read) == CGPoint(x: 0, y: 120) else {
            fatalError("accepting changes to another file must preserve the open reader")
        }
        let openFile = alpha.appendingPathComponent(".specs/example/README.md")
        try Data("# Changed externally\n".utf8).write(to: openFile)
        try await waitUntil("external document notice") { model.documentChangedOnDisk }
        guard model.documentSnapshot == initialSnapshot, model.documentGeneration == initialGeneration else {
            fatalError("external edits replaced the displayed document before Reload")
        }
        model.reloadAcceptedSource(specificationID: specification.id, relativePaths: ["README.md"])
        try await waitUntil("accepted source reload") { model.documentSnapshot?.source == "# Changed externally\n" }
        guard !model.documentChangedOnDisk else { fatalError("Reload must clear the external-change notice") }
        try Data("# Project review\n\nRetained source.\n".utf8).write(to: openFile)
        try await waitUntil("restored document notice") { model.documentChangedOnDisk }
        model.sourceReveal = SourceRevealRequest(
            relativePath: "README.md", revision: "stale-reveal", startUtf8: 0, endUtf8: 1
        )
        model.reloadOpenDocument()
        try await waitUntil("restored document reload") { model.documentSnapshot == initialSnapshot }
        guard model.sourceReveal == nil else {
            fatalError("Reload must discard a stale source reveal without modifying its discussion anchor")
        }
        session.body = "Keep this unsent reply during project refresh."
        let refreshedSource = "# Refreshed project\n\nRetained source.\n"
        try Data(refreshedSource.utf8).write(to: openFile)
        model.sourceReveal = SourceRevealRequest(
            relativePath: "README.md", revision: "stale-reveal", startUtf8: 0, endUtf8: 1
        )
        model.refreshSelectedProject()
        try await waitUntil("manual project refresh adopts source") {
            model.documentSnapshot?.source == refreshedSource && !model.isLoadingDocument
        }
        guard model.sourceReveal == nil, !model.documentChangedOnDisk,
              session.body == "Keep this unsent reply during project refresh.",
              model.readingPosition(for: documentKey, mode: .read) == CGPoint(x: 0, y: 120) else {
            fatalError("Refresh Project must clear stale locations and preserve drafts and reading positions")
        }
        model.sourceReveal = SourceRevealRequest(
            relativePath: "README.md", revision: "stale-reveal", startUtf8: 0, endUtf8: 1
        )
        let refreshGeneration = model.documentGeneration
        model.refreshSelectedProject()
        try await waitUntil("manual refresh with unchanged source") {
            model.documentGeneration > refreshGeneration && !model.isLoadingDocument
        }
        guard model.sourceReveal == nil, model.documentSnapshot?.source == refreshedSource else {
            fatalError("Refresh Project must clear an obsolete location even when disk content is unchanged")
        }
        let retainedSelection = model.selection
        model.refreshProject(projectID: otherProject.id)
        guard model.documentGeneration == refreshGeneration + 1, model.selection == retainedSelection else {
            fatalError("Refreshing another project must preserve the current reader")
        }
        model.sourceReveal = SourceRevealRequest(
            relativePath: "README.md", revision: "stale-reveal", startUtf8: 0, endUtf8: 1
        )
        model.refreshProject(projectID: project.id)
        try await waitUntil("sidebar project refresh") { !model.isLoadingDocument }
        guard model.selection == retainedSelection, model.sourceReveal == nil else {
            fatalError("The sidebar Refresh action must preserve selection and clear stale locations")
        }
        print("MANUAL_PROJECT_SOURCE_REFRESH=PASS")
        try FileManager.default.removeItem(at: alpha.appendingPathComponent(".specs/example/other.md"))
        print("BACKGROUND_DOCUMENT_RELOAD=PASS")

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
        let afterRemoval = try await core.listCatalog()
        guard afterRemoval.projects.map(\.id) == [otherProject.id] else { fatalError("restart resurrected a removed project") }
        let retainedDraft = try await core.readDraft(draftId: draftID)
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
        let messages = try await core.listMessages(conversationId: conversationID, after: 0)
        guard messages.count == 1, messages[0].id == original.id,
              try String(contentsOf: openFile, encoding: .utf8) == refreshedSource else { fatalError("project actions changed history/source") }
        // The file-event source forwards every changed path below the directories it is told to watch; the core
        // decides what a path means.
        var observedPaths: [String] = []
        let stream = FileEventStream { observedPaths += $0 }
        let watchedRoot = alpha.appendingPathComponent(".specs").path
        guard stream.replacePaths([watchedRoot]) else { fatalError("the file-event stream did not start") }
        let watchedFile = alpha.appendingPathComponent(".specs/watch-probe.txt")
        try Data("before removal".utf8).write(to: watchedFile)
        try await waitUntil("watch event") { observedPaths.contains { $0.hasSuffix("watch-probe.txt") } }
        stream.replacePaths([])
        observedPaths = []
        try Data("after removal".utf8).write(to: watchedFile)
        try await Task.sleep(for: .seconds(1))
        guard observedPaths.isEmpty else { fatalError("a stopped file-event stream delivered a later event") }
        stream.replacePaths([watchedRoot])
        try Data("after reopening".utf8).write(to: watchedFile)
        try await waitUntil("watch event") { observedPaths.contains { $0.hasSuffix("watch-probe.txt") } }
        stream.replacePaths([])
        model.alert = nil
        let sourceRoot = alpha.appendingPathComponent(".specs")
        let parkedRoot = fixture.appendingPathComponent("parked-specs")
        try FileManager.default.moveItem(at: sourceRoot, to: parkedRoot)
        try await waitUntil("archive after root removal") {
            model.archivedSpecifications.contains(where: { $0.id == specification.id })
                && model.documentSnapshot == nil && !model.isLoadingDocuments
        }
        guard model.visibleCatalog?.projects.flatMap(\.specifications).contains(where: { $0.id == specification.id }) == false,
              model.catalog?.projects.first(where: { $0.id == project.id })?.warnings.isEmpty == true,
              model.documentFailure == nil, model.alert == nil,
              workspace.sessions[draftID]?.body == retainedDraft.body else {
            fatalError("filesystem removal left an error, live row or lost draft")
        }
        try FileManager.default.moveItem(at: parkedRoot, to: sourceRoot)
        try await waitUntil("return from archive") {
            model.selectedSpecification?.available == true && model.documentSnapshot?.specificationId == specification.id
        }
        guard !model.archivedSpecifications.contains(where: { $0.id == specification.id }),
              model.readingPosition(for: documentKey, mode: .read).y == 120 else {
            fatalError("return from archive lost identity or reading position")
        }
        let replacementDocument = sourceRoot.appendingPathComponent("example/design.md")
        try Data("# Design on another branch\n".utf8).write(to: replacementDocument)
        try FileManager.default.removeItem(at: sourceRoot.appendingPathComponent("example/README.md"))
        try await waitUntil("removed selected document") { model.documentSnapshot?.relativePath == "design.md" }
        guard model.documentFailure == nil, model.alert == nil else { fatalError("document removal left an error") }

        let standalone = fixture.appendingPathComponent("standalone")
        try FileManager.default.createDirectory(at: standalone, withIntermediateDirectories: true)
        try Data("# Standalone\n".utf8).write(to: standalone.appendingPathComponent("README.md"))
        await model.openSpecification(path: standalone.path)
        guard let standaloneID = model.selectedSpecification?.id else { fatalError("standalone missing") }
        let parkedStandalone = fixture.appendingPathComponent("parked-standalone")
        try FileManager.default.moveItem(at: standalone, to: parkedStandalone)
        try await waitUntil("standalone archive") { model.archivedSpecifications.contains(where: { $0.id == standaloneID }) }
        try FileManager.default.moveItem(at: parkedStandalone, to: standalone)
        try await waitUntil("standalone return") { model.selectedSpecification?.available == true && model.documentSnapshot?.specificationId == standaloneID }
        guard model.alert == nil, model.documentFailure == nil else { fatalError("standalone reconciliation left an error") }

        guard await workspace.prepareToClose() else { fatalError("fixture could not flush drafts") }
        print("NATIVE_PROJECT_RENAME_FILTER=PASS REMOVAL_CORRECTION_BLOCK=PASS REMOVAL_DRAFT_FLUSH=PASS REOPEN_IDENTITY_HISTORY=PASS PROJECT_ISOLATION=PASS WATCH_REMOVE_REOPEN=PASS ARCHIVE_RETURN_DRAFTS=PASS DELETED_DOCUMENT=PASS STANDALONE_ARCHIVE_RETURN=PASS")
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
