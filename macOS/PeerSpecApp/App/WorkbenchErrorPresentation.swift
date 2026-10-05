import Foundation

/// The one place that turns a core failure into native wording and severity.
///
/// Every `WorkbenchError` carries a stable `code` beside its message. Presentation is selected by that code
/// only; the message is never parsed and is kept as the detail the person can read. A code this build does
/// not know shows the core's message as an error, so a newer core is never hidden behind a default.
/// The type depends only on Foundation and the generated FFI so native drivers can compile it alone.
struct WorkbenchErrorPresentation: Equatable {
    /// How prominently a failure is shown. Views map it to their own styling.
    enum Severity: Equatable {
        case error, warning, information
    }

    /// The stable codes the core defines for `WorkbenchError`, one per variant (Git failures per kind).
    enum Code: String {
        case invalidInput = "invalid_input"
        case unavailable
        case conflict
        case limit
        case storage
        case io
        case invalidEncoding = "invalid_encoding"
        case recoveryRequired = "recovery_required"
        case notFound = "not_found"
        case storeRefused = "store_refused"
        case notAdmitted = "not_admitted"
        case cancelled
        case outcomeUnknown = "outcome_unknown"
        case gitNetwork = "git_network"
        case gitAuthentication = "git_authentication"
        case gitConflict = "git_conflict"
        case gitInterrupted = "git_interrupted"
        case gitFailed = "git_failed"
        case modeChangePending = "mode_change_pending"
        case agentCapacity = "agent_capacity"
        case steeringTargetEnded = "steering_target_ended"
        case closed
        case projectNotTrusted = "project_not_trusted"
        case providerSetupRequired = "provider_setup_required"
    }

    /// The core's code, or `native` for a failure that did not come from the core.
    let code: String
    let severity: Severity
    /// What happened and, where the code has a standard remedy, what to do next.
    let summary: String
    /// The core's own message when `summary` replaces it with guidance; nil when `summary` is the message.
    let detail: String?
    /// True for a cancelled operation, which callers that started the cancel do not show as a failure.
    let isCancellation: Bool

    /// Summary and detail on separate lines, for callers that show one string.
    var text: String { detail.map { "\(summary)\n\($0)" } ?? summary }

    static func present(_ error: Error) -> WorkbenchErrorPresentation {
        if let workbenchError = error as? WorkbenchError {
            let fields = Self.fields(of: workbenchError)
            return present(code: fields.code, message: fields.message)
        }
        if error is CancellationError {
            return present(code: Code.cancelled.rawValue, message: "The operation was cancelled.")
        }
        let message = (error as? LocalizedError)?.errorDescription ?? String(describing: error)
        return WorkbenchErrorPresentation(code: "native", severity: .error, summary: message, detail: nil, isCancellation: false)
    }

    static func describe(_ error: Error) -> String {
        present(error).text
    }

    /// True when the operation stopped at a cancellation checkpoint, from the core or from Swift task cancellation.
    static func isCancellation(_ error: Error) -> Bool {
        present(error).isCancellation
    }

