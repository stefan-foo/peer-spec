import AppKit
import SwiftUI
import WebKit

/// Presents discussion rows in a native scrolling viewport; message rendering never owns vertical scrolling.
struct ConversationTranscript: View {
    @ObservedObject var session: ConversationSession
    var compact: Bool
    var find: ConversationFind
    /// A floating card may allocate its transcript height explicitly while source cards remain content-sized.
    var compactHeight: CGFloat? = nil
    @Environment(\.dismissDiscussion) private var dismissDiscussion
    @State private var measuredMessages: Set<String> = []
    @State private var contentHeight: CGFloat = 250

    var body: some View {
        NativeConversationTranscript(
            position: session.transcriptPosition,
            session: session, find: find,
            ready: session.showSource || measuredMessages.isSuperset(of: session.messages.map(\.id)),
            contentHeightChanged: { height in
                if abs(contentHeight - height) > 0.5 { contentHeight = height }
            },
            onEscape: dismissDiscussion,
            content: AnyView(VStack(alignment: .leading, spacing: 0) {
                ForEach(session.messages, id: \.id) { message in
                    ConversationMessageRow(session: session, message: message, measured: {
                        measuredMessages.insert(message.id)
                    })
                    .background(TranscriptMessageAnchor(messageID: message.id).allowsHitTesting(false))
                    ConversationProposalRows(session: session, review: session.review, messageID: message.id)
                }
                ConversationProposalHistoryPaging(review: session.review)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 4))
        )
        .frame(height: compact ? (compactHeight ?? min(250, contentHeight)) : nil)
        .frame(maxHeight: compact ? (compactHeight ?? 250) : .infinity)
    }
}

/// Keeps additional retained proposal versions reachable while message paging remains independent.
private struct ConversationProposalHistoryPaging: View {
    @ObservedObject var review: ProposalReviewSession
    var body: some View {
        if review.hasMore {
            Button("More suggestions") { review.nextPage() }.controlSize(.small)
        }
    }
}

/// Observes proposal decisions independently of message rendering and keeps their original ordering.
private struct ConversationProposalRows: View {
    let session: ConversationSession
    @ObservedObject var review: ProposalReviewSession
    let messageID: String

    var body: some View {
        ForEach(review.suggestions(after: messageID), id: \.proposalId) { proposal in
            InlineProposalSuggestion(session: session, review: review, proposal: proposal)
        }
    }
}

/// Main-actor reading position shared across presentations. An unset anchor opens at the transcript bottom.
/// Only explicit navigation publishes changes.
@MainActor
final class ConversationTranscriptPosition: ObservableObject {
    private(set) var messageID: String?
    private(set) var offset: CGFloat = 0
    @Published private(set) var navigationRevision: UInt64 = 0

    func reveal(_ messageID: String?) {
        self.messageID = messageID
        offset = 0
        navigationRevision &+= 1
    }

    /// Native scrolling records position without invalidating any SwiftUI content.
    func record(messageID: String, offset: CGFloat) {
        self.messageID = messageID
        self.offset = offset
    }
}

/// Bridges the native viewport without observing or publishing user scroll offsets.
private struct NativeConversationTranscript: NSViewRepresentable {
    @ObservedObject var position: ConversationTranscriptPosition
    let session: ConversationSession
    let find: ConversationFind
    let ready: Bool
    let contentHeightChanged: (CGFloat) -> Void
    let onEscape: (@MainActor @Sendable () -> Void)?
    let content: AnyView

    func makeNSView(context: Context) -> ConversationTranscriptScrollView {
        ConversationTranscriptScrollView(position: position)
    }

    func updateNSView(_ view: ConversationTranscriptScrollView, context: Context) {
        view.find = find
        find.attach(session: session, viewport: view)
        view.update(content: content, ready: ready, contentHeightChanged: contentHeightChanged, onEscape: onEscape)
    }
}

/// AppKit owns wheel movement and clipping; SwiftUI measures only when message content or width changes.
@MainActor
final class ConversationTranscriptScrollView: NSScrollView, WorkbenchFindTarget {
    weak var find: ConversationFind?
    var isReadyForFind: Bool { ready }
    var messageReaders: [InlineReaderHost] { descendants(InlineReaderHost.self, in: hostedContent) }

