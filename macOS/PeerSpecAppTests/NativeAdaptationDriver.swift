import AppKit
import SwiftUI

/// Exercises native Home, durable inbox/read acknowledgements and operation-scoped Git progress.
/// The core seeds real proposal evidence; disposable SQLite fixtures supply replies and a failed run
/// without invoking a provider. The Git transport fixture executes locally and opens no network socket.
@main
@MainActor
struct NativeAdaptationDriver {
    static func main() {
        let application = NSApplication.shared
        let delegate = NativeAdaptationDelegate()
        application.delegate = delegate
        application.setActivationPolicy(.regular)
        withExtendedLifetime(delegate) { application.run() }
    }

    static func runChecks() async throws {
        let skipPaletteFocus = CommandLine.arguments.last == "--without-palette-focus"
        let activitySettingsOnly = CommandLine.arguments.last == "--activity-settings-only"
        guard CommandLine.arguments.count == (skipPaletteFocus || activitySettingsOnly ? 4 : 3), CommandLine.arguments[2].hasPrefix("/") else {
            fatalError("Pass a core-seeded disposable proposal fixture and an absolute snapshot directory")
        }
        NSApp.accessibilitySetValue(true, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
        let root = URL(fileURLWithPath: CommandLine.arguments[1]).resolvingSymlinksInPath()
        let state = root.appendingPathComponent("state")
        let database = state.appendingPathComponent("workbench.sqlite").path
        let model = WorkbenchViewModel(arguments: ["NativeAdaptationDriver", "--data-directory", state.path])
        await model.start()
        guard let core = model.workbench, let inbox = model.discussionInbox,
              let workspace = model.conversations else { fatalError("Native workbench did not open") }
        if activitySettingsOnly {
            try await checkActivitySettings(model: model, root: root, database: database)
            return
        }
        model.select(nil)
        try await wait("pending proposal reaches native inbox") { inbox.waitingCount == 1 }
        guard let reviewRow = inbox.waiting.first, reviewRow.group == .readyForReview,
              let specificationID = reviewRow.specificationId else { fatalError("Pending proposal lost its review group") }
        let window = makeWindow(model: model)
        defer { window.close() }
        try await wait("native Home and status") {
            element(window, "workbench-home") != nil && element(window, "native-agent-status") != nil
                && labels(window).contains("Waiting for you (1)")
        }
        try snapshot(window, "adaptation-home-review")
        if skipPaletteFocus {
            print("COMMAND_PALETTE=SKIP (foreground focus unavailable; run the default mode on an active desktop)")
        } else {
            try await checkPalette(model: model, window: window)
        }
        let runsBefore = try sql(database, "SELECT count(*) FROM agent_runs;")
        let admissionsBefore = try sql(database, "SELECT count(*) FROM agent_admissions;")
        press(element(window, "native-agent-status"))
        try await wait("status popover shows review row") {
            NSApp.windows.contains { $0 !== window && $0.isVisible && element($0, "inbox-discussion-\(reviewRow.conversationId)") != nil }
        }
        press(element(window, "native-agent-status"))
        let runsAfterRendering = try sql(database, "SELECT count(*) FROM agent_runs;")
        let admissionsAfterRendering = try sql(database, "SELECT count(*) FROM agent_admissions;")
        precondition(runsAfterRendering == runsBefore,
                     "Rendering Home/status must not start a provider run")
        precondition(admissionsAfterRendering == admissionsBefore,
                     "Rendering Home/status must not admit provider work")

        let replyID = try await post(core, specificationID: specificationID, title: "Reply fixture")
        try appendReply(database, conversationID: replyID, body: "First durable provider reply")
        try await announce(core, conversationID: replyID, title: "First reply received")
        try await wait("durable reply notice") { inbox.replies.contains { $0.conversationId == replyID } }
        guard let observed = inbox.replies.first(where: { $0.conversationId == replyID }) else {
            fatalError("Reply row missing")
        }
        let displayedVersion = observed.messageVersion
        let beforeRead = try await core.bell(limit: 20)
        precondition(beforeRead.items.contains { $0.conversationId == replyID && $0.hasUnreadAgentReply })
        // A later committed reply must survive acknowledgement of the version already displayed.
        try appendReply(database, conversationID: replyID, body: "Later durable provider reply")
        try await announce(core, conversationID: replyID, title: "Second reply received")
        try await core.markDiscussionsRead(targets: [DiscussionReadTarget(conversationId: replyID, messageVersion: displayedVersion)])
        let afterOldRead = try await core.bell(limit: 20)
        precondition(afterOldRead.items.contains { $0.conversationId == replyID && $0.hasUnreadAgentReply
            && $0.messageVersion > displayedVersion }, "A stale displayed version must not acknowledge later replies")
        try await wait("latest reply snapshot") {
            inbox.replies.contains { $0.conversationId == replyID && $0.messageVersion > displayedVersion }
        }
        await inbox.markRepliesRead()
        try await wait("native bulk read clears replies") { !inbox.replies.contains { $0.conversationId == replyID } }
        precondition(inbox.waiting.contains { $0.conversationId == reviewRow.conversationId },
                     "Reading replies must preserve review attention")

        let failedID = try await post(core, specificationID: specificationID, title: "Failed work fixture")
        let runID = UUID().uuidString
        // Copy the complete, valid core-seeded snapshot and change only its owner and terminal result.
        _ = try sql(database, """
            INSERT INTO agent_runs(id,conversation_id,snapshot)
            SELECT '\(runID)','\(failedID)',json_set(snapshot,'$.run_id','\(runID)',
              '$.conversation_id','\(failedID)','$.status','Failed','$.error','Disposable failed work fixture')
            FROM agent_runs WHERE conversation_id='\(reviewRow.conversationId)' ORDER BY ordinal LIMIT 1;
            """)
        try await announce(core, conversationID: failedID, title: "Failed work needs input")
        try await wait("failure group notice updates Home count") {
            inbox.waitingCount == 2 && inbox.waiting.contains { $0.conversationId == failedID && $0.group == .needsInput }
                && labels(window).contains("Waiting for you (2)")
        }
        let proposals = try await core.listProposals(conversationId: reviewRow.conversationId, afterOrdinal: 0)
        guard let proposal = proposals.first else { fatalError("Core-seeded proposal missing") }
        _ = try await core.rejectProposal(proposalId: proposal.proposalId, groupDigest: proposal.groupDigest,
                                          expectedBaseRevision: proposal.baseRevision)
        try await wait("review decision notice updates counts") {
            inbox.waitingCount == 1 && !inbox.waiting.contains { $0.conversationId == reviewRow.conversationId }
                && labels(window).contains("Waiting for you (1)")
        }

        guard let unsentID = await workspace.newGlobalDiscussion(specificationID: specificationID),
              let unsent = workspace.sessions[unsentID] else { fatalError("Unsent native composer missing") }
        unsent.body = "Keep this draft through Home and explicit inbox navigation."
        model.select(nil)
        try await wait("Home returns without navigation") { element(window, "workbench-home") != nil }
        let navigationID = try await post(core, specificationID: specificationID, title: "Explicit navigation")
        try await wait("new discussion arrives by notice") { inbox.items.contains { $0.conversationId == navigationID } }
        guard let navigationRow = inbox.items.first(where: { $0.conversationId == navigationID }) else {
            fatalError("Navigation row missing")
        }
        precondition(!workspace.sessions.values.contains { $0.saved.conversationId == navigationID },
                     "Inbox refresh must not open a thread")
        await model.openInboxDiscussion(navigationRow)
        try await wait("explicit inbox opening") { workspace.sessions.values.contains { $0.saved.conversationId == navigationID } }
        precondition(unsent.body == "Keep this draft through Home and explicit inbox navigation.")
        precondition(model.selectedSpecification?.id == specificationID && model.isChatVisible,
                     "An explicit Home row opens its originating specification and discussion")
        try await checkDocumentInventory(model: model, window: window)

        let repository = root.appendingPathComponent("git-project")
        try FileManager.default.createDirectory(at: repository.appendingPathComponent(".specs/git"), withIntermediateDirectories: true)
        try Data("# Local Git fixture\n".utf8).write(to: repository.appendingPathComponent(".specs/git/README.md"))
        _ = try run("/usr/bin/git", ["init", "--initial-branch=main", repository.path])
        model.addProjectDraft.path = repository.path
        model.addProjectDraft.label = "Adaptation Git fixture"
        model.addProjectDraft.trust = .trusted
        await model.addProject()
        guard let project = model.selectedProject, project.label == "Adaptation Git fixture" else {
            fatalError("Git project was not registered: \(model.addProjectFailure ?? "no failure"); expected \(repository.path); catalog \(model.catalog?.projects.map(\.path) ?? [])")
        }
        let projectThreadID = UUID().uuidString
        _ = try sql(database, """
            INSERT INTO conversations(id,project_id,title,scope,message_version,read_message_version)
            VALUES('\(projectThreadID)','\(project.id)','Project-owned discussion','global',0,0);
            """)
        // Native conversation editing deliberately refuses project-owned discussions (DD-16).
        // This SQL-only ownership fixture needs an explicit read, unlike the notice tests above.
        inbox.requestRefresh()
        try await wait("project-owned inbox row") { inbox.items.contains { $0.conversationId == projectThreadID } }
        guard let projectRow = inbox.items.first(where: { $0.conversationId == projectThreadID }) else {
            fatalError("Project-owned row missing")
        }
        precondition(projectRow.specificationId == nil && projectRow.projectId == project.id,
                     "Project inbox ownership must cross FFI without a synthetic specification")
        model.select(nil)
        await model.openInboxDiscussion(projectRow)
        precondition(model.selectedProject?.id == project.id && model.alert?.title == "Project discussion")
        precondition(!workspace.sessions.values.contains { $0.saved.conversationId == projectThreadID })
        precondition(unsent.body == "Keep this draft through Home and explicit inbox navigation.")
        model.alert = nil
        try await checkGitProgress(model: model, project: project, repository: repository, window: window)
        try await checkDiagnostics(model: model, core: core, state: state, database: database)
        print("NATIVE_ADAPTATION_HOME=PASS COMMAND_PALETTE=\(skipPaletteFocus ? "SKIP" : "PASS") DOCUMENT_INVENTORY=PASS INBOX_NOTICE_COUNTS=PASS DURABLE_READ_VERSIONS=PASS RETAINED_DRAFT=PASS PROJECT_OWNER=PASS GIT_PROGRESS_CANCEL=PASS DIAGNOSTICS_EXPORT=PASS")
    }

    /// Keeps the production status → Activity → settings hierarchy mounted through updates,
    /// saves and ancestor destruction. A direct toolbar Activity fixture misses this crash path.
    private static func checkActivitySettings(model: WorkbenchViewModel, root: URL, database: String) async throws {
        await model.openSpecification(path: root.appendingPathComponent("spec").path)
        model.selectDocument(path: "README.md")
        guard let spec = model.selectedSpecification, let workspace = model.conversations else {
            fatalError("Missing Activity settings fixture")
        }
        let activity = workspace.agentSettings.editingActivity(for: spec.id)
        await activity.refresh()
        let runsBefore = try sql(database, "SELECT count(*) FROM agent_runs;")
        let admissionsBefore = try sql(database, "SELECT count(*) FROM agent_admissions;")
        let source = root.appendingPathComponent("spec/README.md")
        let sourceBefore = try Data(contentsOf: source)
        let window = makeWindow(model: model)
        defer { window.close() }

        func nativeButton(_ window: NSWindow, _ identifier: String) -> NSButton? {
            func find(_ view: NSView) -> NSButton? {
                if let button = view as? NSButton, button.accessibilityIdentifier() == identifier { return button }
                return view.subviews.lazy.compactMap { find($0) }.first
            }
            return window.contentView.flatMap { find($0) }
        }
        func openActivity() async throws -> (NSWindow, NSWindow) {
            press(element(window, "native-agent-status"))
            try await wait("status mounts Activity anchor") {
                NSApp.windows.contains { $0.isVisible && nativeButton($0, "agent-activity") != nil }
            }
            guard let status = NSApp.windows.first(where: { $0.isVisible && nativeButton($0, "agent-activity") != nil }),
                  let button = nativeButton(status, "agent-activity") else { fatalError("Missing status Activity anchor") }
            button.performClick(nil)
            try await wait("nested Activity opens") {
                activity.isPresented && NSApp.windows.contains { $0.isVisible && nativeButton($0, "configure-activity-settings") != nil }
            }
            guard let inspector = NSApp.windows.first(where: { $0.isVisible && nativeButton($0, "configure-activity-settings") != nil }) else {
                fatalError("Missing nested Activity")
            }
            return (status, inspector)
        }
        func openSettings(_ inspector: NSWindow, status: NSWindow) async throws -> NSWindow {
            guard let button = nativeButton(inspector, "configure-activity-settings") else { fatalError("Missing settings anchor") }
            button.performClick(nil)
            try await wait("nested settings opens") {
                NSApp.windows.contains { $0 !== window && $0 !== status && $0 !== inspector && $0.isVisible && element($0, "save-worker-settings") != nil }
            }
            guard let settings = NSApp.windows.first(where: {
                $0 !== window && $0 !== status && $0 !== inspector && $0.isVisible && element($0, "save-worker-settings") != nil
            }) else { fatalError("Missing nested Activity settings") }
            precondition(status.isVisible && inspector.isVisible && labels(settings).contains("Conflict handling"))
            return settings
        }

        for (name, size, appearance) in [
            ("wide-light", NSSize(width: 1280, height: 820), NSAppearance.Name.aqua),
            ("narrow-dark", NSSize(width: 900, height: 600), NSAppearance.Name.darkAqua)
        ] {
            window.setContentSize(size)
            window.appearance = NSAppearance(named: appearance)
            try await wait("production status toolbar") { element(window, "native-agent-status") != nil }
            let (status, inspector) = try await openActivity()
            let originalOptions = activity.snapshot?.options
            let cancelled = try await openSettings(inspector, status: status)
            await activity.refresh()
            try await Task.sleep(for: .milliseconds(300))
            precondition(activity.isPresented && inspector.isVisible && cancelled.isVisible,
                         "A snapshot update must retain all three nested popovers")
            try snapshot(cancelled, "activity-settings-\(name)")
            press(elements(cancelled).first { attribute($0, "accessibilityLabel") as? String == "Cancel" })
            try await wait("settings cancellation retains Activity") { !cancelled.isVisible && inspector.isVisible }
            precondition(activity.snapshot?.options == originalOptions)
            let saved = try await openSettings(inspector, status: status)
            press(element(saved, "save-worker-settings"))
            try await wait("settings save retains Activity") { !activity.isSaving && !saved.isVisible && inspector.isVisible }
            precondition(activity.failure == nil && activity.snapshot?.options == originalOptions)
            let abandoned = try await openSettings(inspector, status: status)
            // Navigation removes the anchor and destroys the ancestor hosting graph with settings open.
            model.select(nil)
            try await wait("ancestor teardown dismisses nested popovers") {
                !activity.isPresented && !inspector.isVisible && !abandoned.isVisible && element(window, "workbench-home") != nil
            }
            await model.openSpecification(path: root.appendingPathComponent("spec").path)
            model.selectDocument(path: "README.md")
            // Close the status graph itself, then reopen to prove teardown did not leave stale ownership.
            if status.isVisible { press(element(window, "native-agent-status")) }
            try await wait("status closes") { !status.isVisible }
            let (reopenedStatus, reopenedInspector) = try await openActivity()
            let reopened = try await openSettings(reopenedInspector, status: reopenedStatus)
            press(element(window, "native-agent-status"))
            try await wait("status teardown dismisses Activity settings") {
                !reopenedStatus.isVisible && !reopenedInspector.isVisible && !reopened.isVisible && !activity.isPresented
            }
        }
        let runsAfter = try sql(database, "SELECT count(*) FROM agent_runs;")
        let admissionsAfter = try sql(database, "SELECT count(*) FROM agent_admissions;")
        let sourceAfter = try Data(contentsOf: source)
        precondition(runsAfter == runsBefore && admissionsAfter == admissionsBefore && sourceAfter == sourceBefore)
        print("NATIVE_ACTIVITY_SETTINGS=PASS NESTED_REFRESH=PASS CANCEL_SAVE=PASS ANCESTOR_TEARDOWN_REOPEN=PASS PROVIDER_NOT_STARTED=PASS SOURCE_UNCHANGED=PASS")
    }

    private static func checkDiagnostics(model: WorkbenchViewModel, core: Workbench, state: URL, database: String) async throws {
        let before = try sql(database, "SELECT count(*) FROM agent_runs;")
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 720, height: 480),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        window.contentViewController = NSHostingController(rootView: AppSettingsView(model: model))
        window.setContentSize(NSSize(width: 720, height: 480))
        window.makeKeyAndOrderFront(nil)
        try await wait("production Settings navigation") { labels(window).contains("Diagnostics") }
        press(elements(window).first { attribute($0, "accessibilityLabel") as? String == "Diagnostics" })
        try await wait("native diagnostic export control") { element(window, "export-diagnostics") != nil }
        precondition(element(window, "diagnostics-export-file") == nil, "Opening Settings must not export diagnostics")
        press(element(window, "export-diagnostics"))
        try await wait("native diagnostic export receipt") { element(window, "diagnostics-export-file") != nil }
        let files = try FileManager.default.contentsOfDirectory(at: state.appendingPathComponent("diagnostics"),
                                                               includingPropertiesForKeys: nil)
        precondition(files.count == 1, "One activation writes one core-owned diagnostic bundle")
        let bytes = try Data(contentsOf: files[0])
        guard let payload = try JSONSerialization.jsonObject(with: bytes) as? [String: Any],
              let versions = payload["versions"] as? [String: Any] else { fatalError("Missing diagnostic host facts") }
        precondition(versions["interface"] as? String == "native-macos" && versions["web_engine"] as? String == "WebKit")
        precondition(!String(decoding: bytes, as: UTF8.self).contains("First durable provider reply"))
        let checked = try await core.diagnosticsExportPath(path: files[0].path)
        precondition(URL(fileURLWithPath: checked).resolvingSymlinksInPath() == files[0].resolvingSymlinksInPath())
        let after = try sql(database, "SELECT count(*) FROM agent_runs;")
        precondition(before == after, "Exporting diagnostics must not start a provider")
        precondition(element(window, "reveal-diagnostics") != nil)
        try snapshot(window, "adaptation-diagnostics-export")
    }

