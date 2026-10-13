import Foundation

extension MessagePerson {
    /// Uses the core's explicit self identity; remote human messages also use the human actor kind.
    var displayName: String { isSelf ? "You" : label }
}

extension MessageActor {
    /// Keeps a remote person's agent distinguishable from the agent used on this device.
    @MainActor
    func attributionLabel(person: MessagePerson) -> String {
        switch self {
        case .localHuman:
            person.displayName
        case .provider:
            person.isSelf ? ConversationSession.actorLabel(self)
                : "\(ConversationSession.actorLabel(self)) · \(person.displayName)"
        }
    }
}

extension Message {
    @MainActor
    var attributionLabel: String { author.attributionLabel(person: person) }

    /// A missing status means committed. Pending and rejected remain visible until the core changes them.
    var deliveryStatus: (label: String, symbol: String, help: String)? {
        switch sync {
        case .committed:
            nil
        case .pending:
            ("Sending…", "clock", "Waiting for the shared specification's host to confirm this message.")
        case .rejected:
            ("Not sent", "exclamationmark.circle", "The shared specification's host did not accept this message.")
        }
    }
}
