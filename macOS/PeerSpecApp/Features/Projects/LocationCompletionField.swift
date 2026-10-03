import AppKit
import SwiftUI

/// Native location input; Tab requests bounded core completion and preserves the active editor.
/// AppKit owns ambiguous choices, keyboard navigation, selection, copying and undo on the main actor.
struct LocationCompletionField: NSViewRepresentable {
    @Binding var text: String
    let identifier: String
    let complete: @MainActor (String) async throws -> [String]
    let onFailure: @MainActor (Error?) -> Void
    @Environment(\.isEnabled) private var isEnabled

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSTextField {
        let field = LocationTextField(string: text)
        field.placeholderString = "Relative location"
        field.font = .systemFont(ofSize: NSFont.systemFontSize)
        field.delegate = context.coordinator
        field.setAccessibilityIdentifier(identifier)
        field.setAccessibilityLabel("Relative location")
        field.setAccessibilityHelp("Press Tab to complete a folder inside this project. Use Shift-Tab to move to the previous control.")
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return field
    }

    func updateNSView(_ field: NSTextField, context: Context) {
        context.coordinator.parent = self
        field.isEnabled = isEnabled
        if field.stringValue != text {
            context.coordinator.cancel()
            field.stringValue = text
        }
        if !isEnabled { context.coordinator.cancel() }
    }

    static func dismantleNSView(_ field: NSTextField, coordinator: Coordinator) {
        coordinator.cancel()
        field.delegate = nil
    }

    /// Owns one cancellable request per field; edits, focus loss and removal reject late results.
    @MainActor final class Coordinator: NSObject, NSTextFieldDelegate {
        var parent: LocationCompletionField
        private var request: Task<Void, Never>?
        private var matches: [String] = []

        init(_ parent: LocationCompletionField) { self.parent = parent }

        func cancel() {
            request?.cancel()
            request = nil
        }

        func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? NSTextField else { return }
            cancel()
            parent.text = field.stringValue
        }

        func controlTextDidEndEditing(_ notification: Notification) { cancel() }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            if selector == #selector(NSResponder.insertBacktab(_:)), let field = control as? LocationTextField {
                cancel()
                field.selectPreviousLocation()
                return true
            }
            guard selector == #selector(NSResponder.insertTab(_:)),
                  let field = control as? NSTextField,
                  !textView.hasMarkedText(),
                  textView.selectedRange().upperBound == (textView.string as NSString).length else { return false }
            cancel()
            let prefix = textView.string
            let selection = textView.selectedRange()
            parent.onFailure(nil)
            request = Task { [weak self, weak field, weak textView] in
                guard let self else { return }
                do {
                    let values = try await parent.complete(prefix)
                    guard !Task.isCancelled, let field, let textView,
                          field.isEnabled, field.currentEditor() === textView,
                          field.window?.firstResponder === textView,
                          textView.string == prefix, textView.selectedRange() == selection else { return }
                    matches = values
                    guard let first = values.first else { NSSound.beep(); return }
                    var common = first
                    for value in values.dropFirst() {
                        while !value.hasPrefix(common) { common.removeLast() }
                    }
                    if values.count == 1 || common.count > prefix.count {
                        textView.breakUndoCoalescing()
                        textView.insertText(common, replacementRange: NSRange(location: 0, length: (prefix as NSString).length))
                        textView.breakUndoCoalescing()
                    } else {
                        textView.complete(nil)
                    }
                } catch {
                    guard !Task.isCancelled, let field, let textView,
                          field.currentEditor() === textView, textView.string == prefix else { return }
                    parent.onFailure(error)
                }
            }
            return true
        }

        func control(_ control: NSControl, textView: NSTextView, completions words: [String],
                     forPartialWordRange range: NSRange, indexOfSelectedItem index: UnsafeMutablePointer<Int>) -> [String] {
            index.pointee = -1
            // AppKit completes the final word; retain preceding slashes, spaces and punctuation.
            let leading = (textView.string as NSString).substring(to: range.location)
            return matches.filter { $0.hasPrefix(leading) }.map {
                ($0 as NSString).substring(from: range.location)
            }
        }
    }
}

/// Routes backward focus among editable location rows; SwiftUI List does not link its embedded
/// AppKit controls into the window's key-view loop. Other sheet actions retain native shortcuts.
@MainActor private final class LocationTextField: NSTextField {
    func selectPreviousLocation() {
        guard let window, let content = window.contentView else { return }
        var fields: [LocationTextField] = []
        func collect(_ view: NSView) {
            if let field = view as? LocationTextField, field.isEnabled, !field.isHiddenOrHasHiddenAncestor {
                fields.append(field)
            }
            for child in view.subviews { collect(child) }
        }
        collect(content)
        fields.sort { $0.convert($0.bounds, to: nil).midY > $1.convert($1.bounds, to: nil).midY }
        guard let index = fields.firstIndex(where: { $0 === self }), fields.count > 1 else {
            window.selectPreviousKeyView(self)
            return
        }
        window.makeFirstResponder(fields[(index + fields.count - 1) % fields.count])
    }
}
