import AppKit
import Foundation
import SwiftUI

/// Exercises real Git through the production Rust/Swift bridge and retained native discussion state.
/// --setup-only leaves a disposable catalog for a separate walkthrough of the rebuilt application.
@main
struct RepositoryWorkflowDriver {
    @MainActor
    static func main() async throws {
        _ = NSApplication.shared
        let fixture = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent(".build/git-worktree-validation-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: fixture, withIntermediateDirectories: true)
        let repository = fixture.appendingPathComponent("my repository")
        let state = fixture.appendingPathComponent("state")
        try FileManager.default.createDirectory(at: repository.appendingPathComponent(".specs/own-feature"), withIntermediateDirectories: true)
        try write("# My feature\n\nMy current work.\n", at: repository.appendingPathComponent(".specs/own-feature/README.md"))
        try FileManager.default.createDirectory(at: repository.appendingPathComponent(".specs/shared"), withIntermediateDirectories: true)
        try write("# Shared\n\nMain source.\n", at: repository.appendingPathComponent(".specs/shared/README.md"))
        try git(repository, ["init", "--initial-branch=dev"])
        try git(repository, ["add", "."]); try git(repository, ["commit", "-m", "Initial specs"])
        try git(repository, ["switch", "-c", "feature/theirs"])
        try FileManager.default.createDirectory(at: repository.appendingPathComponent(".specs/their-feature"), withIntermediateDirectories: true)
        try write("# Their feature\n\nA colleague's specification.\n", at: repository.appendingPathComponent(".specs/their-feature/README.md"))
        try write("# Shared\n\nTheir branch source.\n", at: repository.appendingPathComponent(".specs/shared/README.md"))
        try git(repository, ["add", "."]); try git(repository, ["commit", "-m", "Colleague spec"])
        try git(repository, ["switch", "dev"]); try git(repository, ["switch", "-c", "feature/mine"])
        // One workbench may hold a data directory, so seed it in a scope that ends before the model opens it.
        let added = try await { () async throws -> AddProjectResult in
            let setup = try await Workbench(dataDirectory: state.path, interface: "RepositoryWorkflowDriver setup")
            return try await setup.addProject(operationId: UUID().uuidString, path: repository.path, label: "My repository", trust: .trusted)
        }()
        if CommandLine.arguments.contains("--setup-only") {
            print("REPOSITORY_GUI_FIXTURE=\(fixture.path)")
            return
        }
        defer { try? FileManager.default.removeItem(at: fixture) }
        let model = WorkbenchViewModel(arguments: ["RepositoryWorkflowDriver", "--data-directory", state.path])
        await model.start()
        guard let source = model.catalog?.projects.first(where: { $0.id == added.projectId }),
              let own = source.specifications.first(where: { $0.relativePath == ".specs/own-feature" }),
              let workspace = model.conversations,
              let draftID = await workspace.newGlobalDiscussion(specificationID: own.id),
              let session = workspace.sessions[draftID] else { fatalError("Missing native fixture") }
        session.body = "Retained draft for my own feature"
        model.select(.specification(own.id))
        try await wait("initial reader") { model.documentSnapshot != nil }
        await model.repositories.refresh(project: source)
        guard model.repositories.snapshots[source.id]?.branch == "feature/mine" else { fatalError("Wrong original branch") }
        if CommandLine.arguments.contains("--ui-only") {
            try await checkRepositoryLayout(model: model, project: source)
            return
        }
        model.repositories.showCheckout(project: source, reference: "refs/heads/feature/theirs")
        try await wait("branch-specific spec preview") { model.repositories.branchPreview != nil }
        require(model.repositories.branchPreview?.relativePaths.contains(".specs/their-feature") == true, "Colleague spec in preview")
        require(!FileManager.default.fileExists(atPath: repository.appendingPathComponent(".specs/their-feature").path), "Preview must not checkout source")
        model.repositories.checkoutDraft?.selectedPaths = [".specs/their-feature"]
        model.repositories.checkoutDraft?.reference = "refs/heads/dev"
        await model.repositories.previewBranch()
        require(model.repositories.branchPreview?.reference == "refs/heads/dev", "Preview follows chosen source branch")
        require(model.repositories.branchPreview?.relativePaths.contains(".specs/their-feature") == false, "Previous branch specs disappear")
        require(model.repositories.checkoutDraft?.selectedPaths.isEmpty == true, "Branch change clears the previous spec subset")
        require(model.repositories.snapshots[source.id]?.branch == "feature/mine" && session.body == "Retained draft for my own feature", "Choosing a source branch preserves checkout and draft")
        model.repositories.checkoutDraft?.reference = "refs/heads/feature/theirs"
        await model.repositories.previewBranch()
        require(model.repositories.branchPreview?.relativePaths.contains(".specs/their-feature") == true, "Colleague preview restored")
        print("WORKTREE_SOURCE_BRANCH_PREVIEW_RESELECTION=PASS")
        if CommandLine.arguments.contains("--branch-selection-only") { return }
        model.repositories.checkoutDraft?.selectedPaths = [".specs/their-feature"]
        await model.repositories.submitCheckout()
        require(model.repositories.checkoutFailure == nil && model.repositories.checkoutDraft == nil, "Checkout completed")
        guard let opened = model.catalog?.projects.first(where: { $0.id != source.id }),
              let colleague = opened.specifications.first(where: { $0.relativePath == ".specs/their-feature" }) else { fatalError("Missing colleague worktree") }
        let target = URL(fileURLWithPath: opened.path)
        require(target.deletingLastPathComponent().path == state.appendingPathComponent("worktrees").path, "Worktree folder allocated automatically")
        require(model.visibleCatalog?.projects.first(where: { $0.id == opened.id })?.specifications.map(\.id) == [colleague.id], "Only chosen spec visible")
        require(model.selectedSpecification?.id == colleague.id && colleague.path.hasPrefix(target.path), "Selection bound to colleague worktree")
        require(model.repositories.snapshots[source.id]?.branch == "feature/mine", "My branch preserved")
        require(session.body == "Retained draft for my own feature" && session.saved.specificationId == own.id, "My draft preserved")
        print("BRANCH_SPEC_PREVIEW_AND_SELECTED_WORKTREE=PASS")
        guard let mainShared = source.specifications.first(where: { $0.relativePath == ".specs/shared" }),
              let theirShared = opened.specifications.first(where: { $0.relativePath == ".specs/shared" }) else { fatalError("Missing duplicated titles") }
        require(mainShared.id != theirShared.id, "Separate same-name spec identities")
        guard let runningWorkbench = model.workbench else { fatalError("Missing active bridge") }
        let mainText = try await runningWorkbench.readDocument(operationId: UUID().uuidString, specificationId: mainShared.id, relativePath: "README.md")
        let theirText = try await runningWorkbench.readDocument(operationId: UUID().uuidString, specificationId: theirShared.id, relativePath: "README.md")
        require(mainText.source.contains("Main source") && theirText.source.contains("Their branch source"), "Correct worktree source")
        model.repositories.showVisibility(project: source)
        model.repositories.visibilityDraft?.showAll = false
        model.repositories.visibilityDraft?.selectedPaths = [".specs/own-feature"]
        await model.repositories.saveVisibility()
        // The core admits one workbench per data directory, so verify the durable selections through the running core.
        let savedRows = try await runningWorkbench.projectSpecificationSelections()
        let savedSelections = Dictionary(uniqueKeysWithValues: savedRows.map { ($0.projectId, $0.relativePaths) })
        require(savedSelections[source.id] == [own.relativePath], "My spec subset restored")
        require(savedSelections[opened.id] == [colleague.relativePath], "Their subset restored")
        print("DISTINCT_SOURCE_AND_DURABLE_VISIBILITY=PASS")
        model.select(.specification(own.id))
        try await wait("return to original reader") { model.documentSnapshot?.specificationId == own.id }
        session.body = "Original comment"
        session.postComment()
        try await wait("original comment") { !session.isPosting && !session.messages.isEmpty }
        guard let message = session.messages.first else { fatalError("Missing posted comment") }
        session.edit(message)
        session.correctionText = "Unfinished correction"
        await model.repositories.refresh(project: source)
        await model.repositories.switchBranch(project: source, reference: "refs/heads/dev")
        require(model.repositories.failures[source.id] != nil, "Unsaved correction blocks checkout")
        let originalBranch = try git(repository, ["branch", "--show-current"])
        require(originalBranch.trimmingCharacters(in: .whitespacesAndNewlines) == "feature/mine", "Correction refusal keeps branch")
        session.editingMessage = nil
        try git(repository, ["branch", "-f", "dev", "feature/theirs"])
        await model.repositories.refresh(project: source)
        guard let current = model.catalog?.projects.first(where: { $0.id == source.id }) else { fatalError("Missing source project") }
        await model.repositories.switchBranch(project: current, reference: "refs/heads/dev")
        require(model.repositories.failures[source.id] == nil, "Switch to merged dev succeeds")
        require(model.repositories.snapshots[source.id]?.branch == "dev", "Dev branch visible")
        require(model.catalog?.projects.first(where: { $0.id == source.id })?.specifications.contains(where: { $0.relativePath == ".specs/their-feature" && $0.available }) == true, "Merged spec discovered in dev")
        require(model.visibleCatalog?.projects.first(where: { $0.id == source.id })?.specifications.count == 1, "Explicit subset retained after merge")
        require(session.messages.first?.body == "Original comment" && session.saved.specificationId == own.id, "Original discussion preserved")
        print("CHECKOUT_DRAFT_GUARD_AND_MERGE_RECONCILIATION=PASS")
        guard let deletionSource = model.catalog?.projects.first(where: { $0.id == source.id }),
              let targetDraftID = await workspace.newGlobalDiscussion(specificationID: colleague.id),
              let targetSession = workspace.sessions[targetDraftID] else { fatalError("Missing deletion discussion") }
        targetSession.body = "Keep this review after cleanup"
        targetSession.postComment()
        try await wait("worktree review saved") { !targetSession.isPosting && !targetSession.messages.isEmpty }
        guard let review = targetSession.messages.first else { fatalError("Missing review") }
        targetSession.edit(review)
        targetSession.correctionText = "Unfinished review correction"
        await model.repositories.refresh(project: deletionSource)
        await model.repositories.showDeletion(project: deletionSource, path: target.path)
        guard let deletion = model.repositories.deletionDraft else { fatalError("Missing deletion confirmation") }
        model.repositories.deletionDraft = nil
        await model.repositories.deleteWorktree(deletion)
        require(model.repositories.failures[source.id] != nil && FileManager.default.fileExists(atPath: target.path), "Correction blocks deletion")
        require(targetSession.correctionText == "Unfinished review correction", "Correction input retained")
        targetSession.editingMessage = nil
        targetSession.body = "Keep this unposted draft too"
        await model.repositories.showDeletion(project: deletionSource, path: target.path)
        guard let confirmed = model.repositories.deletionDraft else { fatalError("Missing refreshed deletion") }
        model.repositories.deletionDraft = nil
        await model.repositories.deleteWorktree(confirmed)
        require(model.repositories.failures[source.id] == nil, "Clean worktree deletion succeeds")
        require(!FileManager.default.fileExists(atPath: target.path), "Linked folder deleted")
        require(model.catalog?.projects.contains(where: { $0.id == opened.id }) == false, "Deleted project closed")
        require(model.repositories.snapshots[source.id]?.worktrees.contains(where: { $0.path == target.path }) == false, "Git list refreshed")
        require(targetSession.messages.first?.body == "Keep this review after cleanup", "Review history retained")
        require(targetSession.body == "Keep this unposted draft too", "Draft retained")
        let retainedDraft = try await runningWorkbench.readDraft(draftId: targetSession.saved.id)
        require(retainedDraft.body == "Keep this unposted draft too", "Draft durably flushed before deletion")
        let retainedBranch = try git(repository, ["rev-parse", "feature/theirs"])
        require(!retainedBranch.isEmpty, "Branch retained")
        print("WORKTREE_DELETION_DRAFT_GUARD_AND_HISTORY=PASS")
    }

    /// Mounts the full production split view and unified toolbar; checks Git never consumes title-bar space.
    @MainActor static func checkRepositoryLayout(model: WorkbenchViewModel, project: ProjectRow) async throws {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
            styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let hosting = NSHostingController(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        hosting.sizingOptions = [.minSize]
        window.contentViewController = hosting
        NSApp.setActivationPolicy(.regular)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        let output = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/git-ui-validation")
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        for (name, size, appearance) in [
            ("regular-light", NSSize(width: 1280, height: 820), NSAppearance.Name.aqua),
            ("compact-dark", NSSize(width: 900, height: 600), NSAppearance.Name.darkAqua)
        ] {
            window.appearance = NSAppearance(named: appearance)
            window.setContentSize(size)
            try await Task.sleep(for: .milliseconds(400))
            window.layoutIfNeeded()
            guard let toolbar = window.toolbar else { fatalError("Missing production toolbar") }
            require(!toolbar.items.contains { $0.view?.accessibilityIdentifier() == "repository-control" }, "Git stays outside the title bar")
            try capture(window, to: output.appendingPathComponent(name + ".png"))
            model.repositories.browserProjectID = project.id
            try await Task.sleep(for: .milliseconds(400))
            guard let popover = window.attachedSheet else {
                fatalError("Missing native Git sheet")
            }
            require(window.frame.contains(popover.frame), "Git sheet stays within the app window")
            try capture(popover, to: output.appendingPathComponent(name + "-git.png"))
            model.repositories.showCheckout(project: project, reference: "refs/heads/feature/theirs")
            try await wait("worktree sheet preview") { model.repositories.branchPreview != nil }
            try await Task.sleep(for: .milliseconds(300))
            require(window.attachedSheet === popover, "Checkout uses the same sheet without dismissal races")
            require(window.frame.contains(popover.frame), "Checkout sheet stays inside the app window")
            try capture(popover, to: output.appendingPathComponent(name + "-checkout.png"))
            model.repositories.checkoutDraft = nil
            model.repositories.browserProjectID = nil
            try await wait("Git sheet dismissal") { window.attachedSheet == nil }
        }
        print("REPOSITORY_SIDEBAR_AND_SHEET_LAYOUT=PASS")
        print("REPOSITORY_UI_EVIDENCE=\(output.path)")
    }

    @MainActor static func capture(_ window: NSWindow, to url: URL) throws {
        guard let content = window.contentView, let view = content.superview,
              let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { fatalError("Missing capture view") }
        view.cacheDisplay(in: view.bounds, to: bitmap)
        guard let bytes = bitmap.representation(using: .png, properties: [:]) else { fatalError("Missing PNG") }
        try bytes.write(to: url)
    }

    static func require(_ condition: Bool, _ message: String) { precondition(condition, message) }
    static func write(_ text: String, at url: URL) throws { try Data(text.utf8).write(to: url) }
    @discardableResult static func git(_ directory: URL, _ arguments: [String]) throws -> String {
        let process = Process(); process.executableURL = URL(fileURLWithPath: "/usr/bin/git")
        process.arguments = ["-c", "user.name=Peer Spec", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", "-C", directory.path] + arguments
        let pipe = Pipe(); process.standardOutput = pipe; process.standardError = pipe
        try process.run(); let output = pipe.fileHandleForReading.readDataToEndOfFile(); process.waitUntilExit()
        guard process.terminationStatus == 0 else { throw NSError(domain: "RepositoryWorkflow", code: 1, userInfo: [NSLocalizedDescriptionKey: String(decoding: output, as: UTF8.self)]) }
        return String(decoding: output, as: UTF8.self)
    }
    @MainActor static func wait(_ name: String, _ condition: @MainActor () -> Bool) async throws {
        for _ in 0..<200 { if condition() { return }; try await Task.sleep(for: .milliseconds(50)) }
        fatalError("Timed out: \(name)")
    }
}
