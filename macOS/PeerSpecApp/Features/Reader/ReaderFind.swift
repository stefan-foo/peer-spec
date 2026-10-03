import AppKit
import WebKit

/// A focused native region chooses whether Find searches the catalog, a document or a discussion.
@MainActor protocol WorkbenchFindTarget: AnyObject {
    @discardableResult func performFind(_ action: NSTextFinder.Action) -> Bool
}

/// Routes through actual keyboard focus, with the visible document as the toolbar-focus fallback.
@MainActor enum WorkbenchFind {
    static func perform(_ action: NSTextFinder.Action, model: WorkbenchViewModel?, window: NSWindow? = nil) {
        let targetWindow = window ?? NSApp.keyWindow
        var responder = targetWindow?.firstResponder
        while let current = responder {
            if let target = current as? WorkbenchFindTarget, target.performFind(action) { return }
            responder = current.nextResponder
        }
        if let root = targetWindow?.contentView, let discussion = findDiscussion(in: root),
           discussion.performFind(action) { return }
        if model?.selectedDocumentPath != nil, let root = targetWindow?.contentView,
           findDocument(in: root, action: action) { return }
        if action == .showFindInterface { model?.activateCatalogSearch() }
    }

    /// Ctrl-F explicitly targets the visible discussion, including when the composer has focus.
    static func performDiscussion(window: NSWindow? = nil) {
        if let root = (window ?? NSApp.keyWindow)?.contentView {
            findDiscussion(in: root)?.performFind(.showFindInterface)
        }
    }

    private static func findDiscussion(in view: NSView) -> ConversationTranscriptScrollView? {
        guard !view.isHiddenOrHasHiddenAncestor else { return nil }
        if let transcript = view as? ConversationTranscriptScrollView { return transcript }
        return view.subviews.lazy.compactMap { findDiscussion(in: $0) }.first
    }

    private static func findDocument(in view: NSView, action: NSTextFinder.Action) -> Bool {
        guard !view.isHiddenOrHasHiddenAncestor else { return false }
        if let host = view as? InlineReaderHost, host.performFind(action) { return true }
        if view is NSScrollView, let target = view as? WorkbenchFindTarget, target.performFind(action) { return true }
        return view.subviews.contains { findDocument(in: $0, action: action) }
    }
}

/// Native document find controls use WebKit's text finder, without rewriting rendered source nodes.
@MainActor final class ReaderFindBar: NSStackView, NSSearchFieldDelegate {
    private weak var webView: WKWebView?
    private let field = NSSearchField()
    private let status = NSTextField(labelWithString: "")
    private var searchTask: Task<Void, Never>?
    private var request: UInt64 = 0
    var close: () -> Void = {}

    init(webView: WKWebView) {
        self.webView = webView
        super.init(frame: .zero)
        orientation = .horizontal
        spacing = 8
        edgeInsets = NSEdgeInsets(top: 4, left: 12, bottom: 4, right: 12)
        field.placeholderString = "Find in document"
        field.setAccessibilityLabel("Find in document")
        field.identifier = NSUserInterfaceItemIdentifier("document-find")
        field.sendsWholeSearchString = true
        field.delegate = self
        field.target = self
        field.action = #selector(nextMatch)
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        addArrangedSubview(field)
        status.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        status.setContentHuggingPriority(.required, for: .horizontal)
        addArrangedSubview(status)
        for (title, symbol, action) in [("Previous match", "chevron.up", #selector(previousMatch)),
                                         ("Next match", "chevron.down", #selector(nextMatch)),
                                         ("Close find", "xmark", #selector(closeFind))] {
            let button = NSButton(title: title, target: self, action: action)
            button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
            button.imagePosition = .imageOnly
            button.bezelStyle = .accessoryBarAction
            button.toolTip = title
            button.setAccessibilityLabel(title)
            addArrangedSubview(button)
        }
    }

    required init?(coder: NSCoder) { nil }

    func focus() { window?.makeFirstResponder(field); field.selectText(nil) }
    func search(backwards: Bool = false) {
        searchTask?.cancel()
        request &+= 1
        let current = request
        let configuration = WKFindConfiguration()
        configuration.backwards = backwards
        configuration.caseSensitive = false
        configuration.wraps = true
        let text = field.stringValue
        webView?.find(text, configuration: configuration) { [weak self] result in
            guard let self, request == current else { return }
            status.stringValue = text.isEmpty || result.matchFound ? "" : "No matches"
        }
    }
    func controlTextDidChange(_ notification: Notification) {
        searchTask?.cancel()
        request &+= 1
        searchTask = Task { [weak self] in
            do { try await Task.sleep(for: .milliseconds(100)) } catch { return }
            self?.search()
        }
    }
    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if commandSelector == #selector(NSResponder.cancelOperation(_:)) { closeFind(); return true }
        return false
    }
    @objc private func nextMatch() { search() }
    @objc private func previousMatch() { search(backwards: true) }
    @objc private func closeFind() {
        searchTask?.cancel()
        request &+= 1
        let hostWindow = window
        close()
        if let webView { hostWindow?.makeFirstResponder(webView) }
    }
}
