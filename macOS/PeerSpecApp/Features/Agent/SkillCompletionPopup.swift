import AppKit
import SwiftUI

/// Anchors a native completion list in the same window, outside clipped conversation cards.
struct SkillCompletionPopup: NSViewRepresentable {
    @ObservedObject var controller: SkillCompletionController

    func makeNSView(context: Context) -> SkillCompletionAnchorView { SkillCompletionAnchorView() }

    func updateNSView(_ view: SkillCompletionAnchorView, context: Context) {
        view.update(controller: controller)
    }

    static func dismantleNSView(_ view: SkillCompletionAnchorView, coordinator: ()) {
        view.removePopup()
    }
}

/// Owns the window-level list without taking focus or contributing to composer layout. Window
/// updates follow ancestor movement, clipping and resizing without polling or publishing editor state.
@MainActor
final class SkillCompletionAnchorView: NSView {
    private let options = SkillCompletionListView()
    private weak var controller: SkillCompletionController?
    private var windowObserver: NSObjectProtocol?

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func update(controller: SkillCompletionController) {
        self.controller = controller
        options.update(controller: controller)
        updatePlacement()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        removePopup()
        if let window {
            windowObserver = NotificationCenter.default.addObserver(
                forName: NSWindow.didUpdateNotification, object: window, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.updatePlacement() }
            }
        }
        updatePlacement()
    }

    override func layout() {
        super.layout()
        updatePlacement()
    }

    /// Dismantling removes both the sibling view and its window observation synchronously.
    func removePopup() {
        options.removeFromSuperview()
        if let windowObserver { NotificationCenter.default.removeObserver(windowObserver) }
        windowObserver = nil
    }

    private func updatePlacement() {
        guard let controller, controller.isVisible, let root = window?.contentView,
              !isHiddenOrHasHiddenAncestor, !visibleRect.isEmpty else {
            options.removeFromSuperview()
            return
        }
        // Window coordinates are unflipped, regardless of the reader or hosting view's orientation.
        let field = convert(bounds, to: nil)
        let available = root.convert(root.bounds, to: nil).insetBy(dx: 8, dy: 8)
        let above = max(0, available.maxY - field.maxY - 6)
        let below = max(0, field.minY - available.minY - 6)
        let useAbove = above >= controller.listHeight || above >= below
        let height = min(controller.listHeight, useAbove ? above : below)
        let width = min(max(0, bounds.width - controller.leadingInset - 4), available.width)
        guard height >= 24, width > 0 else {
            options.removeFromSuperview()
            return
        }
        let x = min(max(field.minX + controller.leadingInset, available.minX), available.maxX - width)
        let y = useAbove ? field.maxY + 6 : field.minY - 6 - height
        let frame = root.convert(NSRect(x: x, y: y, width: width, height: height), from: nil)
        if options.superview !== root {
            options.removeFromSuperview()
            root.addSubview(options, positioned: .above, relativeTo: nil)
            var ancestor = superview
            while let view = ancestor {
                if let overlay = view as? ReaderDiscussionOverlay {
                    overlay.skillCompletionView = options
                    break
                }
                ancestor = view.superview
            }
        }
        if options.frame != frame { options.frame = frame }
    }
}
