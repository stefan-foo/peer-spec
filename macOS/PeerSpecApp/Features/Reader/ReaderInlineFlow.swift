import AppKit
import SwiftUI
import WebKit

/// Full documents scroll in WebKit; fully measured message bodies belong to the native transcript.
enum ReaderVerticalScrollOwner {
    case webContent, enclosingScrollView
}

/// WebKit owns document flow; native proposal actions and a stable discussion overlay sit above it.
@MainActor
final class InlineReaderHost: NSView, WorkbenchFindTarget {
    let webView: WKWebView
    var discussionMessageID: String?
    var verticalScrollOwner: ReaderVerticalScrollOwner = .webContent
    private let controls = InlineReaderControlLayer()
    let discussionOverlay = ReaderDiscussionOverlay()
    private var notice: NSHostingView<ReaderUnplacedProposals>?
    private var noticeHeight: CGFloat = 0
    private var noticeKey = ""
    private var findBar: ReaderFindBar?

    init(webView: WKWebView) {
        self.webView = webView
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        addSubview(webView)
        addSubview(controls)
        addSubview(discussionOverlay)
    }

    required init?(coder: NSCoder) { nil }
    override var isFlipped: Bool { true }
    override func layout() {
        super.layout()
        notice?.frame = CGRect(x: 0, y: 0, width: bounds.width, height: noticeHeight)
        let findHeight: CGFloat = findBar?.isHidden == false ? 36 : 0
        findBar?.frame = CGRect(x: 0, y: noticeHeight, width: bounds.width, height: findHeight)
        let readerBounds = CGRect(x: 0, y: noticeHeight + findHeight, width: bounds.width,
                                  height: max(0, bounds.height - noticeHeight - findHeight))
        webView.frame = readerBounds
        controls.frame = readerBounds
        discussionOverlay.frame = readerBounds
    }
    @discardableResult func performFind(_ action: NSTextFinder.Action) -> Bool {
        guard verticalScrollOwner == .webContent else { return false }
        if findBar == nil {
            let bar = ReaderFindBar(webView: webView)
            bar.close = { [weak self, weak bar] in bar?.isHidden = true; self?.needsLayout = true }
            bar.isHidden = true
            findBar = bar
            addSubview(bar)
        }
        findBar?.isHidden = false
        needsLayout = true
        layoutSubtreeIfNeeded()
        if action == .showFindInterface { findBar?.focus() }
        else { findBar?.search(backwards: action == .previousMatch) }
        return true
    }

    /// Intercept vertical wheels before WebKit's internal content view can consume them.
    /// Mouse selection, links and horizontal code/table scrolling still reach WebKit.
    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let target = super.hitTest(point) else { return nil }
        if let event = NSApp.currentEvent, ownsNativeScroll(event) { return self }
        return target
    }

    override func scrollWheel(with event: NSEvent) {
        if ownsNativeScroll(event) {
            enclosingScrollView?.scrollWheel(with: event)
        } else {
            webView.scrollWheel(with: event)
        }
    }

    private func ownsNativeScroll(_ event: NSEvent) -> Bool {
        verticalScrollOwner == .enclosingScrollView && event.type == .scrollWheel
            && abs(event.scrollingDeltaY) >= abs(event.scrollingDeltaX)
    }
    func install(_ view: NSView) { controls.addSubview(view) }

    func showUnplaced(_ entries: [ReaderProposalEntry]) {
        let key = entries.map { "\($0.detail.summary.proposalId)/\($0.diagnostic ?? "")" }.joined(separator: ";")
        guard key != noticeKey else { return }
        noticeKey = key
        notice?.removeFromSuperview()
        notice = nil
        noticeHeight = min(216, CGFloat(entries.count) * 72)
        if !entries.isEmpty {
            let view = NSHostingView(rootView: ReaderUnplacedProposals(entries: entries))
            notice = view
            addSubview(view)
        }
        needsLayout = true
    }
}

/// Transparent outside native controls, so document selection and gutter clicks reach WebKit.
@MainActor
private final class InlineReaderControlLayer: NSView {
    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? {
        let target = super.hitTest(point)
        return target === self ? nil : target
    }
}

