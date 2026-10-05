import Foundation

/// Native wording for the core's typed proposal presentation (`proposalPresentation`).
///
/// The core decides which decisions the displayed evidence permits and whether a changed passage can be placed
/// in the open document; this file only turns those typed answers into controls' state and sentence-case text.
extension DecisionAvailability {
    var isAvailable: Bool {
        switch self {
        case .available: true
        case .blocked: false
        }
    }

    /// The reason the core blocked this decision; nil while it is available.
    var blocker: DecisionBlocker? {
        switch self {
        case .available: nil
        case let .blocked(reason): reason
        }
    }

    /// Tooltip for a control: what it does while available, otherwise why it cannot be used.
    func help(available: String) -> String {
        blocker?.explanation ?? available
    }
}

extension DecisionBlocker {
    var explanation: String {
        switch self {
        case .alreadyDecided: "This suggestion has already been accepted or rejected."
        case .sourceOperationPreparing: "A source change for this suggestion is still being applied."
        case .recoveryRequired: "A source change for this suggestion needs recovery before anything else can be decided."
        case .noCurrentPreview: "No current preview is available. Refresh the suggestion to recalculate it."
        }
    }
}

extension ProposalPresentation {
    /// The core refuses every decision of an accepted or rejected suggestion as already decided.
    var isDecided: Bool {
        if case .alreadyDecided? = decisions.reject.blocker { return true }
        return false
    }
}

extension InlineUnplacedReason {
    /// Why a suggestion cannot be shown inside the open document.
    var explanation: String {
        switch self {
        case .notOutstanding:
            "This suggestion has already been accepted or rejected."
        case let .documentUnavailable(_, message):
            "This suggestion cannot be shown inline because its document is unavailable: \(message)"
        case .wrongDocument:
            "The proposal file does not match the displayed document."
        case .staleRevision:
            "The proposal is based on an older document revision. Refresh the proposal before placing it."
        case .sourceMismatch:
            "The proposal source does not match the displayed document bytes."
        case .noChanges:
            "The proposal has no source changes to place."
        case let .tooManyPassages(_, maximum):
            "The proposal has more than \(maximum) changed passages. Review the complete proposal instead."
        case .noSourceSpans:
            "The document has no source spans for proposal placement."
        case .noAdjacentSpan:
            "A changed proposal passage has no adjacent document span."
        case .markupTooLarge:
            "This suggestion exceeds the inline content limit. Review its exact source in full review."
        }
    }
}