    @discardableResult func performFind(_ action: NSTextFinder.Action) -> Bool {
        guard let find else { return false }
        find.perform(action)
        return true
    }

    func clearFindHighlight() {
        for host in messageReaders {
            host.webView.evaluateJavaScript("window.peerSpecClearDiscussionFind?.()", completionHandler: nil)
        }
        for text in descendants(ConversationSourceTextView.self, in: hostedContent) {
            text.setSelectedRange(NSRange(location: 0, length: 0))
        }
    }

    /// Reveals the measured match in the enclosing viewport, including matches deep inside a long message.
    func highlightFind(_ match: ConversationFind.Match, source: Bool) async throws -> Bool {
        clearFindHighlight()
        if source {
            guard let text = descendants(ConversationSourceTextView.self, in: hostedContent)
                .first(where: { $0.messageID == match.messageID }),
                  NSMaxRange(match.range) <= (text.string as NSString).length,
                  let layout = text.layoutManager, let container = text.textContainer else { return false }
            text.setSelectedRange(match.range)
            text.showFindIndicator(for: match.range)
            let glyphs = layout.glyphRange(forCharacterRange: match.range, actualCharacterRange: nil)
            var rect = layout.boundingRect(forGlyphRange: glyphs, in: container)
            rect.origin.y += text.textContainerOrigin.y
            hostedContent.scrollToVisible(text.convert(rect, to: hostedContent).insetBy(dx: 0, dy: -12))
        } else {
            guard let host = messageReaders.first(where: { $0.discussionMessageID == match.messageID }) else { return false }
            let value = try await host.webView.callAsyncJavaScript(
                "return window.peerSpecHighlightDiscussionFind?.(start, length) ?? null",
                arguments: ["start": match.range.location, "length": match.range.length],
                in: nil, contentWorld: .page)
            try Task.checkCancellation()
            guard let rect = value as? [String: Double], let y = rect["y"], let height = rect["height"] else { return false }
            hostedContent.scrollToVisible(host.convert(NSRect(x: 0, y: y, width: host.bounds.width, height: height),
                to: hostedContent).insetBy(dx: 0, dy: -12))
        }
        didScroll()
        return true
    }

    private func descendants<T: NSView>(_ type: T.Type, in view: NSView) -> [T] {
        ((view as? T).map { [$0] } ?? []) + view.subviews.flatMap { descendants(type, in: $0) }
    }
    private let position: ConversationTranscriptPosition
    private let hostedContent = NSHostingView(rootView: AnyView(EmptyView()))
    private let anchors = NSHashTable<ConversationTranscriptAnchorView>.weakObjects()
    private var content = AnyView(EmptyView())
    private var measuredWidth: CGFloat = 0
    private var ready = false
    private var restoring = false
    private var navigationRevision: UInt64 = 0
    private var heightChanged: (CGFloat) -> Void = { _ in }
    private var onEscape: (@MainActor @Sendable () -> Void)?

    init(position: ConversationTranscriptPosition) {
        self.position = position
        super.init(frame: .zero)
        drawsBackground = false
        hasVerticalScroller = true
        hasHorizontalScroller = false
        autohidesScrollers = true
        borderType = .noBorder
        hostedContent.sizingOptions = []
        documentView = hostedContent
        NotificationCenter.default.addObserver(self, selector: #selector(didScroll),
            name: NSScrollView.didLiveScrollNotification, object: self)
    }

    required init?(coder: NSCoder) { nil }
    deinit { NotificationCenter.default.removeObserver(self) }

    func update(content: AnyView, ready: Bool, contentHeightChanged: @escaping (CGFloat) -> Void,
                onEscape: (@MainActor @Sendable () -> Void)?) {
        let becameReady = !self.ready && ready
        self.content = content
        self.ready = ready
        heightChanged = contentHeightChanged
        self.onEscape = onEscape
        updateContent()
        if becameReady || navigationRevision != position.navigationRevision {
            navigationRevision = position.navigationRevision
            restorePosition()
        }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        var ancestor = superview
        while let view = ancestor {
            if let overlay = view as? ReaderDiscussionOverlay {
                overlay.transcriptScrollView = self
                break
            }
            ancestor = view.superview
        }
    }