    private static func checkPalette(model: WorkbenchViewModel, window: NSWindow) async throws {
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        try await wait("workbench key window before palette") {
            if !NSApp.isActive { NSApp.activate(ignoringOtherApps: true) }
            window.makeKey()
            return NSApp.keyWindow === window
        }
        let field = NSTextField(frame: NSRect(x: 12, y: 12, width: 180, height: 24))
        window.contentView?.addSubview(field)
        defer { field.removeFromSuperview() }
        window.makeFirstResponder(field)
        let previous = window.firstResponder
        model.showCommandPalette()
        try await wait("native command palette opens") { model.commandPalette.panel?.isVisible == true }
        try await wait("palette native text input focus") { model.commandPalette.panel?.firstResponder is NSTextView }
        guard let panel = model.commandPalette.panel, panel.frame.width >= 360, panel.frame.height >= 300 else {
            fatalError("Palette has unusable frame: \(String(describing: model.commandPalette.panel?.frame))")
        }
        model.commandPalette.query = "séarch proj"
        precondition(model.commandPalette.results.first?.id == "command:searchProjects",
                     "Palette matching ignores accents and requires every query word")
        let first = model.commandPalette.selectedID
        model.commandPalette.moveSelection(offset: -1)
        precondition(model.commandPalette.selectedID == model.commandPalette.results.last?.id)
        model.commandPalette.moveSelection(offset: 1)
        precondition(model.commandPalette.selectedID == first, "Palette selection wraps")
        if let panel = model.commandPalette.panel { try snapshot(panel, "adaptation-command-palette") }
        model.commandPalette.dismiss()
        precondition(model.commandPalette.panel == nil && window.firstResponder === previous,
                     "Dismissal restores the previous native responder")
        window.makeKeyAndOrderFront(nil)
        model.showCommandPalette()
        model.commandPalette.query = "search projects"
        model.commandPalette.runSelected()
        try await wait("palette command runs after dismissal") {
            model.commandPalette.panel == nil && model.isCatalogSearchVisible
        }
        model.dismissCatalogSearch()
    }

