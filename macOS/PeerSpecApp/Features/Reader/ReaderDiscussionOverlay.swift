import AppKit
import SwiftUI

/// Main-actor discussion card anchored below its source block, above the following document content.
/// Renderer measurements are its only position authority; wheel events never predict movement.
@MainActor
final class ReaderDiscussionOverlay: NSView, WorkbenchFindTarget {
    @discardableResult func performFind(_ action: NSTextFinder.Action) -> Bool {
        guard let transcriptScrollView, !transcriptScrollView.isHiddenOrHasHiddenAncestor else { return false }
        return transcriptScrollView.performFind(action)
    }
    private var content: NSHostingView<AnyView>?
    weak var transcriptScrollView: ConversationTranscriptScrollView?
    weak var skillCompletionView: SkillCompletionListView?
    private var discussionID: String?
    private var generation: UInt64?
    private var placement: RenderedDiscussionPlacement?
    private var preferredHeight: CGFloat = 150
    private var preferredWidth: CGFloat?
    private var resizeHandle: DiscussionResizeHandle?
    private var needsOpeningAnimation = false
    private var needsOpeningReveal = false
    /// Reports the measured opening height once; subsequent resizing does not steal document scrolling.
    var revealOpeningCard: (@MainActor (CGFloat) -> Void)?

    override var isFlipped: Bool { true }

    func update(
        session: ConversationSession?, placement: RenderedDiscussionPlacement?, generation: UInt64,
        dismiss: @escaping @MainActor () -> Void,
        detach: @escaping @MainActor (ConversationSession) -> Void,
        revealAnchor: (@MainActor (DiscussionAnchor) -> Void)?,
        requestReattachment: (@MainActor (ConversationSession) -> Void)?,
        blockSessions: [ConversationSession] = [],
        tabLayout: InlineDiscussionTabLayout = .arrows,
        selectDiscussion: @escaping @MainActor (String) -> Void = { _ in },
        addDiscussion: @escaping @MainActor () -> Void = {}
    ) {
        let staysOnBlock = self.generation == generation
            && discussionID.map { oldID in blockSessions.contains(where: { $0.id == oldID }) } == true
            && session.map { newSession in blockSessions.contains(where: { $0.id == newSession.id }) } == true
        if self.generation != generation || (discussionID != session?.id && !staysOnBlock) {
            // End the SwiftUI editor lifecycle before releasing its AppKit host.
            content?.rootView = AnyView(EmptyView())
            content?.removeFromSuperview()
            resizeHandle?.removeFromSuperview()
            resizeHandle = nil
            content = nil
            self.placement = nil
        }
        discussionID = session?.id
        self.generation = generation
        guard let session else { return }
        if self.placement != placement {
            self.placement = placement
        }
        guard placement != nil else {
            content?.isHidden = true
            resizeHandle?.isHidden = true
            return
        }
        let editor = InlineDiscussionPopover(
            session: session, dismiss: dismiss, detach: { detach(session) },
            revealAnchor: revealAnchor, requestReattachment: requestReattachment,
            blockSessions: blockSessions, tabLayout: tabLayout,
            selectDiscussion: selectDiscussion, addDiscussion: addDiscussion
        )
        let measuredEditor = AnyView(editor
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { [weak self] height in
                guard let self, height.isFinite, height > 0 else { return }
                if self.needsOpeningReveal {
                    self.needsOpeningReveal = false
                    self.revealOpeningCard?(height)
                }
                guard abs(self.preferredHeight - height) > 0.5 else { return }
                self.preferredHeight = height
                self.needsLayout = true
            })
        if let content {
            content.rootView = measuredEditor
        } else {
            let card = NSHostingView(rootView: measuredEditor)
            card.wantsLayer = true
            card.layer?.cornerRadius = 12
            card.layer?.cornerCurve = .continuous
            card.layer?.borderWidth = 1
            card.layer?.shadowOpacity = 0.14
            card.layer?.shadowRadius = 9
            card.layer?.shadowOffset = NSSize(width: 0, height: -2)
            card.layer?.masksToBounds = false
            content = card
            needsOpeningAnimation = true
            needsOpeningReveal = true
            addSubview(card)
            let handle = DiscussionResizeHandle()
            handle.resize = { @MainActor [weak self] delta in
                guard let self, let content = self.content else { return }
                let availableWidth = max(0, self.bounds.maxX - content.frame.minX - 8)
                self.preferredWidth = min(availableWidth, max(min(420, availableWidth), content.frame.width + delta))
                self.needsLayout = true
                self.layoutSubtreeIfNeeded()
            }
            resizeHandle = handle
            addSubview(handle)
        }
        needsLayout = true
    }