    override func layout() {
        super.layout()
        let width = contentSize.width
        guard width > 0, abs(width - measuredWidth) > 0.5 else { return }
        measuredWidth = width
        updateContent()
    }

    private func updateContent() {
        guard measuredWidth > 0 else { needsLayout = true; return }
        hostedContent.rootView = AnyView(content
            .frame(width: measuredWidth, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGSize.self) { $0.size } action: { [weak self] size in
                self?.resizeContent(size)
            })
    }

    private func resizeContent(_ size: CGSize) {
        guard size.width > 0, size.height > 0, size.width.isFinite, size.height.isFinite else { return }
        restoring = true
        hostedContent.setFrameSize(size)
        restoring = false
        heightChanged(size.height)
        restorePosition()
    }

    func register(_ anchor: ConversationTranscriptAnchorView) { anchors.add(anchor) }

    private func restorePosition() {
        guard ready else { return }
        hostedContent.layoutSubtreeIfNeeded()
        let maximum = max(0, hostedContent.bounds.height - contentView.bounds.height)
        let y: CGFloat
        if let id = position.messageID {
            guard let anchor = anchors.allObjects.first(where: { $0.messageID == id }) else { return }
            y = anchor.convert(anchor.bounds, to: hostedContent).minY + position.offset
        } else {
            y = maximum
        }
        restoring = true
        contentView.scroll(to: NSPoint(x: 0, y: min(maximum, max(0, y))))
        reflectScrolledClipView(contentView)
        restoring = false
    }

    @objc private func didScroll() {
        guard ready, !restoring else { return }
        let top = contentView.bounds.minY
        let frames = anchors.allObjects.map { ($0, $0.convert($0.bounds, to: hostedContent)) }
        let visible = frames.filter { $0.1.minY <= top + 1 }.max { $0.1.minY < $1.1.minY }
            ?? frames.min { $0.1.minY < $1.1.minY }
        if let (anchor, frame) = visible {
            position.record(messageID: anchor.messageID, offset: max(0, top - frame.minY))
        }
    }

    override func scrollWheel(with event: NSEvent) {
        super.scrollWheel(with: event)
        didScroll()
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53, find?.isVisible == true {
            find?.close()
            return
        }
        if event.keyCode == 53,
           event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty,
           let onEscape {
            onEscape()
            return
        }
        super.keyDown(with: event)
        didScroll()
    }

    /// Vertical wheels need no hit testing of the hosted SwiftUI/WebKit message tree.
    override func hitTest(_ point: NSPoint) -> NSView? {
        if let event = NSApp.currentEvent, event.type == .scrollWheel,
           abs(event.scrollingDeltaY) >= abs(event.scrollingDeltaX) {
            let location = convert(event.locationInWindow, from: nil)
            return !isHidden && bounds.contains(location) ? self : nil
        }
        return super.hitTest(point)
    }
}

/// Supplies native message bounds for restoration without publishing scroll geometry into SwiftUI.
private struct TranscriptMessageAnchor: NSViewRepresentable {
    let messageID: String
    func makeNSView(context: Context) -> ConversationTranscriptAnchorView {
        ConversationTranscriptAnchorView(messageID: messageID)
    }
    func updateNSView(_ view: ConversationTranscriptAnchorView, context: Context) {}
}

/// A noninteractive marker registered weakly with its enclosing transcript viewport.
@MainActor
final class ConversationTranscriptAnchorView: NSView {
    let messageID: String
    init(messageID: String) {
        self.messageID = messageID
        super.init(frame: .zero)
    }
    required init?(coder: NSCoder) { nil }
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        (enclosingScrollView as? ConversationTranscriptScrollView)?.register(self)
    }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// Keeps sender identity and correction controls native beside each formatted message body.