    /// Selects severity and wording by `code`.
    static func present(code: String, message: String) -> WorkbenchErrorPresentation {
        func make(_ severity: Severity, summary: String, detail: String? = nil, cancelled: Bool = false) -> WorkbenchErrorPresentation {
            WorkbenchErrorPresentation(code: code, severity: severity, summary: summary, detail: detail, isCancellation: cancelled)
        }
        guard let known = Code(rawValue: code) else { return make(.error, summary: message) }
        switch known {
        case .invalidInput, .unavailable, .storage, .io, .invalidEncoding, .recoveryRequired,
             .notFound, .storeRefused, .gitFailed:
            return make(.error, summary: message)
        case .conflict, .limit:
            return make(.warning, summary: message)
        case .notAdmitted:
            return make(.information, summary: "Peer Spec is busy right now. Try again in a moment.", detail: message)
        case .cancelled:
            return make(.information, summary: "The operation was cancelled.", cancelled: true)
        case .outcomeUnknown:
            return make(.warning,
                        summary: "It is not known whether this finished. Check the current state before trying again.",
                        detail: message)
        case .gitNetwork:
            return make(.error, summary: "Git could not reach the remote. Check your network connection and try again.",
                        detail: message)
        case .gitAuthentication:
            return make(.error, summary: "Git could not sign in to the remote. Check your credentials and try again.",
                        detail: message)
        case .gitConflict:
            return make(.warning, summary: "Git stopped because of a conflict. Resolve it in the repository, then try again.",
                        detail: message)
        case .gitInterrupted:
            return make(.warning, summary: "Git was interrupted before it finished. Try again.", detail: message)
        case .modeChangePending:
            return make(.information,
                        summary: "Editing input waits for the selected mode to take effect. Try again in a moment.",
                        detail: message)
        case .agentCapacity:
            return make(.information, summary: "Every Codex session is in use. Try again when one finishes.", detail: message)
        case .steeringTargetEnded:
            return make(.warning,
                        summary: "The Codex turn ended before this message could steer it. Nothing was sent and your draft is kept.",
                        detail: message)
        case .closed:
            return make(.error,
                        summary: "Peer Spec has closed its data folder. Restart Peer Spec to continue.",
                        detail: message)
        case .projectNotTrusted:
            return make(.warning, summary: message)
        case .providerSetupRequired:
            return make(.warning, summary: message)
        }
    }

    /// True when the failed call may still have taken effect, so the caller must ask the core what happened
    /// before it sends the same command again. Typed refusals (invalid input, conflict, limit, busy, pending
    /// mode, ended steering target, closed, a cancellation checkpoint) are rolled back by the core and are not
    /// uncertain. A storage or I/O failure, an uncertain outcome, an unknown code and any failure that did not
    /// come from the core are uncertain.
    static func mayHaveTakenEffect(_ error: Error) -> Bool {
        guard error is WorkbenchError, let known = Code(rawValue: present(error).code) else { return true }
        switch known {
        case .outcomeUnknown, .storage, .io, .invalidEncoding, .recoveryRequired:
            return true
        case .invalidInput, .unavailable, .conflict, .limit, .notFound, .storeRefused, .notAdmitted,
             .gitNetwork, .gitAuthentication, .gitConflict, .gitInterrupted, .gitFailed,
             .modeChangePending, .agentCapacity, .steeringTargetEnded, .closed, .cancelled, .projectNotTrusted,
             .providerSetupRequired:
            return false
        }
    }

    /// Reads the code and message every variant carries; the exhaustive switch keeps new variants from being missed.
    private static func fields(of error: WorkbenchError) -> (code: String, message: String) {
        switch error {
        case let .InvalidInput(code, message), let .Unavailable(code, message), let .Conflict(code, message),
             let .Limit(code, message), let .Storage(code, message), let .Io(code, message),
             let .InvalidEncoding(code, message), let .RecoveryRequired(code, message), let .NotFound(code, message),
             let .NotAdmitted(code, message), let .Cancelled(code, message), let .OutcomeUnknown(code, message),
             let .ModeChangePending(code, message), let .AgentCapacity(code, message),
             let .SteeringTargetEnded(code, message), let .Closed(code, message),
             let .ProjectNotTrusted(code, message), let .ProviderSetupRequired(code, message):
            return (code, message)
        case let .StoreRefused(_, code, message), let .GitFailed(_, code, message):
            return (code, message)
        }
    }
}

/// Failures the native layer detects itself use the codes the core assigns to the same kinds, so one
/// presenter handles both.
extension WorkbenchError {
    static func invalidInput(_ message: String) -> WorkbenchError {
        .InvalidInput(code: WorkbenchErrorPresentation.Code.invalidInput.rawValue, message: message)
    }

    static func unavailable(_ message: String) -> WorkbenchError {
        .Unavailable(code: WorkbenchErrorPresentation.Code.unavailable.rawValue, message: message)
    }

    static func conflict(_ message: String) -> WorkbenchError {
        .Conflict(code: WorkbenchErrorPresentation.Code.conflict.rawValue, message: message)
    }

    static func recoveryRequired(_ message: String) -> WorkbenchError {
        .RecoveryRequired(code: WorkbenchErrorPresentation.Code.recoveryRequired.rawValue, message: message)
    }
}