/// Measures native content at the renderer's current width without scaling controls during document zoom.
@MainActor
private final class InlineReaderControl: NSHostingView<AnyView> {
    var heightChanged: (() -> Void)?
    private var content = AnyView(EmptyView())
    private var measuredWidth: CGFloat = 0
    private var measuredHeight: CGFloat = 0
    private var hasMeasuredHeight = false

    init(content: AnyView) {
        self.content = content
        super.init(rootView: content)
        configureOverlay()
        isHidden = true
    }
    required init(rootView: AnyView) {
        super.init(rootView: rootView)
        configureOverlay()
    }
    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("Use content initialization") }

    private func configureOverlay() {
        isFlipped = true
        wantsLayer = true
        layer?.masksToBounds = true
    }

    func update(content: AnyView) {
        self.content = content
        rootView = AnyView(
            content
                .frame(width: max(1, measuredWidth), alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
        )
    }

    func place(in rect: CGRect) {
        if abs(measuredWidth - rect.width) > 0.5 {
            measuredWidth = rect.width
            update(content: content)
        }
        frame = rect
        needsLayout = true
        layoutSubtreeIfNeeded()
        isHidden = !hasMeasuredHeight || rect.height + 0.5 < preferredHeight
    }

    override func layout() {
        super.layout()
        guard measuredWidth > 0 else { return }
        let height = ceil(fittingSize.height)
        guard height.isFinite, height > 0 else { return }
        let changed = abs(height - measuredHeight) >= 1
        measuredHeight = height
        hasMeasuredHeight = true
        if changed { heightChanged?() }
    }

    var preferredHeight: CGFloat { max(1, measuredHeight) }
}

/// Owns only reader presentation and measured geometry; shared sessions retain drafts, runs and decisions.
@MainActor
final class ReaderInlineFlow {
    private weak var host: InlineReaderHost?
    private let proposals = ReaderProposalFlow()
    private var generation: UInt64 = 0
    private var ready = false
    private var controls: [String: InlineReaderControl] = [:]
    private var updateTask: Task<Void, Never>?
    private var needsUpdate = false
    private var pointsPerCSSPixel: CGFloat = 1
    private var lastDescriptors: Data?
    private var failure: @MainActor (String?) -> Void = { _ in }

    func attach(_ host: InlineReaderHost) {
        self.host = host
        proposals.didChange = { [weak self] in self?.scheduleUpdate() }
    }

    func update(snapshot: DocumentSnapshot?,
                discussionSessions: [ConversationSession],
                outstandingProposals: [ProposalSummary]? = nil,
                generation: UInt64, ready: Bool,
                failure: @escaping @MainActor (String?) -> Void) {
        proposals.update(snapshot: snapshot, sessions: discussionSessions, outstanding: outstandingProposals)
        self.failure = failure
        if self.generation != generation || !self.ready {
            lastDescriptors = nil
            controls.values.forEach { $0.isHidden = true }
        }
        self.generation = generation
        self.ready = ready
        scheduleUpdate()
    }

    func cancel() {
        updateTask?.cancel()
        proposals.cancel()
        controls.values.forEach { $0.removeFromSuperview() }
        controls.removeAll()
        host = nil
    }

    private func scheduleUpdate() {
        needsUpdate = true
        guard updateTask == nil else { return }
        updateTask = Task { [weak self] in
            await Task.yield()
            guard let self else { return }
            repeat {
                self.needsUpdate = false
                await self.publish()
            } while self.needsUpdate && !Task.isCancelled
            self.updateTask = nil
        }
    }

