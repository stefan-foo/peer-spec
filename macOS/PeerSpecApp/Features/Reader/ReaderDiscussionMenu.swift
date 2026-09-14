import AppKit

/// Main-actor chooser for threads sharing a rendered passage. Selection never creates a session.
/// The caller must recheck the reader generation and attachment after menu tracking returns.
@MainActor
final class ReaderDiscussionMenu: NSObject {
    private var selectedID: String?

    func choose(sessions: [ConversationSession], focusedID: String?, at point: NSPoint, in view: NSView) -> String? {
        selectedID = nil
        let menu = NSMenu(title: "Discussions on this passage")
        menu.autoenablesItems = false
        let heading = NSMenuItem(title: "\(sessions.count) discussions on this passage", action: nil, keyEquivalent: "")
        heading.isEnabled = false
        menu.addItem(heading)
        menu.addItem(.separator())
        for (index, session) in sessions.enumerated() {
            let title = session.title.isEmpty ? "Untitled discussion" : session.title
            let status = session.saved.conversationId == nil ? "Draft"
                : session.conversation.map { $0.resolved ? "Resolved" : "Open" } ?? "Discussion"
            let displayTitle = title.count > 90 ? String(title.prefix(90)) + "…" : title
            let item = NSMenuItem(title: "\(index + 1). \(displayTitle) — \(status)",
                                  action: #selector(selectDiscussion(_:)), keyEquivalent: "")
            item.toolTip = title
            item.target = self
            item.representedObject = session.id
            item.state = session.id == focusedID ? .on : .off
            menu.addItem(item)
        }
        menu.popUp(positioning: nil, at: point, in: view)
        return selectedID
    }

    @objc private func selectDiscussion(_ item: NSMenuItem) {
        selectedID = item.representedObject as? String
    }
}
