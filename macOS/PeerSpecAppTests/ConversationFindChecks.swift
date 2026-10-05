import AppKit
import SwiftUI
import WebKit

/// Mounted regressions for discussion Find, including pagination, rendered/source ranges and draft safety.
@MainActor
enum ConversationFindChecks {
    static func run(root: URL) async throws {
        let fixture = root.appendingPathComponent("find-fixture")
        let specURL = fixture.appendingPathComponent("spec")
        let state = fixture.appendingPathComponent("state")
        try FileManager.default.createDirectory(at: specURL, withIntermediateDirectories: true)
        try Data("# Find fixture\n\nDocument-only needle.\n".utf8).write(to: specURL.appendingPathComponent("README.md"))
        // One workbench may hold a data directory, so seed it in a scope that ends before the model opens it.
        let spec: SpecificationRow
        do {
            let workbench = try await Workbench(dataDirectory: state.path, interface: "ConversationFindChecks setup")
            spec = try await workbench.openSpecification(path: specURL.path)
            var draft = try await workbench.startChatDraft(specificationId: spec.id, draftId: UUID().uuidString)
            for index in 1...52 {
                let body: String
                if index == 1 {
                    body = "🚀 Café **needle** one, and needle two. A **bold** phrase."
                } else if index == 52 {
                    body = String(repeating: "Long paragraph before the last match.\n\n", count: 40) + "Final NEEDLE 🚀 Café."
                } else {
                    body = "Message \(index) without the search term."
                }
                draft = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision,
                    title: "Discussion Find", body: body)
                let receipt = try await workbench.submitAndAct(request: SubmitRequest(draftId: draft.id, draftRevision: draft.revision,
                    submissionId: UUID().uuidString, contentDigest: "fixture", mode: .post, targetRun: nil, choice: nil, refinementId: nil))
                if index < 52 {
                    draft = try await workbench.startReplyDraft(conversationId: receipt.conversationId, draftId: UUID().uuidString)
                }
            }
        }
        let model = WorkbenchViewModel(arguments: ["find-test", "--data-directory", state.path])
        await model.start()
        await model.openSpecification(path: specURL.path)
        model.selectDocument(path: "README.md")
        guard let workspace = model.conversations else { fatalError("missing workspace") }
        await workspace.load(specificationID: spec.id)
        guard let session = workspace.sessions.values.first(where: { $0.saved.conversationId != nil }) else {
            fatalError("missing posted discussion")
        }
        await session.loadMessages(after: 0)
        workspace.selectDiscussion(specificationID: spec.id, draftID: session.id)
        model.isChatVisible = true
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
            styleMask: [.titled, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        defer { window.close() }
        window.contentViewController = NSHostingController(rootView: WorkbenchView(model: model))
        window.makeKeyAndOrderFront(nil)
        try await wait("mounted transcript") { all(ConversationTranscriptScrollView.self, in: window.contentView).first?.isReadyForFind == true }
        guard let scroll = all(ConversationTranscriptScrollView.self, in: window.contentView).first,
              let find = scroll.find else { fatalError("missing Find owner") }
        session.body = "Unsent reply must survive Find."
        try await wait("composer") { all(NSTextView.self, in: window.contentView).contains { $0.isEditable && $0.accessibilityLabel() == "Message" } }
        guard let composer = all(NSTextView.self, in: window.contentView).first(where: { $0.isEditable && $0.accessibilityLabel() == "Message" }) else {
            fatalError("missing composer")
        }
        window.makeFirstResponder(composer)
        WorkbenchFind.perform(.showFindInterface, model: model, window: window)
        try await wait("Find field focus") { find.isVisible && (window.firstResponder as? NSTextView)?.isFieldEditor == true }
        capture(window, name: "discussion-find-open")
        find.query = "needle"
        try await wait("all pages found") { find.status == "1 of 3" }
        require(find.matches.count == 3 && session.pageAfter == 0, "all pages searched without losing initial page")
        try await requireRenderedHighlight(scroll: scroll, match: find.matches[0], expected: "needle")
        WorkbenchFind.perform(.nextMatch, model: model, window: window)
        try await wait("second occurrence") { find.status == "2 of 3" }
        try await requireRenderedHighlight(scroll: scroll, match: find.matches[1], expected: "needle")
        WorkbenchFind.perform(.nextMatch, model: model, window: window)
        try await wait("later page navigation") { find.status == "3 of 3" && session.pageAfter == 50 }
        try await requireRenderedHighlight(scroll: scroll, match: find.matches[2], expected: "NEEDLE")
        require(scroll.contentView.bounds.minY > 300, "deep match must scroll the enclosing viewport")
        WorkbenchFind.perform(.nextMatch, model: model, window: window)
        try await wait("wrap to first page") { find.status == "1 of 3" && session.pageAfter == 0 }
        WorkbenchFind.perform(.previousMatch, model: model, window: window)
        try await wait("backward wrap") { find.status == "3 of 3" }
        find.query = "a bold phrase"
        try await wait("phrase across markup") { find.status == "1 of 1" }
        try await requireRenderedHighlight(scroll: scroll, match: find.matches[0], expected: "A bold phrase")
        find.query = "not-present-anywhere"
        try await wait("no matches") { find.status == "No matches" }
        find.query = "needle"
        find.query = "Café"
        try await wait("latest query wins") { find.status == "1 of 2" }
        require(find.matches.count == 2, "UTF-16 offsets after emoji must be retained")
        try await requireRenderedHighlight(scroll: scroll, match: find.matches[0], expected: "Café")
        session.showSource = true
        try await wait("source Find") { find.status == "1 of 2" && !all(ConversationSourceTextView.self, in: scroll).isEmpty }
        find.query = "**needle**"
        try await wait("Markdown search") { find.status == "1 of 1" }
        guard let source = all(ConversationSourceTextView.self, in: scroll).first(where: { $0.messageID == find.matches[0].messageID }) else {
            fatalError("source match missing")
        }
        require((source.string as NSString).substring(with: source.selectedRange()) == "**needle**", "source selection must match exact Markdown range")
        require(session.body == "Unsent reply must survive Find.", "Find must preserve unsent input")
        guard let escape = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
            windowNumber: window.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
            isARepeat: false, keyCode: 53) else { fatalError("missing Escape event") }
        scroll.keyDown(with: escape)
        require(!find.isVisible && model.isChatVisible, "first Escape closes Find only")
        WorkbenchFind.performDiscussion(window: window)
        require(find.isVisible, "Ctrl-F route opens discussion Find")
        try await wait("reopened query") { find.status == "1 of 1" }
        find.query = "Café"
        find.close()
        let closedPage = session.pageAfter
        try await Task.sleep(for: .milliseconds(250))
        require(!find.isVisible && session.pageAfter == closedPage && find.matches.isEmpty, "dismissal cancels pending search")
        session.showSource = false
        await session.loadMessages(after: 0)
        try await wait("rendered transcript restored") { scroll.isReadyForFind && !scroll.messageReaders.isEmpty }
        // Inline/detached editors reuse the same transcript target and must not need a focused workbench model.
        for inline in [true, false] {
            let detached = inline ? nil : DetachedConversationWindow(session: session, didClose: {})
            let editor: NSWindow
            if let detached {
                editor = detached.window
            } else {
                editor = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 440, height: 680),
                    styleMask: [.titled, .resizable], backing: .buffered, defer: false)
                editor.isReleasedWhenClosed = false
                let overlay = ReaderDiscussionOverlay()
                editor.contentView = overlay
                overlay.update(session: session,
                    placement: RenderedDiscussionPlacement(documentX: 8, documentY: 16, width: 420,
                        height: 24, viewportWidth: 440, scrollX: 0, scrollY: 0),
                    generation: 1, dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
            }
            editor.orderFront(nil)
            try await wait("alternate editor") { all(ConversationTranscriptScrollView.self, in: editor.contentView).first?.isReadyForFind == true }
            guard let alternate = all(ConversationTranscriptScrollView.self, in: editor.contentView).first, let alternateFind = alternate.find else {
                fatalError("missing alternate Find")
            }
            guard let alternateComposer = all(NSTextView.self, in: editor.contentView)
                .first(where: { $0.isEditable && $0.accessibilityLabel() == "Message" }) else { fatalError("missing alternate composer") }
            editor.makeFirstResponder(alternateComposer)
            WorkbenchFind.perform(.showFindInterface, model: nil, window: editor)
            require(alternateFind.isVisible, "composer focus must route to its discussion even inside the document overlay")
            alternateFind.query = "needle"
            try await wait("alternate Find match") { alternateFind.status == "1 of 3" }
            try await requireRenderedHighlight(scroll: alternate, match: alternateFind.matches[0], expected: "needle")
            require(all(NSTextView.self, in: editor.contentView).contains { $0.isEditable && $0.accessibilityLabel() == "Message" }, "Find retains the composer at compact width")
            require(editor.contentLayoutRect.contains(alternateComposer.convert(alternateComposer.bounds, to: nil)),
                "Find must keep the complete composer inside the production presentation")
            capture(editor, name: inline ? "discussion-find-inline" : "discussion-find-detached")
            editor.close()
        }
        window.setContentSize(NSSize(width: 900, height: 600))
        WorkbenchFind.performDiscussion(window: window)
        find.query = "needle"
        try await wait("compact Find") { find.status == "1 of 3" }
        capture(window, name: "discussion-find-compact")
        require(session.body == "Unsent reply must survive Find.", "draft survives all presentations")
        find.close()
        model.isChatVisible = false
        try await wait("reader returns") { all(InlineReaderHost.self, in: window.contentView).contains { $0.verticalScrollOwner == .webContent } }
        guard let reader = all(InlineReaderHost.self, in: window.contentView).first(where: { $0.verticalScrollOwner == .webContent }) else { fatalError("reader missing") }
        window.makeFirstResponder(reader.webView)
        WorkbenchFind.perform(.showFindInterface, model: model, window: window)
        require(all(NSSearchField.self, in: reader).contains { $0.identifier?.rawValue == "document-find" }, "document Find route must remain intact")
        print("NATIVE_DISCUSSION_FIND_PAGINATION=PASS MATCH_NAVIGATION=PASS RENDERED_AND_SOURCE_HIGHLIGHT=PASS ESCAPE_AND_DRAFT=PASS INLINE_AND_DETACHED=PASS DOCUMENT_FIND=PASS")
        if CommandLine.arguments.contains("--keep-find-fixture") {
            let destination = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/find-ui-\(UUID())")
            try FileManager.default.copyItem(at: fixture, to: destination)
            print("FIND_UI_FIXTURE=\(destination.path) DRAFT_ID=\(session.id)")
        }
    }

    private static func requireRenderedHighlight(scroll: ConversationTranscriptScrollView, match: ConversationFind.Match, expected: String) async throws {
        guard let host = scroll.messageReaders.first(where: { $0.discussionMessageID == match.messageID }) else { fatalError("missing message renderer") }
        let result = try await host.webView.evaluateJavaScript("Array.from(CSS.highlights.get('discussion-find') || []).map(range => range.toString()).join('')") as? String
        require(result == expected, "rendered range mismatch: \(result ?? "nil") versus \(expected)")
    }

    private static func capture(_ window: NSWindow, name: String) {
        guard let view = window.contentView?.superview,
              let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { fatalError("capture unavailable") }
        view.cacheDisplay(in: view.bounds, to: bitmap)
        try? bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/\(name).png"))
    }
    private static func require(_ condition: Bool, _ message: String) { if !condition { fatalError(message) } }
    private static func wait(_ label: String, until condition: () -> Bool) async throws {
        for _ in 0..<400 {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(25))
        }
        fatalError("Timed out: \(label)")
    }
    private static func all<T: NSView>(_ type: T.Type, in view: NSView?) -> [T] {
        guard let view else { return [] }
        return ((view as? T).map { [$0] } ?? []) + view.subviews.flatMap { all(type, in: $0) }
    }
}
