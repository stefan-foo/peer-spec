import AppKit
import SwiftUI

/// Native grips resize the right-anchored rail card without taking space from its reader or composer.
struct ReaderRailResizeGrip: NSViewRepresentable {
    /// Left, bottom and corner grips constrain mouse movement to their relevant dimensions.
    enum Axis { case width, height, both }
    let axis: Axis
    let resize: @MainActor (CGSize) -> Void

    func makeNSView(context: Context) -> Grip { Grip(axis: axis, resize: resize) }
    func updateNSView(_ view: Grip, context: Context) { view.resize = resize }

    /// Main-actor mouse and keyboard target; deltas use window coordinates so moving edges track smoothly.
    @MainActor
    final class Grip: NSView {
        let axis: Axis
        var resize: @MainActor (CGSize) -> Void
        private var previousPoint: NSPoint?

        init(axis: Axis, resize: @escaping @MainActor (CGSize) -> Void) {
            self.axis = axis
            self.resize = resize
            super.init(frame: .zero)
            setAccessibilityElement(true)
            setAccessibilityRole(.splitter)
            let dimension = axis == .width ? "width" : axis == .height ? "height" : "size"
            setAccessibilityLabel("Discussion \(dimension)")
            setAccessibilityIdentifier("rail-discussion-resize-\(dimension)")
            setAccessibilityHelp("Drag to resize the discussion. Arrow keys adjust its size.")
            toolTip = "Drag to resize discussion"
        }

        required init?(coder: NSCoder) { nil }
        override var acceptsFirstResponder: Bool { true }

        override func resetCursorRects() {
            addCursorRect(bounds, cursor: axis == .height ? .resizeUpDown : axis == .width ? .resizeLeftRight : .arrow)
        }

        override func draw(_ dirtyRect: NSRect) {
            NSColor.separatorColor.setStroke()
            let grip = NSBezierPath()
            grip.lineWidth = 1.5
            grip.lineCapStyle = .round
            if axis == .both {
                for offset in [CGFloat(4), 8] {
                    grip.move(to: NSPoint(x: 4, y: offset))
                    grip.line(to: NSPoint(x: offset, y: 4))
                }
            } else if axis == .width {
                grip.move(to: NSPoint(x: bounds.midX, y: bounds.midY - 10))
                grip.line(to: NSPoint(x: bounds.midX, y: bounds.midY + 10))
            } else {
                grip.move(to: NSPoint(x: bounds.midX - 10, y: bounds.midY))
                grip.line(to: NSPoint(x: bounds.midX + 10, y: bounds.midY))
            }
            grip.stroke()
        }

        override func mouseDown(with event: NSEvent) {
            window?.makeFirstResponder(self)
            previousPoint = event.locationInWindow
        }

        override func mouseDragged(with event: NSEvent) {
            guard let previousPoint else { return }
            let point = event.locationInWindow
            resize(CGSize(width: axis == .height ? 0 : previousPoint.x - point.x,
                          height: axis == .width ? 0 : previousPoint.y - point.y))
            self.previousPoint = point
        }

        override func mouseUp(with event: NSEvent) { previousPoint = nil }

        override func keyDown(with event: NSEvent) {
            switch event.keyCode {
            case 123 where axis != .height: resize(CGSize(width: 20, height: 0))
            case 124 where axis != .height: resize(CGSize(width: -20, height: 0))
            case 125 where axis != .width: resize(CGSize(width: 0, height: 20))
            case 126 where axis != .width: resize(CGSize(width: 0, height: -20))
            default: super.keyDown(with: event)
            }
        }

        override func accessibilityPerformIncrement() -> Bool {
            resize(CGSize(width: axis == .height ? 0 : 20, height: axis == .width ? 0 : 20))
            return true
        }

        override func accessibilityPerformDecrement() -> Bool {
            resize(CGSize(width: axis == .height ? 0 : -20, height: axis == .width ? 0 : -20))
            return true
        }
    }
}
