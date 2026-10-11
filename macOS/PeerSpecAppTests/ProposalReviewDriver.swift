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

    /// Recovery blockers explain only the actions the core offers, and every confirmation says what happens on disk.
    /// The values are built directly, so no interrupted operation or provider is needed.
    static func checkRecoveryBlockerPresentation() {
        func check(_ condition: Bool, _ name: String) {
            guard condition else { fatalError("Recovery blocker presentation: \(name)") }
        }
        let partial = RecoveryBlocker(
            scope: .specification(specificationId: "spec-1"),
            kind: .sourceOperation(operationId: "op-1", proposalId: "proposal-1", recovery: .partiallyApplied),
            diagnostic: "2 of 3 files were installed.", actions: [.complete, .revert, .abandon])
        check(partial.placement == .specification("spec-1") && partial.operationID == "op-1" && partial.identity == "op-1",
              "a source operation belongs to its specification and resolves by its operation")
        check(partial.message.hasPrefix("2 of 3 files were installed.") && partial.title == "Source change partly applied",
              "the core's diagnostic leads the message")
        check(partial.actions.map(\.label) == ["Complete", "Revert", "Abandon (keep files)"],
              "the three source actions use the specified names")
        check(partial.confirmation(for: .complete).contains("remaining files")
              && partial.confirmation(for: .revert).contains("original content")
              && partial.confirmation(for: .abandon).contains("without touching any file"),
              "each source confirmation names its effect on the files")
        check(RecoveryAction.revert.isDestructive && RecoveryAction.discard.isDestructive
              && !RecoveryAction.complete.isDestructive && !RecoveryAction.abandon.isDestructive,
              "only the actions that change files use the destructive role")
        let unobservable = RecoveryBlocker(
            scope: .specification(specificationId: "spec-1"),
            kind: .sourceOperation(operationId: "op-2", proposalId: nil, recovery: .unobservable),
            diagnostic: "The source operation record is missing.", actions: [.abandon])
        check(unobservable.title == "Source change needs a decision" && unobservable.actions == [.abandon],
              "an unobservable operation offers Abandon only")
        let creation = RecoveryBlocker(
            scope: .project(projectId: "project-1"),
            kind: .creation(operationId: "op-3", destination: "specs/new"),
            diagnostic: "The publish step failed.", actions: [.discard])
        check(creation.placement == .project("project-1") && creation.operationID == "op-3"
              && creation.confirmation(for: .discard).contains("only the generated README.md")
              && creation.confirmation(for: .discard).contains("specs/new"),
              "a failed creation is a project blocker whose Discard says what it removes")
        let unreadableCreation = RecoveryBlocker(
            scope: .project(projectId: "project-1"), kind: .creation(operationId: "op-4", destination: ""),
            diagnostic: "", actions: [.discard])
        check(unreadableCreation.confirmation(for: .discard).contains("every file exactly as found"),
              "an unreadable creation record keeps every file")
        let run = RecoveryBlocker(
            scope: .discussion(conversationId: "chat-1"), kind: .agentRun(runId: "run-1"),
            diagnostic: "The run lease could not be released.", actions: [])
        let queue = RecoveryBlocker(
            scope: .specification(specificationId: "spec-1"), kind: .queueActivation,
            diagnostic: "Queue activation failed.", actions: [])
        check(run.placement == .discussion("chat-1") && run.operationID == nil && run.pointsToActivity
              && queue.operationID == nil && queue.pointsToActivity && queue.identity == "queue-spec-1"
              && run.identity != queue.identity && run.actions.isEmpty && queue.actions.isEmpty,
              "agent-run and queue blockers offer no action and point to Activity")
        print("NATIVE_RECOVERY_BLOCKER_PRESENTATION=PASS")
    }

    /// An unverified property and an unsandboxed integration must remain explicit in the mounted matrix.
    private static func checkContainmentPresentation() async throws {
        let record = RunContainment(
            provider: .codex, operatingSystem: .macos, policyVersion: 2, probeVersion: 1,
            weakestLabel: .notSandboxed,
            properties: [
                PropertyRecord(toolClass: .fileTools, property: .deniedReads, enforcement: .unverified, residualRisk: nil, probed: false),
                PropertyRecord(toolClass: .shellCommands, property: .noNetwork, enforcement: .partial, residualRisk: .loopbackReachable, probed: true)
            ],
            integrations: [IntegrationRecord(integration: .mcpServers, state: .enabled, enforcement: .notSandboxed)])
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 680, height: 400),
                              styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: AgentContainmentMatrix(containment: record).padding())
        window.makeKeyAndOrderFront(nil)
        defer { window.close() }
        try await waitUntil { labels(window).contains("File tools · Denied reads: Unverified") }
        guard labels(window).contains("Not checked by the enforcement probe"),
              labels(window).contains("Shell commands · No network: Partial"),
              labels(window).contains("Residual risk: loopback network connections remain reachable."),
              labels(window).contains("MCP servers: Enabled · Not sandboxed"),
              !labels(window).contains(where: { $0.contains("OS enforced") }) else {
            fatalError("Containment presentation promoted unverified evidence or hid residual risk")
        }
        print("NATIVE_CONTAINMENT_MATRIX=PASS UNVERIFIED_REMAINS_EXPLICIT=PASS INTEGRATIONS_NOT_SANDBOXED=PASS")
    }

    static func runChecks() async throws {
        // SwiftUI creates its Accessibility nodes only when a client requests the enhanced UI.
        NSApp.accessibilitySetValue(true, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
        try await checkContainmentPresentation()
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--settings-feedback-only" {
            try await checkSettingsSaveFeedback(root: URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--editing-coordination-only" {
            try await checkEditingCoordination(root: URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--activity-startup-only" {
            try await checkActivityStartup(root: URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--activity-inline-only" {
            try await checkActivityInlineChanges(root: URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--sequential-run-now-only" {
            try await checkSequentialRunNow(root: URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        if CommandLine.arguments.count == 3, CommandLine.arguments[1] == "--agent-edits-only" {
            try await checkAutomaticEdits(root: URL(fileURLWithPath: CommandLine.arguments[2]))
            return
        }
        checkRecoveryBlockerPresentation()
        guard CommandLine.arguments.count == 5 else { fatalError("Pass two proposal fixtures, one paged history fixture and one completion fixture") }
        for (index, argument) in CommandLine.arguments.dropFirst().prefix(2).enumerated() {
            let root = URL(fileURLWithPath: argument)
            let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "ProposalReviewDriver")
            let changes = WorkbenchChanges(workbench: workbench)
            defer { changes.stop() }
            let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
            guard let draft = try await workbench.listDrafts(specificationId: spec.id, afterId: "").first else {
                fatalError("Missing fixture draft")
            }
            let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: AgentSettings(workbench: workbench, changes: changes))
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
                guard let remaining = session.review.presentation else { fatalError("Missing remaining preview") }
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

    /// Finds the native List table after SwiftUI has mounted its view hierarchy.
    private static func activityTable(_ inspector: NSWindow) -> NSTableView? {
        func table(in view: NSView) -> NSTableView? {
            if let table = view as? NSTableView { return table }
            return view.subviews.lazy.compactMap { table(in: $0) }.first
        }
        return inspector.contentView.flatMap { table(in: $0) }
    }

    /// Reads native row geometry; external Accessibility clients verify mouse hit testing separately.
    private static func activityRowFrame(_ job: EditingJob, inspector: NSWindow, activity: EditingActivityPresentation) -> NSRect? {
        let history = (activity.snapshot?.jobs ?? []).sorted { $0.submissionOrder > $1.submissionOrder }
        guard let table = activityTable(inspector), table.numberOfRows == history.count,
              let index = history.firstIndex(where: { $0.jobId == job.jobId }) else { return nil }
        let rect = table.rect(ofRow: index)
        guard rect.width > 0, rect.height > 0 else { return nil }
        return inspector.convertToScreen(table.convert(rect, to: nil))
    }

    /// Exercises the mounted native List's selection binding across reordering and retained history.
    private static func selectActivityRow(_ job: EditingJob, inspector: NSWindow, activity: EditingActivityPresentation) async throws {
        try await waitUntil { activityRowFrame(job, inspector: inspector, activity: activity) != nil }
        let history = (activity.snapshot?.jobs ?? []).sorted { $0.submissionOrder > $1.submissionOrder }
        guard let table = activityTable(inspector),
              let index = history.firstIndex(where: { $0.jobId == job.jobId }) else { fatalError("Missing mounted activity history row") }
        table.selectRowIndexes(IndexSet(integer: index), byExtendingSelection: false)
        try await waitUntil { activity.selection == job.jobId }
        try await waitUntil {
            element(inspector, identifier: "activity-go-to-chat") != nil
                && labels(inspector).contains { $0.contains(job.instruction) }
        }
    }

    /// Finds AppKit controls hosted in the content or native unified toolbar hierarchy.
    private static func nativeButton(_ window: NSWindow, identifier: String) -> NSButton? {
        func button(in view: NSView?) -> NSButton? {
            guard let view else { return nil }
            if let control = view as? NSButton, control.accessibilityIdentifier() == identifier { return control }
            return view.subviews.lazy.compactMap { button(in: $0) }.first
        }
        if let control = button(in: window.contentView?.superview ?? window.contentView) { return control }
        return window.toolbar?.items.lazy.compactMap { button(in: $0.view) }.first
    }

    private static func activityInspectorWindow() -> NSWindow? {
        NSApp.windows.first {
            $0 is NSPanel && $0.isVisible
                && nativeButton($0, identifier: "configure-activity-settings") != nil
        }
    }

    /// Opens the production Activity dropdown and verifies its placement below the native toolbar icon.
    private static func openActivityPopover(_ window: NSWindow, activity: EditingActivityPresentation) async throws -> NSWindow {
        try await waitUntil {
            guard let button = nativeButton(window, identifier: "agent-activity") else { return false }
            return activity.toolbarAnchor === button && button.window === window
        }
        guard let button = nativeButton(window, identifier: "agent-activity") else { fatalError("Missing native Activity toolbar control") }
        let triggerFrame = window.convertToScreen(button.convert(button.bounds, to: nil))
        button.performClick(nil)
        try await waitUntil { activity.isPresented && activityInspectorWindow() != nil }
        // AppKit publishes its popover panel before the presentation animation finishes positioning it.
        try await Task.sleep(for: .milliseconds(250))
        guard let inspector = activityInspectorWindow(), inspector != window,
              inspector.frame.maxY <= triggerFrame.minY + 12 else {
            let panels = NSApp.windows.filter { $0 is NSPanel && $0.isVisible }
                .map { "\(type(of: $0)): frame=\($0.frame), labels=\(labels($0))" }.joined(separator: "\n")
            FileHandle.standardError.write(Data("Activity placement: buttonFlipped=\(button.isFlipped), bounds=\(button.bounds), mainWindow=\(window.frame), screens=\(NSScreen.screens.map(\.visibleFrame))\n\(panels)\n".utf8))
            if let inspector = activityInspectorWindow() { try snapshotPopover(inspector, name: "editing-activity-placement-failure") }
            fatalError("Activity did not open below the toolbar icon: trigger=\(triggerFrame), popover=\(String(describing: activityInspectorWindow()?.frame))")
        }
        return inspector
    }

    private static func closeActivityPopover(_ activity: EditingActivityPresentation, line: UInt = #line) async throws {
        let previousPanel = activityInspectorWindow()
        activity.isPresented = false
        try await waitUntil(line: line) { previousPanel?.isVisible != true && activityInspectorWindow() == nil }
    }

    /// Checks the actual native settings popover window and placement relative to its button.
    private static func openActivityConfiguration(_ inspector: NSWindow) async throws -> NSWindow {
        try await waitUntil { nativeButton(inspector, identifier: "configure-activity-settings") != nil }
        guard let configure = nativeButton(inspector, identifier: "configure-activity-settings") else { fatalError("Missing mounted Activity settings button") }
        let triggerFrame = inspector.convertToScreen(configure.convert(configure.bounds, to: nil))
        configure.performClick(nil)
        try await waitUntil {
            NSApp.windows.contains { $0 is NSPanel && $0 != inspector && $0.isVisible && element($0, identifier: "save-worker-settings") != nil }
        }
        guard let configuration = NSApp.windows.first(where: { $0 is NSPanel && $0 != inspector && $0.isVisible && element($0, identifier: "save-worker-settings") != nil }) else {
            fatalError("Activity settings did not open a native overlay")
        }
        try await Task.sleep(for: .milliseconds(250))
        guard inspector.isVisible, labels(configuration).contains("Conflict handling"),
              configuration.frame.maxY <= triggerFrame.minY + 12 else {
            try snapshotPopover(configuration, name: "editing-settings-placement-failure")
            fatalError("Activity settings are missing or opened above the icon: trigger=\(triggerFrame), popover=\(configuration.frame)")
        }
        return configuration
    }

    private static func closeActivityConfiguration(_ configuration: NSWindow) async throws {
        guard let cancel = elements(configuration).first(where: { label($0) == "Cancel" }) else {
            fatalError("Activity settings cannot be cancelled")
        }
        _ = cancel.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil { !configuration.isVisible }
    }

    /// Exercises restored restart pauses with an intentionally missing provider. Only explicit Resume dispatches;
    /// the mounted production workbench then verifies the failed request and the retained Pause control.
    private static func checkActivityStartup(root: URL) async throws {
        let database = root.appendingPathComponent("state/workbench.sqlite")
        try sql(database, "UPDATE editing_specs SET paused=1,reason='Queue paused after restart';")
        let model = WorkbenchViewModel(arguments: ["activity-startup", "--data-directory", root.appendingPathComponent("state").path])
        await model.start()
        guard model.catalogFailure == nil, let workbench = model.workbench, let workspace = model.conversations else { fatalError("Startup failed before activating retained work") }
        await model.openSpecification(path: root.appendingPathComponent("spec").path)
        model.selectDocument(path: "README.md")
        guard let spec = model.selectedSpecification else { fatalError("Missing startup specification") }
        let activity = workspace.agentSettings.editingActivity(for: spec.id)
        try await waitUntil { model.documentSnapshot != nil && !model.isLoadingDocument }
        await activity.refresh()
        guard let held = activity.snapshot, held.paused, held.pauseReason == .restart,
              held.needsAttention, held.jobs.allSatisfy({ $0.state == .queued && !$0.run.status.isActive }) else {
            fatalError("Startup did not preserve the restart pause and waiting input")
        }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820), styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbar = NSToolbar(identifier: "editing-workbench")
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .aqua)
        window.contentView = NSHostingView(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        window.makeKeyAndOrderFront(nil)
        defer { NSApp.windows.forEach { $0.close() } }
        try await waitUntil { nativeButton(window, identifier: "agent-activity") != nil }
        let blocked = try await openActivityPopover(window, activity: activity)
        guard let resume = element(blocked, identifier: "toggle-editing-queue"), label(resume) == "Resume",
              element(blocked, identifier: "skip-blocked-requests") == nil,
              labels(blocked).contains("Queue paused after restart") else { fatalError("Restart Activity lacks its explicit Resume and reason") }
        activity.resume()
        try await waitUntil { !activity.isSaving && activity.snapshot?.paused == true && activity.snapshot?.jobs.first?.state == .failed }
        guard activity.snapshot?.pauseReason == .requestFailed,
              activity.snapshot?.jobs.first?.canRetry == true else { fatalError("Failed startup request lacks typed pause and Retry") }
        try snapshot(window, name: "activity-startup-error-workbench")
        try snapshotPopover(blocked, name: "activity-startup-error-light")
        activity.resume(continueAfterFailure: true)
        try await waitUntil { !activity.isSaving && activity.snapshot?.paused == true && activity.snapshot?.jobs.last?.state == .failed }
        activity.resume(continueAfterFailure: true)
        try await waitUntil { !activity.isSaving && activity.snapshot?.paused == false && activity.snapshot?.jobs.allSatisfy({ $0.state == .skipped }) == true }
        try await waitUntil { label(element(blocked, identifier: "toggle-editing-queue") ?? NSObject()) == "Pause" }
        guard activity.snapshot?.needsAttention == false else { fatalError("Settled queue retains its attention warning") }
        try snapshotPopover(blocked, name: "activity-startup-worker-active-light")
        try await closeActivityPopover(activity)
        await model.openSpecification(path: root.appendingPathComponent("another-spec").path)
        guard let other = model.selectedSpecification else { fatalError("Missing idle specification") }
        let idle = workspace.agentSettings.editingActivity(for: other.id)
        await idle.refresh()
        idle.selectMode(.sequentialSessions)
        try await waitUntil { !idle.isSaving && idle.snapshot?.effectiveMode == .sequentialSessions }
        guard idle.snapshot?.paused == false else { fatalError("Idle Activity restored paused") }
        window.setContentSize(NSSize(width: 900, height: 600))
        window.appearance = NSAppearance(named: .darkAqua)
        let active = try await openActivityPopover(window, activity: idle)
        guard let pause = element(active, identifier: "toggle-editing-queue"), label(pause) == "Pause",
              nativeButton(active, identifier: "configure-activity-settings") != nil,
              labels(active).contains("Agent sessions run in sequence") else {
            try snapshotPopover(active, name: "activity-startup-active-failure")
            fatalError("Active Activity loses Pause or adjacent settings: \(labels(active))")
        }
        try snapshot(window, name: "activity-startup-active-workbench-narrow")
        try snapshotPopover(active, name: "activity-startup-active-dark-narrow")
        try await closeActivityPopover(idle)
        guard try String(contentsOf: root.appendingPathComponent("spec/README.md"), encoding: .utf8) == "# Original\r\nCafé 🚀\r\n" else { fatalError("Startup error changed source") }
        try await workbench.stopAllAgents()
        print("NATIVE_ACTIVITY_STARTUP=PASS RESTART_HOLD=PASS EXPLICIT_RESUME=PASS ERROR_HOLD=PASS MANUAL_PAUSE=PASS SOURCE_UNCHANGED=PASS")
    }

    private static func checkEditingCoordination(root: URL) async throws {
        let database = root.appendingPathComponent("state/workbench.sqlite")
        try sql(database, "DELETE FROM agent_settings;")
        let model = WorkbenchViewModel(arguments: ["editing-coordination", "--data-directory", root.appendingPathComponent("state").path])
        await model.start()
        await model.openSpecification(path: root.appendingPathComponent("spec").path)
        model.selectDocument(path: "README.md")
        model.isChatVisible = true
        try await waitUntil { model.documentSnapshot != nil && !model.isLoadingDocument }
        guard let workspace = model.conversations, let workbench = model.workbench, let spec = model.selectedSpecification else { fatalError("Missing editing fixture workbench") }
        await workspace.load(specificationID: spec.id)
        guard let session = workspace.sessions.values.first(where: { $0.saved.specificationId == spec.id && $0.title != "Queued request" }) else { fatalError("Missing job origin") }
        workspace.selectDiscussion(specificationID: spec.id, draftID: session.id)
        await session.loadMessages(after: 0)
        let activity = workspace.agentSettings.editingActivity(for: spec.id)
        await activity.refresh()
        guard activity.snapshot?.effectiveMode == .singleWorker, activity.snapshot?.paused == true, activity.snapshot?.jobs.count == 2 else { fatalError("Startup lost the retained intervention hold") }
        session.composerMode = .proposeChanges
        session.body = "Explicit native worker request"
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820), styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbar = NSToolbar(identifier: "editing-workbench")
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        window.makeKeyAndOrderFront(nil)
        defer { NSApp.windows.forEach { $0.close() } }
        try await waitUntil { nativeButton(window, identifier: "agent-activity") != nil && labels(window).contains("Submit work") }
        guard !labels(window).contains("No changes were suggested") else { fatalError("Worker queue shows an unrelated prior no-change outcome") }
        try snapshot(window, name: "editing-workbench-wide")
        window.setContentSize(NSSize(width: 900, height: 600))
        try await Task.sleep(for: .milliseconds(200))
        guard let submit = element(window, identifier: "composer-mode"),
              let frame = submit.value(forKey: "accessibilityFrame") as? NSValue,
              frame.rectValue.width >= ("Submit work" as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize)]).width + 12 else { fatalError("Narrow composer truncates the worker Submit button") }
        try snapshot(window, name: "editing-workbench-narrow")
        let originalDraft = session.body
        guard let prepared = session.agent.latestRun, prepared.status == .completed,
              session.agent.outcome(for: prepared)?.action.intent == .prepareWorkerRequest else { fatalError("Missing validated handoff fixture") }
        guard element(window, identifier: "prepare-worker-request") == nil,
              element(window, identifier: "submit-worker-request") == nil,
              !labels(window).contains("Review worker request"), session.body == originalDraft else {
            fatalError("Single worker retains duplicate preparation controls or replaces the draft")
        }
        session.composerMode = .discuss
        session.composerMode = .note
        guard session.body == originalDraft, activity.snapshot?.jobs.count == 2 else {
            fatalError("Mode selection submitted or lost the draft")
        }
        session.composerMode = .proposeChanges
        guard session.body == originalDraft, activity.snapshot?.jobs.count == 2 else { fatalError("Mode selection submitted or lost the draft") }
        var inspector = try await openActivityPopover(window, activity: activity)
        guard let first = activity.snapshot?.jobs.first else { fatalError("Missing inspector history") }
        guard element(inspector, identifier: "spec-editing-mode") == nil else { fatalError("Activity can change Agent mode") }
        guard let queueToggle = element(inspector, identifier: "toggle-editing-queue"), label(queueToggle) == "Resume" else {
            fatalError("Paused Activity queue lacks its accessible Resume icon")
        }
        let chronological = (activity.snapshot?.jobs ?? []).sorted { $0.submissionOrder > $1.submissionOrder }
        for job in chronological + chronological.reversed() + chronological {
            try await selectActivityRow(job, inspector: inspector, activity: activity)
            let timestamp = job.submittedAt.map { ConversationSession.messageTimestamp($0).detail } ?? "Time unavailable"
            guard labels(inspector).contains(where: { $0.contains(timestamp) }) else { fatalError("Activity hides its date and time") }
        }
        let frames = chronological.compactMap { activityRowFrame($0, inspector: inspector, activity: activity) }
        guard frames.count == chronological.count, frames[0].midY > frames[1].midY else { fatalError("Activity is not newest first") }
        try await selectActivityRow(first, inspector: inspector, activity: activity)
        try await waitUntil { labels(inspector).contains("Edit queued request") }
        guard element(inspector, identifier: "activity-run-now") == nil,
              element(window, identifier: "editing-receipt-run-now") == nil else { fatalError("Single worker exposes independent Run now execution") }
        try snapshotPopover(inspector, name: "editing-activity-wide")
        guard !labels(inspector).contains("Agent mode help"),
              !labels(inspector).contains(where: { $0.hasPrefix("Agent mode:") }),
              labels(inspector).contains("A single worker runs submitted requests") else {
            fatalError("Activity retains its redundant mode explanation")
        }
        guard let earlier = element(inspector, identifier: "move-selected-edit-earlier"),
              let later = element(inspector, identifier: "move-selected-edit-later") else { fatalError("Missing queue arrows") }
        guard earlier.value(forKey: "accessibilityEnabled") as? Bool == false,
              later.value(forKey: "accessibilityEnabled") as? Bool == true else { fatalError("Queue arrows do not respect the queue boundary") }
        guard let earlierFrame = (earlier.value(forKey: "accessibilityFrame") as? NSValue)?.rectValue,
              let laterFrame = (later.value(forKey: "accessibilityFrame") as? NSValue)?.rectValue,
              let requestCount = element(inspector, identifier: "editing-request-count"),
              let countFrame = (requestCount.value(forKey: "accessibilityFrame") as? NSValue)?.rectValue,
              earlierFrame.maxX <= laterFrame.minX, laterFrame.maxX <= countFrame.minX,
              abs(laterFrame.midY - countFrame.midY) < 6 else {
            fatalError("Queue arrows are not adjacent to the Requests count")
        }
        _ = later.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil { !activity.isSaving && activity.snapshot?.jobs.last?.jobId == first.jobId }
        guard let current = activity.snapshot?.jobs.first(where: { $0.jobId == first.jobId }) else { fatalError("Missing moved request") }
        activity.revise(current, instruction: "Revised explicit instruction", requires: nil)
        try await waitUntil { !activity.isSaving && activity.snapshot?.jobs.contains { $0.instruction == "Revised explicit instruction" && $0.state == .queued } == true }
        guard let historical = activity.snapshot?.jobs.first(where: { $0.jobId == first.jobId }), historical.state == .skipped else { fatalError("Revision discarded original attribution") }
        for job in (activity.snapshot?.jobs ?? []).reversed() { try await selectActivityRow(job, inspector: inspector, activity: activity) }
        try await selectActivityRow(historical, inspector: inspector, activity: activity)
        try await selectActivityRow(historical, inspector: inspector, activity: activity)
        guard element(inspector, identifier: "move-selected-edit-earlier")?.value(forKey: "accessibilityEnabled") as? Bool == false,
              element(inspector, identifier: "move-selected-edit-later")?.value(forKey: "accessibilityEnabled") as? Bool == false else {
            fatalError("Historical selection can move a queued request")
        }
        let other = try await workbench.openSpecification(path: root.appendingPathComponent("another-spec").path)
        let otherActivity = workspace.agentSettings.editingActivity(for: other.id)
        await otherActivity.refresh()
        try await closeActivityPopover(activity)
        let settingsWindow = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 720, height: 480),
            styleMask: [.titled, .closable], backing: .buffered, defer: false)
        settingsWindow.isReleasedWhenClosed = false
        settingsWindow.contentView = NSHostingView(rootView: AppSettingsView(model: model))
        settingsWindow.makeKeyAndOrderFront(nil)
        try await waitUntil { labels(settingsWindow).contains("Agent edits") }
        guard let settingsSection = elements(settingsWindow).first(where: { label($0) == "Agent edits" }) else { fatalError("Missing Agent edits settings") }
        _ = settingsSection.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil { element(settingsWindow, identifier: "spec-editing-mode") != nil }
        guard !labels(settingsWindow).contains("Default agent mode") else { fatalError("Agent settings expose duplicate mode choices") }
        let workerControls = ["Worker context", "Fresh context after inactivity", "Worker model", "Worker reasoning"]
        let originalOptions = activity.snapshot?.options
        for mode in [EditingMode.sequentialSessions, .parallelSessions] {
            activity.selectMode(mode)
            try await waitUntil { !activity.isSaving && activity.snapshot?.selectedMode == mode }
            guard activity.snapshot?.effectiveMode == .singleWorker, activity.snapshot?.modeChangePending == true,
                  otherActivity.snapshot?.effectiveMode == .parallelSessions,
                  otherActivity.snapshot?.jobs.isEmpty == true,
                  !labels(settingsWindow).contains("Restart now"), !labels(settingsWindow).contains("Later") else {
                fatalError("Mode change interrupts retained work, changes another specification or requires app restart")
            }
            try await waitUntil {
                workerControls.allSatisfy { !labels(settingsWindow).contains($0) }
                    && labels(settingsWindow).contains(where: { $0.contains("Existing work will finish before switching") })
            }
            settingsWindow.orderOut(nil)
            window.makeKeyAndOrderFront(nil)
            inspector = try await openActivityPopover(window, activity: activity)
            guard !labels(inspector).contains("Worker context") else { fatalError("Pending session mode exposes worker context actions") }
            let configuration = try await openActivityConfiguration(inspector)
            guard workerControls.allSatisfy({ !labels(configuration).contains($0) }),
                  activity.snapshot?.options == originalOptions else {
                fatalError("Pending session mode exposes or discards retained worker options")
            }
            try snapshotPopover(configuration, name: "editing-pending-\(mode)-settings")
            try await closeActivityConfiguration(configuration)
            try await closeActivityPopover(activity)
            settingsWindow.makeKeyAndOrderFront(nil)
        }
        activity.selectMode(.singleWorker)
        try await waitUntil { !activity.isSaving && activity.snapshot?.selectedMode == .singleWorker }
        guard activity.snapshot?.effectiveMode == .singleWorker, activity.snapshot?.modeChangePending == false else { fatalError("Returning to the current mode changed retained work or kept its transition pending") }
        settingsWindow.close()
        activity.nextContext(compact: true)
        try await waitUntil { !activity.isSaving && activity.snapshot?.nextContextAction == "Compact" }
        guard activity.snapshot?.jobs.allSatisfy({ $0.run.status == .queued || $0.run.status == .stopped }) == true else { fatalError("Context controls dispatched a job") }
        for size in [NSSize(width: 700, height: 520), NSSize(width: 820, height: 620)] {
            activity.presentationSize = size
            window.setContentSize(size.width == 700 ? NSSize(width: 900, height: 600) : NSSize(width: 1280, height: 820))
            window.makeKeyAndOrderFront(nil)
            try await Task.sleep(for: .milliseconds(200))
            inspector = try await openActivityPopover(window, activity: activity)
            guard let historyBefore = activityRowFrame(historical, inspector: inspector, activity: activity) else {
                fatalError("Missing history before opening settings")
            }
            let configuration = try await openActivityConfiguration(inspector)
            try checkSettingsPickerAlignment(configuration)
            let workerControls = ["Worker context", "Fresh context after inactivity", "Worker model"]
            guard workerControls.allSatisfy({ labels(configuration).contains($0) }) else {
                fatalError("Single-worker settings hide worker controls")
            }
            guard let historyAfter = activityRowFrame(historical, inspector: inspector, activity: activity),
                  abs(historyBefore.minY - historyAfter.minY) <= 1,
                  abs(historyBefore.minX - historyAfter.minX) <= 1,
                  abs(historyBefore.width - historyAfter.width) <= 1,
                  abs(historyBefore.height - historyAfter.height) <= 1 else {
                fatalError("Opening Activity settings displaces the history")
            }
            let suffix = size.width == 700 ? "narrow" : "wide"
            try snapshotPopover(inspector, name: "editing-activity-\(suffix)-configured")
            try snapshotPopover(configuration, name: "editing-activity-\(suffix)-settings-popover")
            if size.width == 700 {
                _ = element(configuration, identifier: "save-worker-settings")?.perform(NSSelectorFromString("accessibilityPerformPress"))
                try await waitUntil { !activity.isSaving && !configuration.isVisible }
                guard inspector.isVisible, activity.failure == nil else { fatalError("Saving Activity settings closed the activity or failed to acknowledge the options") }
            } else {
                try await closeActivityConfiguration(configuration)
            }
            try await closeActivityPopover(activity)
        }
        guard let reuseOptions = activity.snapshot?.options else { fatalError("Missing worker context options") }
        var freshOptions = reuseOptions
        freshOptions.freshContext = true
        activity.saveOptions(freshOptions)
        try await waitUntil { !activity.isSaving && activity.snapshot?.options.freshContext == true }
        inspector = try await openActivityPopover(window, activity: activity)
        let freshConfiguration = try await openActivityConfiguration(inspector)
        guard labels(freshConfiguration).contains("Worker context"),
              !labels(freshConfiguration).contains("Fresh context after inactivity") else {
            fatalError("Fresh-each-job mode exposes an irrelevant inactivity timeout")
        }
        try await closeActivityConfiguration(freshConfiguration)
        try await closeActivityPopover(activity)
        activity.saveOptions(reuseOptions)
        try await waitUntil { !activity.isSaving && activity.snapshot?.options.freshContext == reuseOptions.freshContext }
        // An empty specification changes mode immediately, retaining independent presentation and settings.
        for (mode, serialized, description) in [
            (EditingMode.parallelSessions, "ParallelSessions", "Agent sessions run in parallel"),
            (EditingMode.sequentialSessions, "SequentialSessions", "Agent sessions run in sequence")
        ] {
            otherActivity.selectMode(mode)
            try await waitUntil { !otherActivity.isSaving && otherActivity.snapshot?.effectiveMode == mode && otherActivity.snapshot?.selectedMode == mode }
            guard otherActivity.snapshot?.modeChangePending == false else { fatalError("Empty specification mode change remains pending") }
            await model.openSpecification(path: root.appendingPathComponent("another-spec").path)
            try await waitUntil { model.selectedSpecification?.id == other.id && nativeButton(window, identifier: "agent-activity") != nil }
            let otherInspector = try await openActivityPopover(window, activity: otherActivity)
            guard labels(otherInspector).contains(description) else { fatalError("Missing mounted mode-specific Activity description") }
            guard !labels(otherInspector).contains("Worker context") else { fatalError("Independent sessions expose worker context commands") }
            let configuration = try await openActivityConfiguration(otherInspector)
            guard ["Worker context", "Fresh context after inactivity", "Worker model", "Worker reasoning"]
                .allSatisfy({ !labels(configuration).contains($0) }) else {
                fatalError("Independent sessions expose worker-only settings")
            }
            try snapshotPopover(configuration, name: "editing-activity-\(serialized)-settings-popover")
            try await closeActivityConfiguration(configuration)
            try await closeActivityPopover(otherActivity)
        }
        await model.openSpecification(path: root.appendingPathComponent("spec").path)
        model.selectDocument(path: "README.md")
        workspace.selectDiscussion(specificationID: spec.id, draftID: session.id)
        model.isChatVisible = true
        try await waitUntil { model.selectedSpecification?.id == spec.id && model.documentSnapshot != nil && !model.isLoadingDocument }
        // Startup metadata discovery uses the installed provider without any model turn.
        try await waitUntil { !workspace.agentSettings.isDiscovering }
        guard let providerModel = workspace.agentSettings.setup?.models.first else { fatalError("Worker submission check requires installed provider metadata") }
        // Discovery alone does not configure the core. Save the fixture's provider choice before asking
        // composer_state for admission advice; the paused queue ensures no model turn starts.
        workspace.agentSettings.modelID = providerModel.id
        workspace.agentSettings.reasoningEffort = providerModel.defaultReasoningEffort
        guard await workspace.agentSettings.configure() else {
            fatalError("Worker submission requires saved provider settings: \(workspace.agentSettings.failure ?? "no failure")")
        }
        session.selectModel(providerModel.id)
        session.selectReasoningEffort(providerModel.defaultReasoningEffort)
        try await waitUntil { !session.isSaving }
        await session.refreshComposerState()
        guard session.canSubmitComposerMessage else { fatalError("Worker fixture is not ready to submit: \(session.composerSendHelp)") }
        let count = activity.snapshot?.jobs.count
        session.activateComposerAction()
        try await waitUntil { !session.isPosting && !session.isAdmittingAgentAction && session.body.isEmpty }
        await activity.refresh()
        guard !session.canSubmitComposerMessage else { fatalError("Empty worker composer can resubmit an old comment") }
        session.activateComposerAction()
        guard activity.snapshot?.jobs.count == (count ?? 0) + 1, activity.snapshot?.paused == true, !session.agent.hasActiveRun else { fatalError("Worker submission started a personal agent or failed durable admission") }
        let submitted = activity.snapshot?.jobs.last { $0.conversationId == session.saved.conversationId && $0.state == .queued }
        guard submitted?.instruction == originalDraft else { fatalError("Submission changed the attributed instruction") }
        window.setContentSize(NSSize(width: 1280, height: 820))
        try await waitUntil { labels(window).contains("Show activity") }
        try snapshot(window, name: "editing-worker-receipt")
        window.setContentSize(NSSize(width: 900, height: 600))
        try await Task.sleep(for: .milliseconds(200))
        guard let submit = element(window, identifier: "composer-mode"),
              let frame = submit.value(forKey: "accessibilityFrame") as? NSValue,
              frame.rectValue.width >= ("Submit work" as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize)]).width + 12 else { fatalError("Loaded model controls truncate worker Submit") }
        try snapshot(window, name: "editing-worker-receipt-narrow")
        let retainedDraft = "Keep this other chat draft"
        session.body = retainedDraft
        guard activity.snapshot?.jobs.count == (count ?? 0) + 1 else { fatalError("Editing a draft submitted work") }
        try snapshot(window, name: "editing-worker-draft")
        guard let document = model.documentSnapshot,
              let inlineID = await workspace.newDiscussion(snapshot: document, range: NSRange(location: 2, length: 8)),
              let inline = workspace.sessions[inlineID] else { fatalError("Missing inline chat fixture") }
        inline.body = "Refine this attached passage"
        inline.composerMode = .proposeChanges
        inline.selectModel(providerModel.id)
        inline.selectReasoningEffort(providerModel.defaultReasoningEffort)
        inline.activateComposerAction()
        try await waitUntil { !inline.isPosting && !inline.isAdmittingAgentAction && inline.saved.conversationId != nil }
        await activity.refresh()
        guard let inlineJob = activity.snapshot?.jobs.first(where: { $0.conversationId == inline.saved.conversationId }) else { fatalError("Inline worker receipt missing") }
        activity.show(jobID: inlineJob.jobId)
        try await waitUntil { activity.isPresented && activityInspectorWindow() != nil }
        guard let inlineInspector = activityInspectorWindow() else { fatalError("Programmatic Activity did not open its anchored dropdown") }
        inspector = inlineInspector
        try await waitUntil {
            element(inspector, identifier: "activity-go-to-chat") != nil
                && labels(inspector).contains { $0.contains(inlineJob.instruction) }
        }
        _ = element(inspector, identifier: "activity-go-to-chat")?.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil { model.focusedDiscussionID == inline.id && !model.isChatVisible }
        guard session.body == retainedDraft else { fatalError("Go to chat discarded the other chat's draft") }
        try snapshot(window, name: "editing-go-to-inline-chat")
        guard try String(contentsOf: root.appendingPathComponent("spec/README.md"), encoding: .utf8) == "# Original\r\nCafé 🚀\r\n" else { fatalError("Native queue checks changed canonical source") }
        try await closeActivityPopover(activity)
        while let queued = activity.snapshot?.jobs.first(where: { $0.state == .queued }) {
            activity.remove(queued)
            try await waitUntil { !activity.isSaving && activity.snapshot?.jobs.first(where: { $0.jobId == queued.jobId })?.state == .skipped }
        }
        guard let cancelledView = activity.snapshot, cancelledView.paused,
              !cancelledView.jobs.contains(where: { $0.run.status.isActive }) else { fatalError("Cancelling queued requests must preserve an intervention hold") }
        inspector = try await openActivityPopover(window, activity: activity)
        guard element(inspector, identifier: "show-blocked-request") == nil,
              element(inspector, identifier: "skip-blocked-requests") == nil,
              !labels(inspector).contains("A cancelled request blocks the queue") else { fatalError("Cancelled requests must not present a blocking queue warning") }
        try snapshotPopover(inspector, name: "editing-activity-cancelled-history")
        try await closeActivityPopover(activity)
        // Failure still requires an explicit decision; it is distinct from user cancellation.
        guard let failed = cancelledView.jobs.first(where: { $0.state == .skipped }) else { fatalError("Missing retained removal history") }
        try sql(database, "BEGIN; UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Failed') WHERE id='\(failed.jobId)'; UPDATE editing_jobs SET state='Failed',version=version+1 WHERE id='\(failed.jobId)'; UPDATE editing_specs SET reason='Predecessor needs attention: Failed',revision=revision+1 WHERE specification_id='\(spec.id)'; COMMIT;")
        await activity.refresh()
        inspector = try await openActivityPopover(window, activity: activity)
        try await selectActivityRow(failed, inspector: inspector, activity: activity)
        try await waitUntil { element(inspector, identifier: "activity-retry") != nil }
        let jobsBeforeRetry = Set(activity.snapshot?.jobs.map(\.jobId) ?? [])
        _ = element(inspector, identifier: "activity-retry")?.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil {
            !activity.isSaving && activity.snapshot?.jobs.contains(where: { !jobsBeforeRetry.contains($0.jobId) && $0.state == .failed }) == true
        }
        guard let retried = activity.snapshot?.jobs.first(where: { !jobsBeforeRetry.contains($0.jobId) }),
              retried.instruction == failed.instruction,
              activity.snapshot?.jobs.first(where: { $0.jobId == failed.jobId })?.state == .skipped,
              activity.snapshot?.pauseReason == .requestFailed else { fatalError("Retry lost captured input or did not settle as a new admission") }
        try await closeActivityPopover(activity)
        guard let blockedView = activity.snapshot else { fatalError("Missing failed queue snapshot") }
        let blockers = blockedView.jobs.filter { $0.mode != .parallelSessions && [.failed, .rejected, .needsClarification].contains($0.state) }
        guard let firstBlocker = blockers.first else { fatalError("Missing failed queue blocker") }
        inspector = try await openActivityPopover(window, activity: activity)
        try await waitUntil { element(inspector, identifier: "show-blocked-request") != nil && element(inspector, identifier: "skip-blocked-requests") != nil }
        guard !labels(inspector).contains("An earlier request needs attention"),
              !labels(inspector).contains("Continue independent work"),
              labels(inspector).contains(blockers.count == 1 ? "Skip and resume" : "Skip \(blockers.count) and resume") else { fatalError("Paused queue hides the requests and consequences of resuming") }
        _ = element(inspector, identifier: "show-blocked-request")?.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil {
            activity.selection == firstBlocker.jobId && element(inspector, identifier: "activity-go-to-chat") != nil
                && labels(inspector).contains { $0.contains(firstBlocker.instruction) }
                && activityRowFrame(firstBlocker, inspector: inspector, activity: activity) != nil
        }
        try await Task.sleep(for: .milliseconds(100))
        try snapshotPopover(inspector, name: "editing-activity-blocked-queue")
        _ = element(inspector, identifier: "skip-blocked-requests")?.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil {
            !activity.isSaving && activity.snapshot?.paused == false
                && activity.snapshot?.jobs.filter { blockers.map(\.jobId).contains($0.jobId) }.allSatisfy { $0.state == .skipped } == true
        }
        guard activity.snapshot?.jobs.contains(where: { $0.state == .queued || $0.run.status.isActive }) == false,
              try String(contentsOf: root.appendingPathComponent("spec/README.md"), encoding: .utf8) == "# Original\r\nCafé 🚀\r\n" else { fatalError("Skipping blockers dispatched work or changed source") }
        try await closeActivityPopover(activity)
        print("Native editing coordination checks passed")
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
        for section in ["Inline chat", "Agent edits", "Diagram repair"] {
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
                guard saved?.model.modelId == providerModel.id else { fatalError("Diagram success preceded persistence") }
            } else if section == "Inline chat" {
                let saved = try await workbench.inlineChatDefaults()
                guard saved?.model.modelId == providerModel.id else { fatalError("Provider success preceded persistence") }
            }
            try checkSettingsPickerAlignment(window, minimumMenuCount: section == "Agent edits" ? 1 : 2)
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
        // Simple toggles persist independently and must not commit another page's model draft.
        settings.defaultModelID = "unsaved-default-model"
        let oldConfiguration = try await workbench.agentConfiguration()
        let oldDefaults = try await workbench.inlineChatDefaults()
        for (section, title) in [("Capabilities", "MCP servers"), ("Capabilities", "Plugins"), ("Capabilities", "Skills"), ("Diagnostics", "Debug diagnostics")] {
            guard let navigation = elements(window).first(where: { label($0) == section }) else { fatalError("Missing toggle navigation") }
            _ = navigation.perform(press)
            try await waitUntil { labels(window).contains(title) }
            guard element(window, identifier: "save-provider-settings") == nil else { fatalError("Independent toggles require Save") }
            guard let toggle = elements(window).first(where: { label($0) == title && ["AXCheckBox", "AXButton", "AXSwitch"].contains(attribute($0, "accessibilityRole") as? String ?? "") }) else { fatalError("Missing preference toggle: \(title)") }
            let previous = attribute(toggle, "accessibilityValue") as? NSNumber
            _ = toggle.perform(press)
            try await waitUntil { attribute(toggle, "accessibilityValue") as? NSNumber != previous && !settings.isConfiguring }
            let stored = try await workbench.agentConfiguration()
            guard stored?.model == oldConfiguration?.model, stored?.reasoningEffort == oldConfiguration?.reasoningEffort,
                  try await workbench.inlineChatDefaults() == oldDefaults, settings.defaultModelID == "unsaved-default-model" else { fatalError("Toggle committed unrelated model choices") }
            switch title {
            case "MCP servers": guard stored?.mcpServersEnabled == settings.mcpServersEnabled else { fatalError("MCP toggle was not saved") }
            case "Plugins": guard stored?.pluginsEnabled == settings.pluginsEnabled else { fatalError("Plugin toggle was not saved") }
            case "Skills": guard stored?.skillsEnabled == settings.skillsEnabled else { fatalError("Skills toggle was not saved") }
            default: guard stored?.debugDiagnostics == settings.debugDiagnostics else { fatalError("Diagnostics toggle was not saved") }
            }
        }
        // A failed independent write retains the previous visible and persisted choice.
        let providerFile = root.appendingPathComponent("settings.toml")
        let providerBytes = try Data(contentsOf: providerFile)
        try FileManager.default.removeItem(at: providerFile)
        try FileManager.default.createDirectory(at: providerFile, withIntermediateDirectories: false)
        let previousDiagnostics = settings.debugDiagnostics
        await settings.saveProviderPreference(diagnostics: !previousDiagnostics)
        guard settings.failure != nil, settings.debugDiagnostics == previousDiagnostics else { fatalError("Failed toggle save changed the visible selection") }
        try FileManager.default.removeItem(at: providerFile)
        try providerBytes.write(to: providerFile)
        await settings.saveProviderPreference(diagnostics: !previousDiagnostics)
        guard settings.failure == nil, settings.debugDiagnostics != previousDiagnostics else { fatalError("Toggle retry did not persist") }
        // Mount the per-specification setting independently of unrelated composer flows.
        let specDirectory = root.appendingPathComponent("mode-settings-spec")
        try FileManager.default.createDirectory(at: specDirectory, withIntermediateDirectories: false)
        try Data("# Agent mode fixture\n".utf8).write(to: specDirectory.appendingPathComponent("README.md"))
        await model.openSpecification(path: specDirectory.path)
        guard let specification = model.selectedSpecification else { fatalError("Missing mode-settings specification") }
        let activity = settings.editingActivity(for: specification.id)
        await activity.refresh()
        guard let originalMode = activity.snapshot?.effectiveMode else { fatalError("Missing effective mode") }
        guard let agentEdits = elements(window).first(where: { label($0) == "Agent edits" }) else { fatalError("Missing Agent edits section") }
        _ = agentEdits.perform(press)
        try await waitUntil { element(window, identifier: "spec-editing-mode") != nil }
        guard !labels(window).contains("Default agent mode") else { fatalError("Agent settings expose duplicate mode choices") }
        for mode in [EditingMode.sequentialSessions, EditingMode.singleWorker, originalMode] {
            activity.selectMode(mode)
            try await waitUntil { !activity.isSaving && activity.snapshot?.effectiveMode == mode && activity.snapshot?.selectedMode == mode }
            guard !labels(window).contains("Restart now"), !labels(window).contains("Later") else {
                fatalError("Idle specification mode change still requires restart")
            }
            if mode == .singleWorker {
                try await waitUntil { labels(window).contains("Worker context") && labels(window).contains("Worker model") }
            } else {
                try await waitUntil { !labels(window).contains("Worker context") && !labels(window).contains("Worker model") }
            }
        }
        window.close()
        try await checkRestartLifecycle(model: model, root: root)
        print("NATIVE_SETTINGS_SAVE_CONFIRMATION=PASS FAILED_WRITE=PASS RETRY=PASS INDEPENDENT_TOGGLES=PASS DRAFT_ISOLATION=PASS MODE_CHANGE_WITHOUT_RESTART=PASS")

    }

    /// Checks rendered native menus; SwiftUI accessibility frames also include the hidden label.
    private static func checkSettingsPickerAlignment(_ window: NSWindow, minimumMenuCount: Int = 2) throws {
        func menus(in view: NSView) -> [NSPopUpButton] {
            (view as? NSPopUpButton).map { [$0] } ?? view.subviews.flatMap { menus(in: $0) }
        }
        guard let content = window.contentView else { fatalError("Missing settings content") }
        let frames = menus(in: content)
            .filter { window.title != "Activity" || $0.title != "Context" }
            .map { $0.convert($0.bounds, to: content) }
        guard frames.count >= minimumMenuCount, let first = frames.first else { fatalError("Missing mounted settings menus") }
        guard frames.allSatisfy({ abs($0.minX - first.minX) <= 1 && abs($0.width - first.width) <= 1 && abs($0.height - first.height) <= 1 }) else {
            fatalError("Settings menus have inconsistent alignment or dimensions: \(frames)")
        }
        guard frames.allSatisfy({ $0.width <= 260 && $0.width >= 240 }) else {
            fatalError("Settings menus must retain a compact column: \(frames)")
        }
    }

    /// Drives the real shutdown gate, substituting only process launch and final app exit.
    private static func checkRestartLifecycle(model: WorkbenchViewModel, root: URL) async throws {
        guard let workbench = model.workbench, let workspace = model.conversations else { fatalError("Missing restart workbench") }
        let specDirectory = root.appendingPathComponent("restart-draft-spec")
        try FileManager.default.createDirectory(at: specDirectory, withIntermediateDirectories: false)
        try Data("# Restart fixture\n".utf8).write(to: specDirectory.appendingPathComponent("README.md"))
        let spec = try await workbench.openSpecification(path: specDirectory.path)
        guard let id = await workspace.newGlobalDiscussion(specificationID: spec.id),
              let session = workspace.sessions[id] else { fatalError("Missing restart draft") }
        session.body = "Preserve this draft when restart launch fails"
        let originalDelegate = NSApp.delegate
        defer { NSApp.delegate = originalDelegate }
        var attempts = 0
        var didFinish = false
        let refused = PeerSpecLifecycle(scheduleRelaunch: { _, _ in
            attempts += 1
            throw CocoaError(.executableNotLoadable)
        }, finishTermination: { didFinish = true })
        refused.model = model
        NSApp.delegate = refused
        refused.restartApplication()
        try await waitUntil { attempts == 1 && model.alert?.title == "Unable to restart Peer Spec" }
        guard !didFinish, !session.isClosing,
              try await workbench.listDrafts(specificationId: spec.id, afterId: "").contains(where: { $0.id == id && $0.body == session.body }) else { fatalError("Failed relaunch exited or lost the draft") }
        model.alert = nil
        session.body = "Preserve the next unsaved edit on successful restart"
        let accepted = PeerSpecLifecycle(scheduleRelaunch: { bundle, directory in
            guard bundle == Bundle.main.bundleURL, directory.path == root.path else { fatalError("Restart changed the bundle or data directory") }
            attempts += 1
        }, finishTermination: { didFinish = true })
        accepted.model = model
        NSApp.delegate = accepted
        accepted.restartApplication()
        try await waitUntil { didFinish }
        guard attempts == 2,
              try await workbench.listDrafts(specificationId: spec.id, afterId: "").contains(where: { $0.id == id && $0.body == session.body }),
              accepted.applicationShouldTerminate(NSApp) == .terminateNow else { fatalError("Successful restart preceded draft persistence or repeated relaunch") }
        print("NATIVE_RESTART_DRAFT_FLUSH=PASS FAILED_RELAUNCH_STAYS_OPEN=PASS SAME_DATA_DIRECTORY=PASS")
    }

    /// Confirms one paused Sequential admission can run independently while cancellation and dependencies remain safe.
    private static func checkSequentialRunNow(root: URL) async throws {
        let sourceURL = root.appendingPathComponent("spec/README.md")
        let originalBytes = try Data(contentsOf: sourceURL)
        let model = WorkbenchViewModel(arguments: ["sequential-run-now", "--data-directory", root.appendingPathComponent("state").path])
        await model.start()
        await model.openSpecification(path: root.appendingPathComponent("spec").path)
        model.selectDocument(path: "README.md")
        model.isChatVisible = true
        try await waitUntil { model.documentSnapshot != nil && !model.isLoadingDocument }
        guard let workspace = model.conversations, let workbench = model.workbench,
              let spec = model.selectedSpecification else { fatalError("Missing Sequential fixture workbench") }
        await workspace.load(specificationID: spec.id)
        let activity = workspace.agentSettings.editingActivity(for: spec.id)
        await activity.refresh()
        guard let original = activity.snapshot, original.effectiveMode == .sequentialSessions, original.paused,
              original.jobs.count == 3,
              let job = original.jobs.first(where: { $0.requiresJobId == nil }),
              let dependent = original.jobs.first(where: { $0.requiresJobId != nil }),
              let session = workspace.sessions.values.first(where: { $0.saved.conversationId == job.conversationId }) else {
            fatalError("Missing paused independent/dependent Sequential requests")
        }
        workspace.selectDiscussion(specificationID: spec.id, draftID: session.id)
        await session.loadMessages(after: 0)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbar = NSToolbar(identifier: "sequential-run-now-workbench")
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        window.makeKeyAndOrderFront(nil)
        defer { NSApp.windows.forEach { $0.close() } }
        try await waitUntil {
            element(window, identifier: "editing-receipt-queue-position") != nil
                && element(window, identifier: "editing-receipt-run-now") != nil
                && activity.toolbarAnchor?.window === window
        }
        guard labels(window).contains("Queued · Queue position 1") else { fatalError("Sequential receipt does not identify its scheduled position") }
        guard let wideRunNow = element(window, identifier: "editing-receipt-run-now"),
              let wideRunNowFrame = (wideRunNow.value(forKey: "accessibilityFrame") as? NSValue)?.rectValue,
              wideRunNowFrame.width > 0 else { fatalError("Missing rendered Sequential Run now receipt") }
        try snapshot(window, name: "sequential-queued-receipt")
        window.setContentSize(NSSize(width: 900, height: 600))
        try await Task.sleep(for: .milliseconds(200))
        try snapshot(window, name: "sequential-queued-receipt-narrow")
        guard let runNow = element(window, identifier: "editing-receipt-run-now"),
              let runNowFrame = (runNow.value(forKey: "accessibilityFrame") as? NSValue)?.rectValue,
              runNowFrame.width >= wideRunNowFrame.width - 1,
              window.frame.contains(runNowFrame), label(runNow) == "Run now" else {
            let narrowFrame = (element(window, identifier: "editing-receipt-run-now")?.value(forKey: "accessibilityFrame") as? NSValue)?.rectValue
            fatalError("Narrow Sequential receipt compresses or clips Run now: wide=\(wideRunNowFrame), narrow=\(String(describing: narrowFrame)), window=\(window.frame)")
        }
        window.setContentSize(NSSize(width: 1280, height: 820))
        let inspector = try await openActivityPopover(window, activity: activity)
        try await selectActivityRow(dependent, inspector: inspector, activity: activity)
        guard element(inspector, identifier: "activity-run-now")?.value(forKey: "accessibilityEnabled") as? Bool == false else { fatalError("A required-result request can bypass the queue") }
        try await selectActivityRow(job, inspector: inspector, activity: activity)
        activity.selectMode(.singleWorker)
        try await waitUntil { !activity.isSaving && activity.snapshot?.modeChangePending == true }
        try await waitUntil { element(inspector, identifier: "activity-run-now")?.value(forKey: "accessibilityEnabled") as? Bool == false }
        activity.selectMode(.sequentialSessions)
        try await waitUntil { !activity.isSaving && activity.snapshot?.modeChangePending == false }
        try await closeActivityPopover(activity)

        func requestWarning() async throws -> NSWindow {
            window.makeKeyAndOrderFront(nil)
            try await waitUntil { element(window, identifier: "editing-receipt-run-now")?.value(forKey: "accessibilityEnabled") as? Bool == true }
            _ = element(window, identifier: "editing-receipt-run-now")?.perform(NSSelectorFromString("accessibilityPerformPress"))
            try await waitUntil {
                guard let sheet = window.attachedSheet else { return false }
                return labels(sheet).contains("Run this request now?")
                    && labels(sheet).contains("Runs alongside other sessions. Their changes may conflict.")
                    && labels(sheet).contains("Cancel") && labels(sheet).contains("Run now")
            }
            if let sheet = window.attachedSheet { try snapshot(sheet, name: "sequential-run-now-warning") }
            guard let sheet = window.attachedSheet,
                  labels(sheet).contains("Run this request now?"),
                  labels(sheet).contains("Runs alongside other sessions. Their changes may conflict."),
                  sheet.defaultButtonCell?.title == "Cancel" else {
                if let sheet = window.attachedSheet {
                    let controls = elements(sheet).map { "\(type(of: $0)): label=\(label($0) ?? ""), key=\(($0 as? NSButton)?.keyEquivalent.debugDescription ?? "none")" }
                    FileHandle.standardError.write(Data("Run now default: \(String(describing: sheet.defaultButtonCell?.title)); sheet controls: \(controls)\n".utf8))
                }
                fatalError("Run now lacks its native conflict warning and default Cancel")
            }
            return sheet
        }
        let cancelledSheet = try await requestWarning()
        try snapshot(cancelledSheet, name: "sequential-run-now-warning")
        _ = elements(cancelledSheet).first(where: { label($0) == "Cancel" })?.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil { !activity.isConfirmingRunNow && window.attachedSheet == nil }
        let afterCancel = try await workbench.editingActivity(specificationId: spec.id)
        guard afterCancel.jobs.map(\.jobId) == original.jobs.map(\.jobId),
              afterCancel.jobs.allSatisfy({ $0.state == .queued && $0.mode == .sequentialSessions && $0.run.status == .queued }),
              try Data(contentsOf: sourceURL) == originalBytes else { fatalError("Cancelling Run now changed queue identity, work or source") }
        let confirmedSheet = try await requestWarning()
        _ = elements(confirmedSheet).first(where: { label($0) == "Run now" })?.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil {
            !activity.isConfirmingRunNow && !activity.isSaving
                && activity.snapshot?.jobs.first(where: { $0.jobId == job.jobId })?.mode == .parallelSessions
        }
        var settled = try await workbench.editingActivity(specificationId: spec.id)
        let deadline = ContinuousClock.now.advanced(by: .seconds(12))
        while settled.jobs.first(where: { $0.jobId == job.jobId })?.run.status.isActive == true {
            guard ContinuousClock.now < deadline else { fatalError("Missing-provider Run now did not settle") }
            try await Task.sleep(for: .milliseconds(50))
            settled = try await workbench.editingActivity(specificationId: spec.id)
        }
        guard let bypassed = settled.jobs.first(where: { $0.jobId == job.jobId }),
              bypassed.run.runId == job.run.runId, bypassed.instruction == job.instruction,
              bypassed.mode == .parallelSessions, bypassed.run.status == .failed,
              Set(settled.jobs.map(\.jobId)) == Set(original.jobs.map(\.jobId)),
              settled.paused, settled.jobs.filter({ $0.jobId != job.jobId }).allSatisfy({ $0.mode == .sequentialSessions && $0.state == .queued && $0.run.status == .queued }),
              try Data(contentsOf: sourceURL) == originalBytes else { fatalError("Run now replaced its admission, unpaused siblings or changed source") }
        print("NATIVE_SEQUENTIAL_RECEIPT=PASS RUN_NOW_WARNING_CANCEL=PASS RUN_NOW_SAME_ADMISSION=PASS DEPENDENCY_PENDING_GUARDS=PASS PAUSED_SIBLINGS_UNCHANGED=PASS")
    }

    /// Reads a completed editing admission through the production Activity dropdown without source decisions.
    private static func checkActivityInlineChanges(root: URL) async throws {
        let sourceURLs = ["README.md", "rules.yaml"].map { root.appendingPathComponent("spec/\($0)") }
        let originalBytes = try sourceURLs.map { try Data(contentsOf: $0) }
        let model = WorkbenchViewModel(arguments: ["activity-inline", "--data-directory", root.appendingPathComponent("state").path])
        await model.start()
        await model.openSpecification(path: root.appendingPathComponent("spec").path)
        model.selectDocument(path: "README.md")
        try await waitUntil { model.documentSnapshot != nil && !model.isLoadingDocument }
        guard let workspace = model.conversations, let workbench = model.workbench,
              let spec = model.selectedSpecification else { fatalError("Missing inline Activity workbench") }
        await workspace.load(specificationID: spec.id)
        let activity = workspace.agentSettings.editingActivity(for: spec.id)
        await activity.refresh()
        guard let job = activity.snapshot?.jobs.first(where: { $0.proposalId != nil }),
              let proposalID = job.proposalId else {
            fatalError("Activity-preview fixture has no retained editing admission with a proposal; Activity evidence must come from real admissions")
        }
        let runsBefore = try await workbench.listAgentRuns(conversationId: job.conversationId)
        let runIDsBefore = Set(runsBefore.map(\.runId))
        guard runsBefore.allSatisfy({ !$0.status.isActive }) else { fatalError("Inline Activity fixture starts with active work") }
        let proposalBefore = try await workbench.previewProposal(proposalId: proposalID)
        guard proposalBefore.summary.status == .pending,
              proposalBefore.files.contains(where: { $0.relativePath == "README.md" && $0.beforeSource.contains("Original") && $0.afterSource.contains("Revised") }) else {
            fatalError("Inline Activity fixture lacks retained before/after changes")
        }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.toolbar = NSToolbar(identifier: "activity-inline-workbench")
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        window.makeKeyAndOrderFront(nil)
        defer { NSApp.windows.forEach { $0.close() } }
        let inspector = try await openActivityPopover(window, activity: activity)
        guard let toolbarButton = nativeButton(window, identifier: "agent-activity"), !toolbarButton.isBordered else {
            fatalError("Activity toolbar icon retains its native button border")
        }
        try await selectActivityRow(job, inspector: inspector, activity: activity)
        func textViews(_ view: NSView?) -> [NSTextView] {
            guard let view else { return [] }
            return (view as? NSTextView).map { [$0] } ?? view.subviews.flatMap { textViews($0) }
        }
        try await waitUntil {
            labels(inspector).contains("Changes") && labels(inspector).contains("Full review")
                && textViews(inspector.contentView).contains { $0.string.contains("Original") && $0.string.contains("Revised") }
        }
        guard let diff = textViews(inspector.contentView).first(where: { $0.string.contains("Original") && $0.string.contains("Revised") }),
              !diff.isEditable, diff.string.contains("+"), diff.string.contains("−"),
              element(inspector, identifier: "activity-go-to-chat") != nil,
              !["Accept", "Accept all", "Reject"].contains(where: { labels(inspector).contains($0) }) else {
            fatalError("Inline Activity does not display a read-only line diff with explicit navigation")
        }
        // Reveal the actual native diff in the surrounding detail scroller for screenshot evidence.
        var ancestor = diff.superview
        while let view = ancestor {
            if let scroll = view as? NSScrollView, scroll.documentView !== diff,
               let document = scroll.documentView {
                document.scrollToVisible(diff.convert(diff.bounds, to: document))
                break
            }
            ancestor = view.superview
        }
        try await Task.sleep(for: .milliseconds(100))
        guard !diff.visibleRect.isEmpty else { fatalError("Inline diff is clipped from the Activity dropdown") }
        try snapshotPopover(inspector, name: "editing-activity-inline-changes")
        try await closeActivityPopover(activity)
        let proposalAfter = try await workbench.previewProposal(proposalId: proposalID)
        let runsAfter = try await workbench.listAgentRuns(conversationId: job.conversationId)
        guard proposalAfter.summary.status == proposalBefore.summary.status,
              Set(runsAfter.map(\.runId)) == runIDsBefore,
              runsAfter.allSatisfy({ !$0.status.isActive }),
              try sourceURLs.map({ try Data(contentsOf: $0) }) == originalBytes else {
            fatalError("Inspecting inline changes made a decision, changed source or started a run")
        }
        activity.selectMode(.sequentialSessions)
        try await waitUntil { !activity.isSaving && activity.snapshot?.selectedMode == .sequentialSessions }
        guard activity.snapshot?.effectiveMode == .parallelSessions, activity.snapshot?.modeChangePending == true else {
            fatalError("Pending review did not retain the current mode")
        }
        window.makeKeyAndOrderFront(nil)
        let reviewInspector = try await openActivityPopover(window, activity: activity)
        try await selectActivityRow(job, inspector: reviewInspector, activity: activity)
        try await waitUntil { labels(reviewInspector).contains("Full review") }
        guard let fullReview = elements(reviewInspector).first(where: { label($0) == "Full review" }) else {
            fatalError("Inline changes lack explicit full review navigation")
        }
        _ = fullReview.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil {
            NSApp.windows.contains { $0.isVisible && $0.title == "Suggested changes" && labels($0).contains("Reject") }
        }
        guard let reviewWindow = NSApp.windows.first(where: { $0.isVisible && $0.title == "Suggested changes" }),
              let reject = elements(reviewWindow).first(where: { label($0) == "Reject" }) else {
            fatalError("Full review did not expose an explicit rejection decision")
        }
        _ = reject.perform(NSSelectorFromString("accessibilityPerformPress"))
        // The production review callback must refresh cached Activity without a manual refresh or active-work polling.
        try await waitUntil { activity.snapshot?.effectiveMode == .sequentialSessions && activity.snapshot?.modeChangePending == false }
        let rejected = try await workbench.previewProposal(proposalId: proposalID)
        let runsAfterDecision = try await workbench.listAgentRuns(conversationId: job.conversationId)
        guard rejected.summary.status == .rejected,
              Set(runsAfterDecision.map(\.runId)) == runIDsBefore,
              runsAfterDecision.allSatisfy({ !$0.status.isActive }),
              try sourceURLs.map({ try Data(contentsOf: $0) }) == originalBytes else {
            fatalError("Explicit rejection changed source or started another run")
        }
        reviewWindow.close()
        try await closeActivityPopover(activity)
        guard activity.snapshot?.paused == false else { fatalError("Settled independent history paused Activity") }
        guard activity.snapshot?.jobs.count == 1,
              activity.snapshot?.jobs.first?.mode == .parallelSessions,
              activity.snapshot?.jobs.first?.state == .rejected else { fatalError("Missing independent-session rejected history") }
        window.makeKeyAndOrderFront(nil)
        let pausedInspector = try await openActivityPopover(window, activity: activity)
        guard element(pausedInspector, identifier: "toggle-editing-queue") == nil else { fatalError("Active Activity exposes a manual Pause control") }
        guard element(pausedInspector, identifier: "show-blocked-request") == nil,
              element(pausedInspector, identifier: "skip-blocked-requests") == nil,
              !labels(pausedInspector).contains("An earlier request needs attention"),
              !labels(pausedInspector).contains("Continue independent work") else { fatalError("Independent-session history is presented as a queue blocker") }
        try snapshotPopover(pausedInspector, name: "editing-activity-active-parallel-history")
        try await closeActivityPopover(activity)
        print("NATIVE_ACTIVITY_INLINE_DIFF=PASS EXPLICIT_NAVIGATION=PASS NO_IMPLICIT_SOURCE_DECISION=PASS NO_PROVIDER_RUN=PASS REVIEW_REFRESHES_PENDING_MODE=PASS PARALLEL_HISTORY_IS_NOT_QUEUE_BLOCKER=PASS")
    }

    /// Checks saved approval through the production bridge and mounted settings/transcript controls.
    private static func checkAutomaticEdits(root: URL) async throws {
        let storage = root.appendingPathComponent("state").path
        let model = WorkbenchViewModel(arguments: ["ProposalReviewDriver", "--data-directory", storage])
        await model.start()
        guard let workbench = model.workbench, let changes = model.changes, let settings = model.conversations?.agentSettings else {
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
        try await workbench.saveInlineChatDefaults(defaults: InlineChatDefaults(model: .codex("fixture"), reasoningEffort: "high"))
        // The core admits one workbench per data directory, so fresh settings read through the model's own workbench.
        let reopenedSettings = AgentSettings(workbench: workbench, changes: changes)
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
        let savedApproval = try await workbench.agentEditPreferences()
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
        // The fixture writes the database directly, so the core publishes no `RunChanged`; loading the runs
        // stands in for that notice and runs the same completion path.
        guard let conversationID = active.saved.conversationId else { fatalError("Missing automatic edit conversation") }
        await active.agent.load(conversationID: conversationID)
        try await waitUntil { !active.agent.hasActiveRun && model.documentSnapshot?.source == editedFile.afterSource }
        try snapshot(workbenchWindow, name: "automatic-agent-edit-reader")
        workbenchWindow.close()
        print("AUTOMATIC_EDIT_APPROVAL_SETTINGS_RESTART_TRANSCRIPT_AND_READER=PASS")
    }

    /// Exercises run completion while only the specification reader is mounted.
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
        // The fixture writes the database directly, so the core publishes no `RunChanged`; loading the runs
        // stands in for that notice and runs the same completion path while no editor is open.
        guard let conversationID = session.saved.conversationId else { fatalError("Missing completion conversation") }
        await session.agent.load(conversationID: conversationID)
        // Specification-wide discovery now follows committed core notices, including resolved
        // discussions. Publish one after the fixture's direct SQL commit, as real completion does.
        let completedConversation = try await workbench.readConversation(conversationId: conversationID)
        _ = try await workbench.renameConversation(conversationId: conversationID,
            expectedTitle: completedConversation.title, title: completedConversation.title + " ready")
        try await waitUntil { session.review.latestProposal != nil && !session.messages.isEmpty }
        try await waitUntil { labels(window).contains("Accept") && labels(window).contains("Accept all") && labels(window).contains("Resolve") }
        guard session.visibleEditorCount == 0, workspace.unreadNotificationCount == 1 else { fatalError("Completion required opening its conversation") }
        try snapshot(window, name: "proposal-unopened-completion")
        window.setContentSize(NSSize(width: 900, height: 600))
        try await Task.sleep(for: .milliseconds(150))
        try snapshot(window, name: "proposal-unopened-narrow")
        guard let proposal = session.review.latestProposal else { fatalError("Missing proposal") }
        let preview = try await workbench.proposalPresentation(proposalId: proposal.proposalId)
        // An external edit between display and click must surface a readable application error.
        try Data("prefix\n# Original\r\nCafé 🚀\r\n".utf8).write(to: root.appendingPathComponent("spec/README.md"))
        session.review.decide(displayed: preview, accept: true)
        try await waitUntil { !session.review.isDeciding && session.review.failure != nil }
        guard session.review.failure?.contains("changed") == true else { fatalError("Application error is not actionable") }
        try await waitUntil { labels(window).contains { $0.contains("Decision not confirmed") } }
        try snapshot(window, name: "proposal-application-error")
        guard let refreshed = session.review.presentation, let file = refreshed.detail.files.first,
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
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "ProposalReviewDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
        guard let draft = try await workbench.listDrafts(specificationId: spec.id, afterId: "").first,
              let conversationID = draft.conversationId else { fatalError("Missing history fixture") }
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: AgentSettings(workbench: workbench, changes: changes))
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
        var visited = Set<ObjectIdentifier>()
        func collect(_ value: Any, depth: Int) -> [NSObject] {
            guard depth < 40, let node = value as? NSObject,
                  visited.insert(ObjectIdentifier(node)).inserted else { return [] }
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

    /// Captures the complete native popover frame, including the arrow omitted by its hosted content view.
    private static func snapshotPopover(_ window: NSWindow, name: String) throws {
        guard window is NSPanel, window.isVisible, var view = window.contentView else {
            fatalError("Cannot capture an unmounted native popover")
        }
        while let parent = view.superview { view = parent }
        guard let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
            fatalError("Cannot allocate native popover screenshot")
        }
        view.cacheDisplay(in: view.bounds, to: bitmap)
        guard let data = bitmap.representation(using: .png, properties: [:]) else {
            fatalError("Cannot encode native popover screenshot")
        }
        try data.write(to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent(".build/\(name).png"))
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
