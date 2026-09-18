import AppKit

/// Projects exact pinned Markdown references into compact editable names. Only intact attributed
/// names serialize back to their captured identity; changing a name makes it ordinary text.
@MainActor
enum SkillMentionProjection {
    static let identityAttribute = NSAttributedString.Key("PeerSpecSkillMention")

    static func display(_ source: String, font: NSFont) -> NSAttributedString {
        let output = NSMutableAttributedString(string: source, attributes: [.font: font, .foregroundColor: NSColor.textColor])
        guard let pattern = try? NSRegularExpression(pattern: #"\[\$([^\]\r\n]+)\]\(<([^>\r\n]+#peer-skill=[0-9a-f]+)>\)"#) else { return output }
        let input = source as NSString
        for match in pattern.matches(in: source, range: NSRange(location: 0, length: input.length)).reversed() {
            let name = "$" + input.substring(with: match.range(at: 1))
            let mention = input.substring(with: match.range)
            let attributes: [NSAttributedString.Key: Any] = [
                .font: font,
                .foregroundColor: NSColor.controlAccentColor,
                .backgroundColor: NSColor.controlAccentColor.withAlphaComponent(0.10),
                identityAttribute: mention,
                .toolTip: input.substring(with: match.range(at: 2)).components(separatedBy: "#peer-skill=")[0]
            ]
            output.replaceCharacters(in: match.range, with: NSAttributedString(string: name, attributes: attributes))
        }
        return output
    }

    static func source(_ display: NSAttributedString) -> String {
        var output = ""
        let input = display.string as NSString
        display.enumerateAttribute(identityAttribute, in: NSRange(location: 0, length: display.length)) { value, range, _ in
            let text = input.substring(with: range)
            if let mention = value as? String, let end = mention.range(of: "](<"),
               String(mention[mention.index(after: mention.startIndex)..<end.lowerBound]) == text {
                output += mention
            } else {
                output += text
            }
        }
        return output
    }

    /// Invalidated names remain ordinary text for submission and completion, even while TextKit
    /// retains their original attributes in its undo history.
    static func isIntactMention(at offset: Int, in display: NSAttributedString) -> Bool {
        guard offset < display.length else { return false }
        var range = NSRange()
        guard let mention = display.attribute(identityAttribute, at: offset, effectiveRange: &range) as? String else { return false }
        return source(display.attributedSubstring(from: range)) == mention
    }

    static func replace(_ range: NSRange, in editor: NSTextView, with source: String) {
        let replacement = display(source, font: editor.font ?? .preferredFont(forTextStyle: .body))
        editor.breakUndoCoalescing()
        guard editor.shouldChangeText(in: range, replacementString: replacement.string) else { return }
        editor.textStorage?.replaceCharacters(in: range, with: replacement)
        editor.setSelectedRange(NSRange(location: range.location + replacement.length, length: 0))
        editor.typingAttributes = [.font: editor.font ?? NSFont.preferredFont(forTextStyle: .body), .foregroundColor: NSColor.textColor]
        editor.didChangeText()
        editor.breakUndoCoalescing()
    }
}

/// The plain-text native editor copies canonical Markdown identities and projects them on paste.
/// It never accepts external rich-text styling or executes a pasted mention.
@MainActor
final class SkillComposerTextView: NSTextView {
    override func copy(_ sender: Any?) {
        let range = selectedRange()
        guard range.length > 0 else { return }
        let source = SkillMentionProjection.source(attributedString().attributedSubstring(from: range))
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(source, forType: .string)
    }

    override func cut(_ sender: Any?) {
        guard isEditable, selectedRange().length > 0 else { return }
        copy(sender)
        SkillMentionProjection.replace(selectedRange(), in: self, with: "")
    }

    override func paste(_ sender: Any?) {
        guard isEditable, let source = NSPasteboard.general.string(forType: .string) else { return }
        SkillMentionProjection.replace(selectedRange(), in: self, with: source)
    }
}