    private func publish() async {
        guard ready, let host else { return }
        var descriptors: [[String: Any]] = []
        var nativeIDs = Set<String>()
        var unplaced: [ReaderProposalEntry] = []
        for entry in proposals.entries {
            // Keep complete proposal passages together within the renderer's bounded 128-slot protocol.
            if entry.passages.isEmpty {
                unplaced.append(entry)
                continue
            }
            guard descriptors.count + entry.passages.count * 2 <= 120 else {
                unplaced.append(ReaderProposalEntry(session: entry.session, presentation: entry.presentation,
                    relativePath: entry.relativePath, passages: [],
                    diagnostic: "This suggestion exceeds the remaining inline display limit."))
                continue
            }
            for passage in entry.passages {
                let state = entry.detail.summary.status == .pending ? "pending" : "conflicted"
                // The hosted controls are created once per id, so a blocked decision (a source operation in
                // flight or awaiting recovery) must change the id for the controls to be rebuilt.
                let recovery = !entry.presentation.decisions.reject.isAvailable
                let prefix = entry.detail.summary.proposalId + "-" + state
                    + (recovery ? "-recovery" : "") + "-hunk-" + passage.blockId
                let actionID = prefix + "-actions"
                nativeIDs.insert(actionID)
                install(id: actionID, content: AnyView(ReaderProposalActions(
                    session: entry.session, review: entry.session.review, presentation: entry.presentation,
                    relativePath: entry.relativePath, blockID: passage.blockId
                )))
                descriptors.append(["id": prefix, "spanIndex": Int(passage.spanIndex),
                                    "height": 0, "markup": passage.markup])
                descriptors.append(["id": actionID, "spanIndex": Int(passage.spanIndex),
                                    "height": cssHeight(actionID)])
            }
        }
        host.showUnplaced(unplaced)
        for id in Array(controls.keys) where !nativeIDs.contains(id) {
            controls.removeValue(forKey: id)?.removeFromSuperview()
        }
        do {
            let encoded = try JSONSerialization.data(withJSONObject: descriptors, options: [.sortedKeys])
            let requestedGeneration = generation
            if encoded != lastDescriptors {
                let accepted = try await host.webView.callAsyncJavaScript(
                    "return await window.peerSpecSetInlineSlots(slots, generationID)",
                    arguments: ["slots": descriptors, "generationID": String(requestedGeneration)],
                    in: nil, contentWorld: .page
                )
                guard generation == requestedGeneration, accepted as? Bool == true else { return }
                lastDescriptors = encoded
            }
        } catch {
            guard ready else { return }
            failure("Inline discussion layout could not update: \(error.localizedDescription)")
        }
    }

    private func install(id: String, content: AnyView) {
        if controls[id] == nil {
            let control = InlineReaderControl(content: content)
            control.heightChanged = { [weak self] in self?.scheduleUpdate() }
            controls[id] = control
            host?.install(control)
        }
    }

    private func cssHeight(_ id: String) -> CGFloat {
        (controls[id]?.preferredHeight ?? 1) / pointsPerCSSPixel
    }

    /// Applies a renderer `inlineSlots` report to the native controls. Full rectangles retain
    /// negative/offscreen origins; clipping must not shift a partially visible composer.
    /// - Returns: `false` when the payload breaks the renderer protocol's limits; `true` otherwise, including
    ///   when no host is attached or the reader has no width yet and there is nothing to place.
    func receiveGeometry(_ body: [String: Any], limits: RendererProtocol.Limits) -> Bool {
        guard let width = limits.measurement(body["viewportWidth"]), width > 0,
              let height = limits.measurement(body["viewportHeight"]), height > 0,
              let slots = body["slots"] as? [[String: Any]], slots.count <= limits.maximumInlineSlots else {
            return false
        }
        guard let host else { return true }
        let scale = host.webView.bounds.width / width
        guard scale.isFinite, scale > 0 else { return true }
        let changedScale = abs(pointsPerCSSPixel - scale) > 0.001
        pointsPerCSSPixel = scale
        var visible = Set<String>()
        for slot in slots {
            guard let id = slot["id"] as? String, let control = controls[id],
                  let x = limits.measurement(slot["x"]), let y = limits.measurement(slot["y"]),
                  let w = limits.measurement(slot["width"]), w > 0,
                  let h = limits.measurement(slot["height"]), h >= 0 else { continue }
            let rect = CGRect(x: x * scale, y: y * scale, width: w * scale, height: max(1, h * scale))
            control.place(in: rect)
            if !rect.intersects(host.webView.bounds) { control.isHidden = true }
            visible.insert(id)
        }
        for (id, control) in controls where !visible.contains(id) { control.isHidden = true }
        if changedScale { scheduleUpdate() }
        return true
    }
}
