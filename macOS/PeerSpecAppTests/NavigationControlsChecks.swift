import AppKit
import SwiftUI
import WebKit

/// Mounted native regressions for catalog limits/order, focus-sensitive find and two-column discussions.
@MainActor enum NavigationControlsChecks {
    static func run(root: URL) async throws {
        let project = root.appendingPathComponent("navigation-project")
        for index in 0..<7 {
            let spec = project.appendingPathComponent(".specs/spec-\(index)")
            try FileManager.default.createDirectory(at: spec, withIntermediateDirectories: true)
            try Data("# Spec \(index)\n\nFind this needle in the document.\n".utf8).write(to: spec.appendingPathComponent("README.md"))
            try Data("# Notes \(index)\n\nA second file for navigation checks.\n".utf8).write(to: spec.appendingPathComponent("NOTES.md"))
            try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSince1970: 2_000_000_000 + Double(index))],
                ofItemAtPath: spec.appendingPathComponent("README.md").path)
        }
        let storage = root.appendingPathComponent("navigation-state")
        let secondPath = root.appendingPathComponent("second-project")
        try FileManager.default.createDirectory(at: secondPath, withIntermediateDirectories: true)
        // One workbench may hold a data directory, so seed it in a scope that ends before the model opens it.
        let (added, second) = try await { () async throws -> (AddProjectResult, AddProjectResult) in
            let seeding = try await Workbench(dataDirectory: storage.path, interface: "NavigationControlsChecks setup")
            return (try await seeding.addProject(operationId: UUID().uuidString, path: project.path, label: "Navigation toolbar breadcrumb", trust: .trusted),
                    try await seeding.addProject(operationId: UUID().uuidString, path: secondPath.path, label: "Second", trust: .trusted))
        }()
        let model = WorkbenchViewModel(arguments: ["navigation-check", "--data-directory", storage.path])
        await model.start()
        guard let workbench = model.workbench else { fatalError("model did not open the data directory") }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1350, height: 850),
            styleMask: [.titled, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        defer { window.close() }
        window.contentViewController = NSHostingController(rootView: WorkbenchView(model: model))
        NSApp.setActivationPolicy(.regular)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        try await wait("catalog outline") { find(NSOutlineView.self, in: window.contentView) != nil }
        guard let outline = find(NSOutlineView.self, in: window.contentView), let first = outline.item(atRow: 0) else {
            fatalError("missing native catalog")
        }
        require(outline.numberOfChildren(ofItem: first) == 6, "five specs plus Show more")
        outline.selectRowIndexes(IndexSet(integer: 6), byExtendingSelection: false)
        try await wait("Show more expansion") { outline.numberOfChildren(ofItem: first) == 8 }
        outline.selectRowIndexes(IndexSet(integer: 8), byExtendingSelection: false)
        try await wait("Show less collapse") { outline.numberOfChildren(ofItem: first) == 6 }
        outline.selectRowIndexes(IndexSet(integer: 6), byExtendingSelection: false)
        try await wait("Show more re-expansion") { outline.numberOfChildren(ofItem: first) == 8 }
        guard let retainedSpec = model.visibleCatalog?.projects.first?.specifications.last else {
            fatalError("missing specification beyond initial limit")
        }
        model.select(.specification(retainedSpec.id))
        try await wait("selected specification loaded") { model.selectedSpecification?.id == retainedSpec.id && !model.isLoadingDocuments }
        // The action is the last child even when the selected specification has document children.
        let collapseRow = outline.row(forItem: outline.child(7, ofItem: first))
        outline.selectRowIndexes(IndexSet(integer: collapseRow), byExtendingSelection: false)
        try await wait("collapse preserves selected specification") { outline.numberOfChildren(ofItem: first) == 7 }
        require(model.selectedSpecification?.id == retainedSpec.id && outline.selectedRow >= 0, "selection retained after collapse")
        model.setSearchQuery("spec-6")
        try await wait("uncapped search result") { model.visibleCatalog?.projects.first?.specifications.count == 1 }
        model.setSearchQuery("")
        model.savePreferences(specificationSort: .alphabeticalDescending)
        try await wait("specification order") { !model.isSavingPreferences }
        require(model.visibleCatalog?.projects.first?.specifications.first?.title == "spec-6", "descending specs")
        model.moveProject(second.projectId, to: 0)
        try await wait("manual order") { !model.isSavingPreferences }
        require(model.visibleCatalog?.projects.first?.id == second.projectId, "manual project move")
        let saved = try await workbench.presentationPreferences()
        require(saved.manualProjectOrder.first == second.projectId && saved.specificationSort == "alphabetical_descending", "saved order")
        model.savePreferences(projectSort: .lastUpdate, specificationSort: .lastUpdate)
        try await wait("filesystem order") { !model.isSavingPreferences }
        require(model.visibleCatalog?.projects.first?.id == added.projectId
            && model.visibleCatalog?.projects.first?.specifications.first?.title == "spec-6", "filesystem modification order")

        guard let spec = model.catalog?.projects.first(where: { $0.id == added.projectId })?.specifications.first,
              let workspace = model.conversations,
              let draftID = await workspace.newGlobalDiscussion(specificationID: spec.id),
              let session = workspace.sessions[draftID] else { fatalError("missing navigation discussion") }
        model.savePreferences(projectSort: .lastActivity)
        try await wait("activity preference") { !model.isSavingPreferences }
        session.body = "Activity belongs to this specification."
        session.postComment()
        try await wait("activity sorting") { !session.isPosting && model.visibleCatalog?.projects.first?.id == added.projectId }
        require(model.visibleCatalog?.projects.first?.specifications.contains { $0.lastActivityAt != nil } == true, "activity refreshed")

        model.select(.document(specificationID: spec.id, relativePath: "README.md"))
        try await wait("reader load") { model.documentSnapshot != nil && find(InlineReaderHost.self, in: window.contentView) != nil }
        guard let host = find(InlineReaderHost.self, in: window.contentView) else { fatalError("missing reader") }
        for _ in 0..<100 {
            let text = try? await host.webView.evaluateJavaScript("document.body.innerText") as? String
            if text?.contains("needle") == true { break }
            try await Task.sleep(for: .milliseconds(30))
        }
        guard let snapshot = model.documentSnapshot else { fatalError("missing discussion test snapshot") }
        model.startSourceDiscussion(snapshot: snapshot, range: NSRange(location: 0, length: 5))
        try await wait("inline discussion") { model.focusedDiscussionID != nil }
        model.isChatVisible = true
        model.select(.specification(spec.id))
        require(model.focusedDiscussionID == nil && !model.isChatVisible,
                "selecting a specification must close discussion presentations")
        model.isChatVisible = true
        model.selectDocument(path: "NOTES.md")
        require(model.focusedDiscussionID == nil && !model.isChatVisible,
                "selecting another file must close discussion presentations")
        model.isChatVisible = true
        model.select(.specification(retainedSpec.id))
        require(model.focusedDiscussionID == nil && !model.isChatVisible,
                "selecting another specification must close discussion presentations")
        model.select(.document(specificationID: spec.id, relativePath: "README.md"))
        try await wait("reader reload after discussion navigation") {
            model.selectedSpecification?.id == spec.id && model.documentSnapshot?.relativePath == "README.md"
        }
        if let outlineEntry = model.documentSnapshot?.outline.first {
            model.isChatVisible = true
            model.requestOutline(outlineEntry)
            require(model.focusedDiscussionID == nil && !model.isChatVisible,
                    "selecting a specification element must close discussion presentations")
        }
        window.setContentSize(NSSize(width: 1350, height: 850))
        model.isOutlineVisible = true
        try await Task.sleep(for: .milliseconds(300))
        window.contentView?.layoutSubtreeIfNeeded()
        guard let host = find(InlineReaderHost.self, in: window.contentView) else {
            fatalError("missing reader after navigation")
        }
        let readerFrame = host.convert(host.bounds, to: nil)
        guard let toolbar = window.toolbar else { fatalError("missing workbench toolbar") }
        require(!toolbar.items.contains { $0.view?.accessibilityIdentifier() == "open-provider-settings" },
                "provider settings must not appear in the reader toolbar")
        require(toolbar.items.contains { $0.itemIdentifier == .flexibleSpace },
                "a native flexible space must separate the path from reader controls")
        let toolbarViews = toolbar.visibleItems?.filter { $0.itemIdentifier != .flexibleSpace }.compactMap(\.view) ?? []
        let titles = toolbarViews.flatMap { textFields(in: $0) }.map(\.stringValue)
        require(titles.contains(spec.title), "the toolbar must show the selected specification title")
        require(!titles.contains("Navigation toolbar breadcrumb"),
                "the specification title must not repeat the project path breadcrumb")
        let trailingEdge = toolbarViews.map { $0.convert($0.bounds, to: nil).maxX }.max() ?? 0
        require(window.frame.width - trailingEdge < 35,
                "reader controls must align to the right edge: \(trailingEdge), width=\(window.frame.width)")
        print("NATIVE_TOOLBAR_RIGHT_ALIGNMENT=PASS")
        if let capture = window.contentView?.superview,
           let bitmap = capture.bitmapImageRepForCachingDisplay(in: capture.bounds) {
            capture.cacheDisplay(in: capture.bounds, to: bitmap)
            try bitmap.representation(using: .png, properties: [:])?.write(
                to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
                    .appendingPathComponent(".build/reader-toolbar-layout.png"))
        }
        require(abs(readerFrame.maxY - window.contentLayoutRect.maxY) < 4,
                "reader must begin immediately below the toolbar: reader=\(readerFrame) layout=\(window.contentLayoutRect)")
        require(window.contentLayoutRect.maxX - readerFrame.maxX >= 340,
                "open document outline must have room for heading titles")
        model.isOutlineVisible = false
        window.makeFirstResponder(host.webView)
        WorkbenchFind.perform(.showFindInterface, model: model, window: window)
        guard let field = find(NSSearchField.self, in: host) else { fatalError("document Find did not open: key=\(NSApp.keyWindow === window), focus=\(String(describing: window.firstResponder)), attached=\(host.window === window), catalog=\(model.isCatalogSearchVisible)") }
        require(!model.isCatalogSearchVisible, "document Find must not activate catalog")
        field.stringValue = "no-such-word-in-fixture"
        field.sendAction(field.action, to: field.target)
        try await wait("find feedback") { textFields(in: host).contains { $0.stringValue == "No matches" } }
        field.stringValue = "needle"
        field.sendAction(field.action, to: field.target)
        try await wait("find match") { !textFields(in: host).contains { $0.stringValue == "No matches" } }
        window.makeFirstResponder(outline)
        WorkbenchFind.perform(.showFindInterface, model: model, window: window)
        require(model.isCatalogSearchVisible, "outline Find must activate catalog")
        model.dismissCatalogSearch()
        model.setReaderMode(.source)
        try await wait("source view") { find(NSTextView.self, in: window.contentView)?.isEditable == false }
        guard let source = find(NSTextView.self, in: window.contentView) else { fatalError("missing source") }
        window.makeFirstResponder(source)
        WorkbenchFind.perform(.showFindInterface, model: model, window: window)
        try await wait("native source find") { source.enclosingScrollView?.isFindBarVisible == true }
        print("NATIVE_CATALOG_LIMIT_ORDER_ACTIVITY=PASS DOCUMENT_AND_CATALOG_FIND=PASS")

        workspace.selectDiscussion(specificationID: spec.id, draftID: draftID)
        model.isChatVisible = true
        try await wait("discussion editor") { textViews(in: window.contentView).contains { $0.isEditable } }
        require(window.sheets.isEmpty, "discussions must appear in main content")
        require(splitViews(in: window.contentView).count >= 2, "discussion split view")
        try await Task.sleep(for: .milliseconds(300))
        window.contentView?.layoutSubtreeIfNeeded()
        guard let discussionSplit = splitViews(in: window.contentView).last else {
            fatalError("missing discussion split")
        }
        let initialListWidth = discussionSplit.subviews[0].frame.width
        require(abs(initialListWidth - 260) < 4,
                "discussion list must retain its 260-point default: \(initialListWidth)")
        discussionSplit.setPosition(380, ofDividerAt: 0)
        try await Task.sleep(for: .milliseconds(100))
        window.contentView?.layoutSubtreeIfNeeded()
        require(abs(discussionSplit.subviews[0].frame.width - 380) < 4,
                "discussion list must widen beyond the former 260-point limit: \(discussionSplit.subviews[0].frame.width)")
        require(discussionSplit.subviews[1].frame.width >= 340,
                "resizing must preserve the conversation's minimum width")
        discussionSplit.setPosition(initialListWidth, ofDividerAt: 0)
        window.contentView?.layoutSubtreeIfNeeded()
        require(abs(discussionSplit.convert(discussionSplit.bounds, to: nil).maxY
                    - window.contentLayoutRect.maxY) < 4,
                "discussions must begin immediately below the toolbar")
        if let content = window.contentView, let capture = content.superview,
           let bitmap = capture.bitmapImageRepForCachingDisplay(in: capture.bounds) {
            capture.cacheDisplay(in: capture.bounds, to: bitmap)
            try bitmap.representation(using: .png, properties: [:])?.write(
                to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/discussion-layout.png"))
        }
        try await wait("discussion transcript") { find(ConversationTranscriptScrollView.self, in: window.contentView) != nil }
        guard let transcript = find(ConversationTranscriptScrollView.self, in: window.contentView),
              let transcriptEscape = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
                isARepeat: false, keyCode: 53) else { fatalError("missing discussion transcript or Escape event") }
        require(window.makeFirstResponder(transcript), "discussion transcript accepts keyboard focus")
        transcript.keyDown(with: transcriptEscape)
        try await wait("Escape dismisses discussions from the transcript") { !model.isChatVisible }
        model.isChatVisible = true
        try await wait("reopened discussion editor after transcript Escape") { session.visibleEditorCount > 0 }
        session.body = "Retain this unsent reply through dismissal."
        guard let composer = textViews(in: window.contentView).first(where: { $0.isEditable && $0.accessibilityLabel() == "Message" }),
              let escape = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
                isARepeat: false, keyCode: 53) else { fatalError("missing composer or Escape event") }
        require(window.makeFirstResponder(composer), "composer accepts keyboard focus")
        composer.keyDown(with: escape)
        try await wait("Escape dismisses discussions") { !model.isChatVisible }
        try await wait("discussion editor unmounted") { session.visibleEditorCount == 0 }
        model.isChatVisible = true
        try await wait("reopened discussion editor") { session.visibleEditorCount > 0 }
        require(session.body == "Retain this unsent reply through dismissal.", "reply retained after Escape")
        print("NATIVE_DISCUSSION_TWO_COLUMN_LAYOUT=PASS DISCUSSION_RESIZING=PASS DISCUSSION_ESCAPE_AND_DRAFT=PASS")
    }

    private static func require(_ condition: Bool, _ message: String) {
        if !condition { fatalError(message) }
    }
    private static func wait(_ label: String, until predicate: () -> Bool) async throws {
        for _ in 0..<200 {
            if predicate() { return }
            try await Task.sleep(for: .milliseconds(25))
        }
        fatalError("Timed out: \(label)")
    }
    private static func find<T: NSView>(_ type: T.Type, in view: NSView?) -> T? {
        guard let view else { return nil }
        if let result = view as? T { return result }
        return view.subviews.lazy.compactMap { find(type, in: $0) }.first
    }
    private static func all<T: NSView>(_ type: T.Type, in view: NSView?) -> [T] {
        guard let view else { return [] }
        return ((view as? T).map { [$0] } ?? []) + view.subviews.flatMap { all(type, in: $0) }
    }
    private static func textFields(in view: NSView?) -> [NSTextField] { all(NSTextField.self, in: view) }
    private static func textViews(in view: NSView?) -> [NSTextView] { all(NSTextView.self, in: view) }
    private static func splitViews(in view: NSView?) -> [NSSplitView] { all(NSSplitView.self, in: view) }
}