    override func layout() {
        super.layout()
        guard let content, let placement,
              let source = placement.rect(in: bounds),
              bounds.width > 0, bounds.height > 0 else { return }
        let availableWidth = max(0, bounds.maxX - source.minX - 8)
        let initialWidth = min(source.width, max(420, source.width * 2 / 3))
        let cardWidth = min(availableWidth, preferredWidth ?? initialWidth)
        let proposedFrame = NSRect(x: source.minX, y: source.maxY + 8,
                                   width: cardWidth, height: preferredHeight)
        content.frame = backingAlignedRect(proposedFrame, options: .alignAllEdgesNearest)
        content.layer?.shadowPath = CGPath(roundedRect: content.bounds, cornerWidth: 12,
                                          cornerHeight: 12, transform: nil)
        // Clipping, rather than viewport clamping, keeps the card attached to the commented passage.
        content.isHidden = !content.frame.intersects(bounds)
        resizeHandle?.frame = NSRect(x: content.frame.maxX - 8, y: content.frame.minY + 12,
                                    width: 12, height: max(0, content.frame.height - 24))
        resizeHandle?.isHidden = content.isHidden
        if needsOpeningAnimation, !content.isHidden {
            needsOpeningAnimation = false
            if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                let drop = CABasicAnimation(keyPath: "transform.translation.y")
                drop.fromValue = -8
                drop.toValue = 0
                drop.duration = 0.12
                drop.timingFunction = CAMediaTimingFunction(name: .easeOut)
                content.layer?.add(drop, forKey: "discussion-open")
                let fade = CABasicAnimation(keyPath: "opacity")
                fade.fromValue = 0
                fade.toValue = 1
                fade.duration = 0.10
                content.layer?.add(fade, forKey: "discussion-appear")
            }
        }
        content.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
        content.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.7).cgColor
        content.layer?.shadowColor = NSColor.black.cgColor
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsLayout = true
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        // Wheel routing must not ask SwiftUI to hit-test every message in the hosted card.
        if !isHidden, let event = NSApp.currentEvent, event.type == .scrollWheel,
           abs(event.scrollingDeltaY) >= abs(event.scrollingDeltaX) {
            if let target = skillCompletionView?.scrollTarget(at: event.locationInWindow, from: nil) {
                return target
            }
            if let target = transcriptScrollTarget(at: event.locationInWindow, from: nil) {
                return target
            }
        }
        let target = super.hitTest(point)
        return target === self ? nil : target
    }

    /// Claims a vertical wheel inside the transcript unless the floating skill picker covers it.
    func transcriptScrollTarget(at point: NSPoint, from coordinateSpace: NSView?) -> ConversationTranscriptScrollView? {
        guard skillCompletionView?.scrollTarget(at: point, from: coordinateSpace) == nil else { return nil }
        guard let transcriptScrollView, !transcriptScrollView.isHiddenOrHasHiddenAncestor else { return nil }
        let location = transcriptScrollView.convert(point, from: coordinateSpace)
        return transcriptScrollView.bounds.contains(location) ? transcriptScrollView : nil
    }

    // Scrolling the card's chrome must not leak through to the document underneath it.
    override func scrollWheel(with event: NSEvent) {}
}

/// Native right-edge grip that resizes the discussion without moving its source anchor.
@MainActor
private final class DiscussionResizeHandle: NSView {
    var resize: (@MainActor (CGFloat) -> Void)?
    private var previousDragX: CGFloat?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setAccessibilityElement(true)
        setAccessibilityRole(.splitter)
        setAccessibilityLabel("Discussion width")
        setAccessibilityHelp("Drag left or right to resize the discussion. Use the arrow keys to adjust its width.")
    }

    required init?(coder: NSCoder) { nil }

    override var acceptsFirstResponder: Bool { true }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .resizeLeftRight)
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.separatorColor.setStroke()
        let grip = NSBezierPath()
        grip.lineWidth = 2
        grip.lineCapStyle = .round
        grip.move(to: NSPoint(x: bounds.midX - 2, y: bounds.midY - 10))
        grip.line(to: NSPoint(x: bounds.midX - 2, y: bounds.midY + 10))
        grip.stroke()
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        previousDragX = event.locationInWindow.x
    }

    override func mouseDragged(with event: NSEvent) {
        guard let previousDragX else { return }
        let currentX = event.locationInWindow.x
        resize?(currentX - previousDragX)
        self.previousDragX = currentX
    }

    override func mouseUp(with event: NSEvent) {
        previousDragX = nil
    }

    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 123: resize?(-20)
        case 124: resize?(20)
        default: super.keyDown(with: event)
        }
    }

    override func accessibilityPerformIncrement() -> Bool {
        resize?(20)
        return true
    }

    override func accessibilityPerformDecrement() -> Bool {
        resize?(-20)
        return true
    }
}