private struct ConversationMessageRow: View {
    @ObservedObject var session: ConversationSession
    let message: Message
    var measured: () -> Void
    @ScaledMetric(relativeTo: .body) private var avatarSize: CGFloat = 24
    @ScaledMetric(relativeTo: .body) private var bodyInset: CGFloat = 12
    @State private var contentHeight: CGFloat = 44
    @State private var position = CGPoint.zero

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            Image(systemName: message.author.isLocalHuman ? "person.fill" : "sparkles")
                .font(.caption.weight(.semibold))
                .foregroundStyle(Color.accentColor)
                .frame(width: avatarSize, height: avatarSize)
                .background(Color.accentColor.opacity(0.14), in: Circle())
                .accessibilityHidden(true)
                .padding(.leading, 10)
                .padding(.top, 8)
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 6) {
                    Text(message.attributionLabel)
                        .font(.callout.weight(.semibold))
                        .lineLimit(1)
                        .help(message.attributionLabel)
                    Text(ConversationSession.messageTimestamp(message.recordedAt).display)
                        .font(.caption).foregroundStyle(.secondary)
                        .help(ConversationSession.messageTimestamp(message.recordedAt).detail)
                    if let delivery = message.deliveryStatus {
                        Label(delivery.label, systemImage: delivery.symbol)
                            .font(.caption)
                            .fixedSize()
                            .foregroundStyle(message.sync == .rejected ? Color.orange : Color.secondary)
                            .help(delivery.help)
                            .accessibilityIdentifier("message-delivery-\(message.id)")
                    }
                    Spacer(minLength: 4)
                    Button {
                        NSPasteboard.general.clearContents()
                        if !NSPasteboard.general.setString(message.body, forType: .string) {
                            session.failure = "The clipboard could not accept this message."
                        }
                    } label: {
                        Label("Copy message", systemImage: "doc.on.doc").labelStyle(.iconOnly)
                    }
                    .buttonStyle(.borderless)
                    .help("Copy message as Markdown")
                    .accessibilityIdentifier("copy-message-\(message.id)")
                    if session.editingActivity.snapshot?.effectiveMode == .singleWorker {
                        Button { session.prepareWorkerRequest(from: message) } label: { Label("Copy into worker draft", systemImage: "arrow.turn.down.right").labelStyle(.iconOnly) }
                            .buttonStyle(.borderless).help("Copy this posted input into an editable worker request; no job is submitted")
                            .disabled(session.isClosing || !session.body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                    if session.editableMessage?.id == message.id {
                        Button { session.edit(messageID: message.id) } label: {
                            Label("Edit comment", systemImage: "ellipsis").labelStyle(.iconOnly)
                        }
                        .buttonStyle(.borderless).disabled(session.isClosing || session.isCorrecting)
                    }
                }
                .padding(.horizontal, bodyInset)
                .padding(.top, 8)
                if session.showSource {
                    ConversationSourceMessage(message: message)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    RenderedDocumentView(
                        html: "<section class=\"discussion-transcript native-message-body\"><div class=\"discussion-message-body\">\(message.html)</div></section>",
                        revision: "\(message.id):\(message.version)", requestedOutline: nil,
                        generation: UInt64(message.version), position: $position,
                        assetLoader: { _, _ in
                            throw WorkbenchError.unavailable("Message attachments have not been captured.")
                        },
                        documentLink: { path, fragment, generation in
                            guard generation == UInt64(message.version), path.hasPrefix("citation/"),
                                  let fragment, fragment.hasPrefix("L") else { return }
                            let reference = "\(path.dropFirst("citation/".count))#\(fragment)"
                            Task { @MainActor in
                                do {
                                    try await session.openReference(session.saved.specificationId, reference)
                                } catch is CancellationError {
                                    return
                                } catch {
                                    session.failure = WorkbenchErrorPresentation.describe(error)
                                }
                            }
                        },
                        contentHeightChanged: { height in
                            if abs(contentHeight - height) > 0.5 { contentHeight = height }
                            measured()
                        },
                        verticalScrollOwner: .enclosingScrollView,
                        discussionMessageID: message.id
                    )
                    .frame(height: contentHeight)
                }
            }
        }
        .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 10))
        .textSelection(.enabled)
        .padding(.vertical, 5)
        .overlay(alignment: .top) {
            if session.messages.first?.id != message.id { Divider() }
        }
    }
}