    private static func checkDocumentInventory(model: WorkbenchViewModel, window: NSWindow) async throws {
        guard let specification = model.selectedSpecification else { fatalError("Inventory has no specification") }
        guard let core = model.workbench else { fatalError("Inventory has no workbench") }
        _ = try await core.renameSpecification(specificationId: specification.id,
            title: "A long specification title that must preserve compact toolbar controls")
        await model.reloadCatalog()
        let folder = URL(fileURLWithPath: specification.path)
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("notes"), withIntermediateDirectories: true)
        for path in ["requirements.md", "tasks.md", "notes/Café.md", "notes/Second.md"] {
            try Data("# \(path)\n\nInventory fixture.\n".utf8).write(to: folder.appendingPathComponent(path))
        }
        try Data("# Invalid path\n".utf8).write(to: folder.appendingPathComponent("notes/odd\\name.md"))
        model.select(.document(specificationID: specification.id, relativePath: "README.md"))
        try await wait("inventory notices include files and warnings") {
            model.documents.contains { $0.relativePath == "notes/Café.md" }
                && model.documentInventoryWarnings.contains { $0.contains("odd\\name.md") }
                && model.documentSnapshot != nil
        }
        precondition(!model.documents.contains { $0.relativePath == "design.md" },
                     "Missing conventional documents must never become placeholders")
        precondition(DocumentNavigation.groups(model.documents, query: "notes cafe").flatMap(\.documents)
            .map(\.relativePath) == ["notes/Café.md"], "Inventory filtering matches every word and ignores accents")
        let ordered = DocumentNavigation.groups(model.documents).flatMap(\.documents)
        guard let first = ordered.first, let last = ordered.last else { fatalError("Inventory order is empty") }
        model.selectDocument(path: first.relativePath)
        model.selectAdjacentDocument(offset: -1)
        precondition(model.selectedDocumentPath == last.relativePath)
        model.selectAdjacentDocument(offset: 1)
        precondition(model.selectedDocumentPath == first.relativePath, "Control–Tab wraps in displayed inventory order")
        try await wait("native inventory controls") {
            element(window, "document-switcher") != nil && element(window, "document-quick-requirements.md") != nil
                && element(window, "document-quick-design.md") == nil
                && element(window, "document-inventory-warnings") != nil
                && !model.isLoadingDocument && model.documentSnapshot?.relativePath == first.relativePath
        }
        try snapshot(window, "adaptation-document-inventory")
        window.setContentSize(NSSize(width: 900, height: 650))
        try await wait("compact toolbar preserves inventory and View controls") {
            window.contentView?.layoutSubtreeIfNeeded()
            return abs(window.frame.width - 900) < 4 && abs((window.contentView?.bounds.width ?? 0) - 900) < 4
                && element(window, "document-switcher") != nil && element(window, "reader-view-menu") != nil
        }
        guard let accentedDocument = model.documents.first(where: { $0.relativePath == "notes/Café.md" }) else {
            fatalError("Accented inventory entry disappeared")
        }
        // APFS can return decomposed Unicode. Send the core's exact inventory spelling,
        // just as the production switcher does, rather than a canonically equal Swift literal.
        model.selectDocument(path: accentedDocument.relativePath)
        try await wait("compact toolbar preserves View for a nonconventional file", details: {
            "selected=\(model.selectedDocumentPath ?? "nil"), loaded=\(model.documentSnapshot?.relativePath ?? "nil"), loading=\(model.isLoadingDocument), failure=\(model.documentFailure ?? "nil"), inventory=\(element(window, "document-switcher") != nil), view=\(element(window, "reader-view-menu") != nil)"
        }) {
            !model.isLoadingDocument && model.documentSnapshot?.relativePath == "notes/Café.md"
                && element(window, "document-switcher") != nil && element(window, "reader-view-menu") != nil
        }
        try snapshot(window, "adaptation-document-inventory-compact")
        window.setContentSize(NSSize(width: 1280, height: 820))
    }

    private static func checkGitProgress(model: WorkbenchViewModel, project: ProjectRow,
                                         repository: URL, window: NSWindow) async throws {
        let helper = repository.appendingPathComponent("fixture-ssh")
        try Data("""
            #!/bin/sh
            for argument in "$@"; do
              if test "$argument" = "-G"; then exit 0; fi
            done
            printf 'Receiving objects: 50%% (1/2)\\r' >&2
            sleep 30
            exit 1
            """.utf8).write(to: helper)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: helper.path)
        // Git executes this local authentication fixture instead of SSH, so no connection is made.
        _ = try run("/usr/bin/git", ["-C", repository.path, "config", "core.sshCommand", "'\(helper.path)'"])
        _ = try run("/usr/bin/git", ["-C", repository.path, "remote", "add", "origin", "fixture.invalid:repository.git"])
        await model.repositories.showBrowser(project: project)
        let fetch = Task { await model.repositories.fetchBranches(project: project) }
        defer { fetch.cancel(); model.repositories.cancelRunningOperation() }
        try await wait("real Git progress reaches its native operation") {
            model.repositories.operationProgress?.phase == "Receiving objects"
                && model.repositories.operationProgress?.completed == 1 && model.repositories.operationProgress?.total == 2
        }
        guard let activeID = model.repositories.runningOperationID else { fatalError("Fetch has no operation identity") }
        model.repositories.acceptProgress(operationID: UUID().uuidString,
                                          progress: OperationProgress(phase: "Obsolete phase", completed: 99, total: 100))
        precondition(model.repositories.operationProgress?.phase == "Receiving objects",
                     "A progress notice for another operation must be ignored")
        try await wait("production Git sheet displays phase and progress bar") {
            NSApp.windows.contains { $0.isVisible && element($0, "repository-operation-progress") != nil
                && labels($0).contains("Receiving objects") }
        }
        guard let sheet = NSApp.windows.first(where: { $0.isVisible && element($0, "repository-operation-progress") != nil }) else {
            fatalError("Git progress sheet missing")
        }
        precondition(elements(sheet).contains { attribute($0, "accessibilityRole") as? String == "AXProgressIndicator" },
                     "Determinate Git progress must expose its native progress indicator")
        try snapshot(sheet, "adaptation-git-progress")
        press(element(sheet, "cancel-repository-operation"))
        await fetch.value
        precondition(model.repositories.runningOperationID == nil && model.repositories.operationProgress == nil)
        model.repositories.acceptProgress(operationID: activeID,
                                          progress: OperationProgress(phase: "Late completion", completed: 2, total: 2))
        precondition(model.repositories.operationProgress == nil, "Settled operation progress must stay cleared")
    }

    private static func post(_ core: Workbench, specificationID: String, title: String) async throws -> String {
        let draft = try await core.startChatDraft(specificationId: specificationID, draftId: UUID().uuidString)
        let saved = try await core.saveDraft(draftId: draft.id, expectedRevision: draft.revision, title: title, body: title)
        return try await core.submitAndAct(request: SubmitRequest(draftId: saved.id, draftRevision: saved.revision,
            submissionId: UUID().uuidString, contentDigest: "native-adaptation-fixture", mode: .post,
            targetRun: nil, choice: nil, refinementId: nil)).conversationId
    }

    private static func announce(_ core: Workbench, conversationID: String, title: String) async throws {
        let current = try await core.readConversation(conversationId: conversationID)
        _ = try await core.renameConversation(conversationId: conversationID, expectedTitle: current.title, title: title)
    }

    private static func appendReply(_ database: String, conversationID: String, body: String) throws {
        let message = UUID().uuidString
        _ = try sql(database, """
            BEGIN;
            INSERT INTO messages(id,conversation_id,version,actor) VALUES('\(message)','\(conversationID)',1,'codex:fixture');
            INSERT INTO message_versions(message_id,version,body,actor) VALUES('\(message)',1,'\(body)','codex:fixture');
            UPDATE conversations SET message_version=message_version+1 WHERE id='\(conversationID)';
            COMMIT;
            """)
    }

    private static func sql(_ database: String, _ statement: String) throws -> String {
        try run("/usr/bin/sqlite3", ["-cmd", "PRAGMA foreign_keys=ON;", database, statement])
    }

    private static func run(_ executable: String, _ arguments: [String]) throws -> String {
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        process.standardOutput = output
        process.standardError = output
        try process.run()
        let bytes = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw WorkbenchError.unavailable("Fixture command failed: \(String(decoding: bytes, as: UTF8.self))")
        }
        return String(decoding: bytes, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func makeWindow(model: WorkbenchViewModel) -> NSWindow {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
                              styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbar = NSToolbar(identifier: "adaptation-workbench")
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.contentViewController = NSHostingController(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        window.contentMinSize = NSSize(width: 900, height: 600)
        window.setContentSize(NSSize(width: 1280, height: 820))
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        return window
    }

    private static func elements(_ window: NSWindow) -> [NSObject] {
        func walk(_ object: NSObject) -> [NSObject] {
            [object] + ((attribute(object, "accessibilityChildren") as? [NSObject]) ?? []).flatMap { walk($0) }
        }
        return walk(window)
    }
    private static func element(_ window: NSWindow, _ identifier: String) -> NSObject? {
        elements(window).first { attribute($0, "accessibilityIdentifier") as? String == identifier }
    }
    private static func attribute(_ object: NSObject?, _ name: String) -> AnyObject? {
        let selector = NSSelectorFromString(name)
        guard let object, object.responds(to: selector) else { return nil }
        return object.perform(selector)?.takeUnretainedValue()
    }
    private static func labels(_ window: NSWindow) -> [String] {
        elements(window).compactMap { attribute($0, "accessibilityLabel") as? String ?? attribute($0, "accessibilityValue") as? String }
    }
    private static func press(_ object: NSObject?) {
        if let button = object as? NSButton { button.performClick(nil); return }
        let selector = NSSelectorFromString("accessibilityPerformPress")
        guard let object, object.responds(to: selector) else { fatalError("Missing native adaptation action") }
        _ = object.perform(selector)
    }
    private static func snapshot(_ window: NSWindow, _ name: String) throws {
        window.displayIfNeeded()
        guard let view = window.contentView?.superview ?? window.contentView,
              let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { fatalError("Missing native adaptation bitmap") }
        view.cacheDisplay(in: view.bounds, to: bitmap)
        guard let data = bitmap.representation(using: .png, properties: [:]) else { fatalError("Missing native adaptation PNG") }
        try data.write(to: URL(fileURLWithPath: CommandLine.arguments[2]).appendingPathComponent("\(name).png"))
    }
    private static func wait(_ stage: String, details: @MainActor () -> String = { "" }, _ predicate: @MainActor () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(15))
        while !predicate() {
            guard ContinuousClock.now < deadline else {
                let windows = NSApp.windows.map { "\($0.title): visible=\($0.isVisible), key=\($0.isKeyWindow), frame=\($0.frame)" }
                fatalError("Native adaptation timed out: \(stage); \(details()); active=\(NSApp.isActive); windows=\(windows)")
            }
            try await Task.sleep(for: .milliseconds(25))
        }
    }
}

/// Keeps AppKit processing the production windows while the asynchronous regression runs.
@MainActor
final class NativeAdaptationDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        Task {
            do {
                try await NativeAdaptationDriver.runChecks()
                FileHandle.standardOutput.write(Data("NATIVE_ADAPTATION_RESULT=PASS\n".utf8))
                NSApp.terminate(nil)
            }
            catch { FileHandle.standardError.write(Data("Native adaptation failed: \(error)\n".utf8)); exit(1) }
        }
    }
}
