import AppKit
import SwiftUI

/// Main-actor discussion card anchored below its source block, above the following document content.
/// Renderer measurements are its only position authority; wheel events never predict movement.
@MainActor
final class ReaderDiscussionOverlay: NSView {
    private var content: NSHostingView<AnyView>?
    private var discussionID: String?
    private var generation: UInt64?
    private var placement: RenderedDiscussionPlacement?
    private var preferredHeight: CGFloat = 150

    override var isFlipped: Bool { true }

    func update(
        session: ConversationSession?, placement: RenderedDiscussionPlacement?, generation: UInt64,
        dismiss: @escaping @MainActor () -> Void,
        detach: @escaping @MainActor (ConversationSession) -> Void,
        revealAnchor: (@MainActor (DiscussionAnchor) -> Void)?,
        requestReattachment: (@MainActor (ConversationSession) -> Void)?
    ) {
        if discussionID != session?.id || self.generation != generation {
            content?.removeFromSuperview()
            content = nil
            self.placement = nil
            discussionID = session?.id
            self.generation = generation
        }
        guard let session else { return }
        if self.placement != placement {
            self.placement = placement
        }
        guard placement != nil else { content?.isHidden = true; return }
        let editor = InlineDiscussionPopover(
            session: session, dismiss: dismiss, detach: { detach(session) },
            revealAnchor: revealAnchor, requestReattachment: requestReattachment
        )
        let measuredEditor = AnyView(editor
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { [weak self] height in
                guard let self, height.isFinite, height > 0, abs(self.preferredHeight - height) > 0.5 else { return }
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
            addSubview(card)
        }
        needsLayout = true
    }

    override func layout() {
        super.layout()
        guard let content, let placement,
              let source = placement.rect(in: bounds),
              bounds.width > 0, bounds.height > 0 else { return }
        let cardWidth = min(source.width, max(420, source.width * 2 / 3))
        content.frame = NSRect(x: source.minX, y: source.maxY + 8,
                               width: cardWidth,
                               height: preferredHeight)
        // Clipping, rather than viewport clamping, keeps the card attached to the commented passage.
        content.isHidden = !content.frame.intersects(bounds)
        content.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
        content.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.7).cgColor
        content.layer?.shadowColor = NSColor.black.cgColor
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsLayout = true
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let target = super.hitTest(point)
        return target === self ? nil : target
    }

    // Scrolling the card's chrome must not leak through to the document underneath it.
    override func scrollWheel(with event: NSEvent) {}
}
