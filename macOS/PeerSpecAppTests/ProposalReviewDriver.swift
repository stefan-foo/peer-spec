import AppKit
import SwiftUI

/// Mounts production suggestion rows against disposable captured proposals without a provider turn.
@main
@MainActor
struct ProposalReviewDriver {
    static func main() {
        let application = NSApplication.shared
        let delegate = ProposalReviewTestDelegate()
        application.delegate = delegate
        application.setActivationPolicy(.regular)
        withExtendedLifetime(delegate) { application.run() }
    }

    static func runChecks() async throws {
        // SwiftUI creates its Accessibility nodes only when a client requests the enhanced UI.
        NSApp.accessibilitySetValue(true, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--settings-feedback-only" {
            try await checkSettingsSaveFeedback(root: URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--agent-edits-only" {
            try await checkAutomaticEdits(root: URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        guard CommandLine.arguments.count == 5 else { fatalError("Pass two proposal fixtures, one paged history fixture and one completion fixture") }
        for (index, argument) in CommandLine.arguments.dropFirst().prefix(2).enumerated() {
            let root = URL(fileURLWithPath: argument)
            let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path)
            let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
            guard let draft = try await workbench.listDrafts(specificationId: spec.id, afterId: "").first else {
                fatalError("Missing fixture draft")
            }
            let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: AgentSettings(workbench: workbench))
            session.showSource = true
            await session.loadMessages(after: 0)
            guard let proposal = session.review.latestProposal, let originalMessage = session.messages.last else {
                fatalError("Missing fixture suggestion")
            }
            guard session.review.suggestions(after: originalMessage.id).map(\.proposalId) == [proposal.proposalId] else {
                fatalError("Suggestion is not attached to its publication message")
            }
            let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 780, height: 760),
                styleMask: [.titled], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: ConversationTranscript(session: session, compact: false, find: ConversationFind()))
            window.orderFront(nil)
            try await waitUntil { labels(window).contains("Accept") }
            try snapshot(window, name: "proposal-pending-\(index)")
            if index == 0 {
                let source = root.appendingPathComponent("spec/README.md")
                try Data("prefix\n# Original\r\nCafé 🚀\r\n".utf8).write(to: source)
                let preview = try await workbench.previewProposal(proposalId: proposal.proposalId)
                guard preview.changedPaths == ["README.md"], preview.acceptanceDigest != nil else {
                    fatalError("Same-file changes need a usable warned preview")
                }
                session.review.refresh(proposal)
                try await waitUntil { session.review.detail?.acceptanceDigest == preview.acceptanceDigest }
                try await waitUntil { labels(window).contains { $0.contains("Changed since this suggestion") } }
                try snapshot(window, name: "proposal-relocated")
                guard let block = preview.files.first?.blocks.first else { fatalError("Missing native block") }
                let blockButton = element(window, identifier: "accept-block-\(block.id)")
                guard let blockButton else { fatalError("Missing inline block acceptance") }
                _ = blockButton.perform(NSSelectorFromString("accessibilityPerformPress"))
                try await waitUntil { session.review.detail?.acceptedBlockCount == 1 && !session.review.isDeciding }
                guard session.review.latestProposal?.status == .pending,
                      try String(contentsOf: root.appendingPathComponent("spec/rules.yaml"), encoding: .utf8) == "enabled: false\n" else {
                    fatalError("Block acceptance applied another file")
                }
                try await waitUntil { labels(window).contains("Accept all") }
                try snapshot(window, name: "proposal-partial")
                guard let remaining = session.review.detail else { fatalError("Missing remaining preview") }
                session.review.decide(displayed: remaining, accept: true)
                try await waitUntil { !session.review.isDeciding }
                guard session.review.latestProposal?.status == .accepted,
                      try String(contentsOf: source, encoding: .utf8) == "prefix\n# Revised\r\nCafé 🚀\r\n" else {
                    fatalError("Native acceptance did not preserve the concurrent edit")
                }
            } else {
                session.body = "Continue with another approach"
                session.postComment()
                try await waitUntil { !session.isPosting }
                guard session.review.latestProposal?.status == .rejected,
                      session.messages.count == 2,
                      session.review.suggestions(after: originalMessage.id).count == 1,
                      session.review.suggestions(after: session.messages[1].id).isEmpty else {
                    fatalError("Continuation must reject and preserve suggestion placement")
                }
            }
            try await waitUntil { !labels(window).contains("Accept") && !labels(window).contains("Accept all") && !labels(window).contains("Reject") }
            let toggleID = "suggestion-toggle-\(proposal.proposalId)"
            try await waitUntil { label(element(window, identifier: toggleID))?.contains("Expand") == true }
            try snapshot(window, name: "proposal-collapsed-\(index)")
            let press = NSSelectorFromString("accessibilityPerformPress")
            guard let toggle = element(window, identifier: toggleID), toggle.responds(to: press) else {
                fatalError("History disclosure is not actionable")
            }
            _ = toggle.perform(press)
            try await waitUntil { label(element(window, identifier: toggleID))?.contains("Collapse") == true }
            guard !labels(window).contains("Accept"), !labels(window).contains("Reject") else {
                fatalError("Decided history must never regain decision controls")
            }
            window.close()
        }
        try await checkPagedReview(root: URL(fileURLWithPath: CommandLine.arguments[3]))
        try await checkUnopenedCompletion(root: URL(fileURLWithPath: CommandLine.arguments[4]))
        print("NATIVE_PROPOSAL_RELOCATION=PASS ACCEPTED_COLLAPSE=PASS CONTINUATION_REJECTION=PASS HISTORY_DISCLOSURE=PASS PAGED_REVIEW_REJECTION=PASS")
    }

    /// Exercises explicit saves in the mounted settings window using isolated storage and metadata discovery only.
    private static func checkSettingsSaveFeedback(root: URL) async throws {
        let model = WorkbenchViewModel(arguments: ["ProposalReviewDriver", "--data-directory", root.path])
        await model.start()
        guard let workbench = model.workbench, let settings = model.conversations?.agentSettings else {
            fatalError("Missing settings")
        }
        try await waitUntil { !settings.isDiscovering }
        guard let providerModel = settings.setup?.models.first, settings.setup?.available == true else {
            fatalError("Settings feedback checks require available local Codex metadata; no model turn is started")
        }
        settings.selectDefaultModel(providerModel.id)
        settings.selectDiagramRepairModel(providerModel.id)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 720, height: 480),
            styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: AppSettingsView(model: model))
        window.makeKeyAndOrderFront(nil)
        defer { window.close() }
        let press = NSSelectorFromString("accessibilityPerformPress")
        for section in ["Inline chat", "Capabilities", "Diagnostics", "Diagram repair"] {
            try await waitUntil { labels(window).contains(section) }
            guard let navigation = elements(window).first(where: { label($0) == section }) else {
                fatalError("Missing settings navigation")
            }
            _ = navigation.perform(press)
            try await waitUntil { element(window, identifier: "save-provider-settings") != nil }
            guard element(window, identifier: "settings-saved-confirmation") == nil else {
                fatalError("Another section retained a stale save confirmation")
            }
            _ = element(window, identifier: "save-provider-settings")?.perform(press)
            try await waitUntil { element(window, identifier: "settings-saved-confirmation") != nil }
            if section == "Diagram repair" {
                let saved = try await workbench.diagramRepairDefaults()
                guard saved?.model == providerModel.id else { fatalError("Diagram success preceded persistence") }
            } else {
                let saved = try await workbench.inlineChatDefaults()
                guard saved?.model == providerModel.id else { fatalError("Provider success preceded persistence") }
            }
            try snapshot(window, name: "settings-saved-\(section.lowercased().replacingOccurrences(of: " ", with: "-"))")
        }
        settings.diagramRepairReasoningEffort = ""
        try await waitUntil { element(window, identifier: "settings-saved-confirmation") == nil }
        settings.selectDiagramRepairModel(providerModel.id)
        try await waitUntil {
            attribute(element(window, identifier: "diagram-repair-reasoning"), "accessibilityValue") as? String
                == settings.diagramRepairReasoningEffort.capitalized
        }
        let repairFile = root.appendingPathComponent("diagram-repair-defaults.json")
        try FileManager.default.removeItem(at: repairFile)
        try FileManager.default.createDirectory(at: repairFile, withIntermediateDirectories: false)
        _ = element(window, identifier: "save-provider-settings")?.perform(press)
        try await waitUntil { settings.failure != nil }
        guard element(window, identifier: "settings-saved-confirmation") == nil else {
            fatalError("Failed write displayed a save confirmation")
        }
        try await waitUntil { labels(window).contains { $0.contains(settings.failure ?? "missing error") } }
        try snapshot(window, name: "settings-save-failed")
        try FileManager.default.removeItem(at: repairFile)
        _ = element(window, identifier: "save-provider-settings")?.perform(press)
        try await waitUntil { element(window, identifier: "settings-saved-confirmation") != nil }
        window.appearance = NSAppearance(named: .darkAqua)
        try await Task.sleep(for: .milliseconds(100))
        try snapshot(window, name: "settings-saved-dark")
        print("NATIVE_SETTINGS_SAVE_CONFIRMATION=PASS EDIT_INVALIDATION=PASS SECTION_INVALIDATION=PASS FAILED_WRITE=PASS RETRY=PASS")
    }

    /// Checks saved approval through the production bridge and mounted settings/transcript controls.
    private static func checkAutomaticEdits(root: URL) async throws {
        let storage = root.appendingPathComponent("state").path
        let model = WorkbenchViewModel(arguments: ["ProposalReviewDriver", "--data-directory", storage])
        await model.start()
        guard let workbench = model.workbench, let settings = model.conversations?.agentSettings else {
            fatalError("Missing automatic edit settings")
        }
        guard settings.editPreferencesLoaded, !settings.automaticallyApplyEdits else {
            fatalError("New settings must require review")
        }
        await settings.saveAutomaticEditApproval(true)
        guard settings.automaticallyApplyEdits, settings.editPreferencesFailure == nil else {
            fatalError("Automatic approval was not persisted")
        }
        model.savePreferences(appearance: .dark)
        try await waitUntil { !model.isSavingPreferences }
        try await workbench.saveInlineChatDefaults(defaults: InlineChatDefaults(model: "fixture", reasoningEffort: "high"))
        let reopened = try await Workbench(dataDirectory: storage)
        let reopenedSettings = AgentSettings(workbench: reopened)
        await reopenedSettings.loadConfiguration()
        guard reopenedSettings.automaticallyApplyEdits else { fatalError("Other settings or restart lost approval") }

        let settingsWindow = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 720, height: 480),
            styleMask: [.titled, .closable], backing: .buffered, defer: false)
        settingsWindow.isReleasedWhenClosed = false
        settingsWindow.contentView = NSHostingView(rootView: AppSettingsView(model: model))
        settingsWindow.makeKeyAndOrderFront(nil)
        try await waitUntil { labels(settingsWindow).contains("Agent edits") }
        guard let section = elements(settingsWindow).first(where: { label($0) == "Agent edits" }) else {
            fatalError("Missing edit approval section")
        }
        _ = section.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil { element(settingsWindow, identifier: "automatic-agent-edits") != nil }
        guard let toggle = element(settingsWindow, identifier: "automatic-agent-edits") else {
            fatalError("Missing auto approval toggle")
        }
        try snapshot(settingsWindow, name: "automatic-agent-edit-settings")
        _ = toggle.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil { !settings.automaticallyApplyEdits && !settings.isSavingEditPreferences }
        let savedApproval = try await reopened.agentEditPreferences()
        guard !savedApproval.automaticallyApply else { fatalError("Toggle did not save immediately") }
        guard let help = elements(settingsWindow).first(where: { label($0) == "Automatic agent edits help" }) else {
            fatalError("Missing automatic approval help")
        }
        _ = help.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil {
            NSApp.windows.contains { $0 != settingsWindow && $0.isVisible && labels($0).contains { $0.contains("Agent requests apply completed edits") } }
        }
        guard let helpWindow = NSApp.windows.first(where: {
            $0 != settingsWindow && $0.isVisible && labels($0).contains { $0.contains("Agent requests apply completed edits") }
        }) else { fatalError("Approval help did not open visibly") }
        try snapshot(helpWindow, name: "automatic-agent-edit-help")
        settingsWindow.close()

        let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
        guard let draft = try await workbench.listDrafts(specificationId: spec.id, afterId: "").first else {
            fatalError("Missing applied edit discussion")
        }
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: settings)
        await session.loadMessages(after: 0)
        guard session.review.latestProposal?.status == .accepted,
              try String(contentsOf: root.appendingPathComponent("spec/README.md"), encoding: .utf8).contains("Revised") else {
            fatalError("Automatic edit fixture did not apply source")
        }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 780, height: 760),
            styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: ConversationTranscript(session: session, compact: false, find: ConversationFind()))
        window.makeKeyAndOrderFront(nil)
        try await waitUntil { labels(window).contains("Expand applied changes, Accepted") }
        guard !labels(window).contains("Accept"), !labels(window).contains("Accept all") else {
            fatalError("Applied edits still request acceptance")
        }
        try snapshot(window, name: "automatic-agent-edit-transcript")
        window.close()

        guard let summary = session.review.latestProposal else { fatalError("Missing applied evidence") }
        let applied = try await workbench.previewProposal(proposalId: summary.proposalId)
        guard let editedFile = applied.files.first(where: { $0.relativePath == "README.md" }) else {
            fatalError("Missing applied source history")
        }
        let source = root.appendingPathComponent("spec/README.md")
        try Data(editedFile.beforeSource.utf8).write(to: source)
        let database = root.appendingPathComponent("state/workbench.sqlite")
        try sql(database, "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Running');")
        await model.openSpecification(path: root.appendingPathComponent("spec").path)
        model.selectDocument(path: "README.md")
        try await waitUntil { model.documentSnapshot?.source == editedFile.beforeSource }
        guard let workspace = model.conversations else { fatalError("Missing workspace") }
        await workspace.load(specificationID: spec.id)
        guard let active = workspace.sessions[draft.id], active.agent.hasActiveRun else {
            fatalError("Automatic edit completion was not observed")
        }
        let workbenchWindow = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        workbenchWindow.isReleasedWhenClosed = false
        workbenchWindow.toolbarStyle = .unified
        workbenchWindow.contentView = NSHostingView(rootView: WorkbenchView(model: model))
        workbenchWindow.makeKeyAndOrderFront(nil)
        try Data(editedFile.afterSource.utf8).write(to: source)
        try sql(database, "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Completed');")
        try await waitUntil { !active.agent.hasActiveRun && model.documentSnapshot?.source == editedFile.afterSource }
        try snapshot(workbenchWindow, name: "automatic-agent-edit-reader")
        workbenchWindow.close()
        print("AUTOMATIC_EDIT_APPROVAL_SETTINGS_RESTART_TRANSCRIPT_AND_READER=PASS")
    }

    /// Exercises the real completion poller while only the specification reader is mounted.
    private static func checkUnopenedCompletion(root: URL) async throws {
        let database = root.appendingPathComponent("state/workbench.sqlite")
        try sql(database, "CREATE TABLE fixture_proposals AS SELECT * FROM proposals; DELETE FROM proposals;")
        let model = WorkbenchViewModel(arguments: ["proposal-completion", "--data-directory", root.appendingPathComponent("state").path])
        await model.start()
        // Publish the fixture's active state only after startup recovery. No provider is launched.
        try sql(database, "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Running');")
        await model.openSpecification(path: root.appendingPathComponent("spec").path)
        model.selectDocument(path: "README.md")
        try await waitUntil { !model.isLoadingDocument && model.documentSnapshot != nil }
        guard let workspace = model.conversations, let specID = model.selectedSpecification?.id else { fatalError("Missing workbench") }
        await workspace.load(specificationID: specID)
        guard let session = workspace.sessions.values.first, let workbench = model.workbench else { fatalError("Missing session") }
        guard session.visibleEditorCount == 0, session.messages.isEmpty, session.review.latestProposal == nil,
              session.agent.hasActiveRun else { fatalError("Fixture conversation was opened or never observed") }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbar = NSToolbar(identifier: "proposal-workbench")
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        window.makeKeyAndOrderFront(nil)
        try await Task.sleep(for: .milliseconds(300))
        try sql(database, """
            BEGIN IMMEDIATE;
            INSERT INTO proposals SELECT * FROM fixture_proposals;
            INSERT INTO agent_result_receipts(run_id,digest,proposal_id) SELECT run_id,'fixture',id FROM proposals;
            UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Completed');
            COMMIT;
            """)
        try await waitUntil { session.review.latestProposal != nil && !session.messages.isEmpty }
        try await waitUntil { labels(window).contains("Accept") && labels(window).contains("Accept all") && labels(window).contains("Resolve") }
        guard session.visibleEditorCount == 0, workspace.unreadNotificationCount == 1 else { fatalError("Completion required opening its conversation") }
        try snapshot(window, name: "proposal-unopened-completion")
        window.setContentSize(NSSize(width: 900, height: 600))
        try await Task.sleep(for: .milliseconds(150))
        try snapshot(window, name: "proposal-unopened-narrow")
        guard let proposal = session.review.latestProposal else { fatalError("Missing proposal") }
        let preview = try await workbench.previewProposal(proposalId: proposal.proposalId)
        // An external edit between display and click must surface a readable application error.
        try Data("prefix\n# Original\r\nCafé 🚀\r\n".utf8).write(to: root.appendingPathComponent("spec/README.md"))
        session.review.decide(displayed: preview, accept: true)
        try await waitUntil { !session.review.isDeciding && session.review.failure != nil }
        guard session.review.failure?.contains("changed") == true else { fatalError("Application error is not actionable") }
        try await waitUntil { labels(window).contains { $0.contains("Decision not confirmed") } }
        try snapshot(window, name: "proposal-application-error")
        guard let refreshed = session.review.detail, let file = refreshed.files.first,
              let block = file.blocks.first else { fatalError("Missing refreshed block") }
        session.review.decide(displayed: refreshed, accept: true, block: (file.relativePath, block.id))
        try await waitUntil { !session.review.isDeciding && model.documentSnapshot?.source == "prefix\n# Revised\r\nCafé 🚀\r\n" }
        guard session.review.latestProposal?.status == .pending else { fatalError("One reader block accepted all files") }
        session.toggleResolution()
        try await waitUntil { session.conversation?.resolved == true && !session.isResolving }
        guard session.review.latestProposal?.status == .pending else { fatalError("Resolve accepted source") }
        session.review.decide(displayed: preview, accept: false)
        try await waitUntil { session.review.latestProposal?.status == .rejected && !session.review.isDeciding }
        try await waitUntil { !labels(window).contains("Accept all") }
        window.close()
        print("UNOPENED_COMPLETION=PASS INLINE_BLOCK=PASS ACCEPT_ALL=PASS INLINE_RESOLVE=PASS APPLICATION_ERROR=PASS READER_REFRESH=PASS")
    }

    /// Mutates only the disposable fixture database to model publication at a controlled boundary.
    private static func sql(_ database: URL, _ statement: String) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        process.arguments = [database.path, statement]
        try process.run()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { fatalError("Fixture database setup failed") }
    }

    private static func checkPagedReview(root: URL) async throws {
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path)
        let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
        guard let draft = try await workbench.listDrafts(specificationId: spec.id, afterId: "").first,
              let conversationID = draft.conversationId else { fatalError("Missing history fixture") }
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: AgentSettings(workbench: workbench))
        await session.loadMessages(after: 0)
        await session.review.load(conversationID: conversationID, nextPage: true)
        guard session.review.proposals.count == 52,
              let answer = session.messages.last, answer.actor == "codex:fixture",
              session.review.suggestions(after: answer.id).count == 52 else {
            fatalError("Retained suggestions must follow the agent answer")
        }
        let selected = session.review.proposals[50]
        session.review.show(selected)
        try await waitUntil { session.review.detail?.summary.proposalId == selected.proposalId }
        session.body = "Continue past these suggestions"
        session.postComment()
        try await waitUntil { !session.isPosting }
        guard session.review.proposals.count == 50,
              session.review.detail?.summary.proposalId == selected.proposalId,
              session.review.detail?.summary.status == .rejected,
              session.review.detail?.acceptanceDigest == nil else {
            fatalError("Detached review outside the refreshed page retained decision authority")
        }
        session.review.closeWindow()
    }

    private static func elements(_ window: NSWindow) -> [NSObject] {
        func collect(_ value: Any, depth: Int) -> [NSObject] {
            guard depth < 40, let node = value as? NSObject else { return [] }
            let children = attribute(node, "accessibilityChildren") as? [Any] ?? []
            return [node] + children.flatMap { collect($0, depth: depth + 1) }
        }
        return collect(window, depth: 0)
    }

    private static func labels(_ window: NSWindow) -> [String] {
        elements(window).compactMap { label($0) }
    }

    private static func element(_ window: NSWindow, identifier: String) -> NSObject? {
        elements(window).first { attribute($0, "accessibilityIdentifier") as? String == identifier }
    }

    private static func label(_ element: NSObject?) -> String? {
        attribute(element, "accessibilityLabel") as? String
            ?? attribute(element, "accessibilityValue") as? String
    }

    /// SwiftUI nodes implement AppKit's object-returning selectors without formal protocol conformance.
    private static func attribute(_ element: NSObject?, _ name: String) -> AnyObject? {
        let selector = NSSelectorFromString(name)
        guard let element, element.responds(to: selector) else { return nil }
        return element.perform(selector)?.takeUnretainedValue()
    }

    private static func snapshot(_ window: NSWindow, name: String) throws {
        guard let view = window.contentView,
              let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: bitmap)
        if let data = bitmap.representation(using: .png, properties: [:]) {
            try data.write(to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
                .appendingPathComponent(".build/\(name).png"))
        }
    }

    private static func waitUntil(line: UInt = #line, _ condition: @MainActor () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(12))
        while !condition() {
            if ContinuousClock.now >= deadline {
                for (index, window) in NSApplication.shared.windows.enumerated() {
                    try snapshot(window, name: "proposal-timeout-\(index)")
                    FileHandle.standardError.write(Data("Window \(index): \(labels(window))\n".utf8))
                }
                fatalError("Native proposal condition at line \(line) timed out")
            }
            try await Task.sleep(for: .milliseconds(50))
        }
    }
}

/// Starts mounted Accessibility checks after AppKit has completed its normal launch lifecycle.
@MainActor
private final class ProposalReviewTestDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        Task {
            do {
                try await ProposalReviewDriver.runChecks()
                NSApplication.shared.terminate(nil)
            } catch {
                fatalError("Native proposal regression failed: \(error)")
            }
        }
    }
}
