import AppKit
import SwiftUI
import WebKit

/// Main-actor, presentation-only Find state for one editor. Searches all posted pages without
/// touching unsent input; query changes and dismissal cancel outstanding reads and navigation.
@MainActor
final class ConversationFind: ObservableObject {
    /// A UTF-16 range in rendered text (or Markdown in source mode), with its owning transcript page.
    struct Match {
        let messageID: String
        let pageAfter: Int64
        let range: NSRange
    }

    @Published var query = "" { didSet { if query != oldValue { search() } } }
    @Published private(set) var isVisible = false
    @Published private(set) var focusRevision = 0
    @Published private(set) var status = ""
    private(set) var matches: [Match] = []
    private(set) var selectedIndex: Int?
    private weak var session: ConversationSession?
    private weak var viewport: ConversationTranscriptScrollView?
    private var task: Task<Void, Never>?
    private var request: UInt64 = 0

    func attach(session: ConversationSession, viewport: ConversationTranscriptScrollView) {
        self.session = session
        self.viewport = viewport
    }

    func perform(_ action: NSTextFinder.Action) {
        if action == .showFindInterface {
            let reopening = !isVisible
            isVisible = true
            focusRevision += 1
            if reopening { search() }
        } else if action == .hideFindInterface {
            close()
        } else {
            navigate(backwards: action == .previousMatch)
        }
    }

    func close() {
        task?.cancel()
        request &+= 1
        isVisible = false
        status = ""
        matches = []
        selectedIndex = nil
        viewport?.clearFindHighlight()
        if let viewport { viewport.window?.makeFirstResponder(viewport) }
    }

    /// A changed transcript revision or display mode invalidates text ranges and rereads posted pages.
    func refresh() { if isVisible && !query.isEmpty { search() } }

    private func search() {
        task?.cancel()
        request &+= 1
        let current = request
        matches = []
        selectedIndex = nil
        viewport?.clearFindHighlight()
        guard isVisible, !query.isEmpty, let session else { status = ""; return }
        let text = query
        let source = session.showSource
        status = "Searching…"
        task = Task { [weak self, weak session] in
            guard let self, let session else { return }
            do {
                try await Task.sleep(for: .milliseconds(100))
                let version = try await session.messageVersionForFind()
                var after: Int64 = 0
                var found: [Match] = []
                while true {
                    try Task.checkCancellation()
                    guard let messagePage = try await session.messagePageForFind(after: after) else { break }
                    let page = messagePage.messages
                    let texts: [String]
                    if source {
                        texts = page.map(\.body)
                    } else {
                        guard let webView = viewport?.messageReaders.first?.webView else {
                            throw WorkbenchError.unavailable("The discussion renderer is not ready. Try Find again.")
                        }
                        var rendered: [String]?
                        for _ in 0..<200 {
                            try Task.checkCancellation()
                            let value = try await webView.callAsyncJavaScript(
                                "return window.peerSpecDiscussionTexts?.(markup) ?? null",
                                arguments: ["markup": page.map(\.html)], in: nil, contentWorld: .page)
                            if let result = value as? [String] { rendered = result; break }
                            try await Task.sleep(for: .milliseconds(25))
                        }
                        guard let rendered, rendered.count == page.count else {
                            throw WorkbenchError.unavailable("The discussion text could not be searched.")
                        }
                        texts = rendered
                    }
                    for (message, body) in zip(page, texts) {
                        try Task.checkCancellation()
                        let string = body as NSString
                        var remaining = NSRange(location: 0, length: string.length)
                        while remaining.length > 0 {
                            let range = string.range(of: text, options: .caseInsensitive, range: remaining)
                            guard range.location != NSNotFound, range.length > 0 else { break }
                            found.append(Match(messageID: message.id, pageAfter: after, range: range))
                            remaining = NSRange(location: NSMaxRange(range), length: string.length - NSMaxRange(range))
                            if found.count.isMultiple(of: 256) {
                                await Task.yield()
                                try Task.checkCancellation()
                            }
                        }
                    }
                    guard messagePage.hasMore, let last = page.last else { break }
                    after = last.ordinal
                    await Task.yield()
                }
                try Task.checkCancellation()
                guard request == current else { return }
                guard try await session.messageVersionForFind() == version else {
                    throw WorkbenchError.unavailable("The discussion changed during search. Try Find again.")
                }
                matches = found
                status = found.isEmpty ? "No matches" : ""
                if !found.isEmpty { await reveal(index: 0, request: current) }
            } catch is CancellationError {
                return
            } catch {
                guard request == current else { return }
                status = WorkbenchErrorPresentation.describe(error)
            }
        }
    }

