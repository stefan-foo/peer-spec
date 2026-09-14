import AppKit
import SwiftUI

/// Embeds AppKit's window close control at its original dimensions in custom panel headers.
/// Dismissal belongs to the presentation, not the containing application window.
struct NativeCloseButton: NSViewRepresentable {
    let label: String
    let action: @MainActor () -> Void

    func makeNSView(context: Context) -> CloseControl { CloseControl() }

    func updateNSView(_ view: CloseControl, context: Context) {
        view.action = action
        view.button.setAccessibilityLabel(label)
        view.button.toolTip = label
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: CloseControl, context: Context) -> CGSize? {
        nsView.intrinsicContentSize
    }

    /// The wrapper absorbs SwiftUI layout proposals so AppKit's button is never stretched.
    @MainActor
    final class CloseControl: NSView {
        let button: NSButton
        private let nativeSize: NSSize
        var action: @MainActor () -> Void = {}

        init() {
            guard let button = NSWindow.standardWindowButton(.closeButton, for: [.titled, .closable]) else {
                preconditionFailure("AppKit must provide a close button for a closable titled window")
            }
            self.button = button
            nativeSize = button.frame.size
            super.init(frame: NSRect(origin: .zero, size: nativeSize))
            addSubview(button)
            button.target = self
            button.action = #selector(close)
        }

        required init?(coder: NSCoder) { nil }
        override var intrinsicContentSize: NSSize { nativeSize }

        override func layout() {
            super.layout()
            button.frame = NSRect(
                x: (bounds.width - nativeSize.width) / 2,
                y: (bounds.height - nativeSize.height) / 2,
                width: nativeSize.width, height: nativeSize.height
            )
        }

        @objc private func close() { action() }
    }
}