    func navigate(backwards: Bool = false) {
        guard !matches.isEmpty else { return }
        task?.cancel()
        request &+= 1
        let current = request
        let index = ((selectedIndex ?? (backwards ? 0 : -1)) + (backwards ? -1 : 1) + matches.count) % matches.count
        task = Task { [weak self] in await self?.reveal(index: index, request: current) }
    }

    private func reveal(index: Int, request current: UInt64) async {
        guard matches.indices.contains(index), let session else { return }
        let match = matches[index]
        if !session.messages.contains(where: { $0.id == match.messageID }) {
            await session.loadMessages(after: match.pageAfter)
        }
        guard !Task.isCancelled, request == current else { return }
        guard session.messages.contains(where: { $0.id == match.messageID }) else {
            status = session.failure ?? "The matching message is no longer available."
            return
        }
        selectedIndex = index
        session.transcriptPosition.reveal(match.messageID)
        do {
            // Wait for actual message measurement, never infer rendering success from elapsed time.
            for _ in 0..<200 {
                try Task.checkCancellation()
                guard request == current else { return }
                if let viewport, viewport.isReadyForFind,
                   try await viewport.highlightFind(match, source: session.showSource) {
                    status = "\(index + 1) of \(matches.count)"
                    return
                }
                try await Task.sleep(for: .milliseconds(25))
            }
            status = "The matching message could not be displayed."
        } catch is CancellationError {
            return
        } catch {
            guard request == current else { return }
            status = WorkbenchErrorPresentation.describe(error)
        }
    }
}

/// Compact native discussion Find controls; Escape closes Find before dismissing the discussion.
struct ConversationFindBar: View {
    @ObservedObject var find: ConversationFind
    @FocusState private var isFocused: Bool

    var body: some View {
        HStack(spacing: 6) {
            TextField("Find in discussion", text: $find.query)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("discussion-find")
                .focused($isFocused)
                .onSubmit { find.navigate() }
            if !find.status.isEmpty {
                Text(find.status).font(.caption).foregroundStyle(.secondary)
                    .lineLimit(2).frame(maxWidth: 120, alignment: .trailing).help(find.status)
                    .accessibilityIdentifier("discussion-find-status")
            }
            Button { find.navigate(backwards: true) } label: {
                Label("Previous match", systemImage: "chevron.up").labelStyle(.iconOnly)
            }
            .help("Previous match")
            .disabled(find.matches.isEmpty)
            Button { find.navigate() } label: {
                Label("Next match", systemImage: "chevron.down").labelStyle(.iconOnly)
            }
            .help("Next match")
            .disabled(find.matches.isEmpty)
            Button { find.close() } label: {
                Label("Close find", systemImage: "xmark").labelStyle(.iconOnly)
            }
            .help("Close find")
        }
        .controlSize(.small)
        .onAppear { isFocused = true }
        .onChange(of: find.focusRevision) { _, _ in isFocused = true }
        .onExitCommand { find.close() }
    }
}

/// A read-only source message with native selection, text measurement and exact Find geometry.
struct ConversationSourceMessage: NSViewRepresentable {
    let message: Message

    func makeNSView(context: Context) -> ConversationSourceTextView {
        let view = ConversationSourceTextView(usingTextLayoutManager: false)
        view.isEditable = false
        view.isSelectable = true
        view.isRichText = false
        view.drawsBackground = false
        view.textContainerInset = NSSize(width: 12, height: 12)
        view.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        view.textColor = .textColor
        view.textContainer?.widthTracksTextView = false
        return view
    }

    func updateNSView(_ view: ConversationSourceTextView, context: Context) {
        view.messageID = message.id
        if view.string != message.body { view.string = message.body }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView view: ConversationSourceTextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite, width > 0, let container = view.textContainer,
              let layout = view.layoutManager else { return nil }
        container.containerSize = NSSize(width: max(0, width - 24), height: .greatestFiniteMagnitude)
        layout.ensureLayout(for: container)
        return CGSize(width: width, height: layout.usedRect(for: container).height + 24)
    }
}

/// Identifies a source message to its enclosing AppKit transcript without publishing selection state.
@MainActor
final class ConversationSourceTextView: NSTextView {
    var messageID = ""
}
