import Foundation

/// Native side of the core's operation identifiers: every long request is registered under an identifier
/// the interface chooses, and `cancel_operation` cancels it by that identifier. Rust owns the cancellation
/// state; these helpers only name requests and deliver cancellation.
extension Workbench {
    /// Sends one long request under a fresh operation identifier, or under `operationID` when the caller keeps
    /// it so a Cancel control can reach the request. Cancelling the calling task, for example a superseded
    /// document load or a closing view, cancels the operation in the core. The request then settles with the
    /// core's `cancelled` result; a cancel that finds the operation already settled has no effect.
    @MainActor
    func perform<Value>(
        operationID: String = UUID().uuidString,
        _ request: @MainActor (String) async throws -> Value
    ) async throws -> Value {
        try await withTaskCancellationHandler {
            try await request(operationID)
        } onCancel: {
            // The identifier is a UUID the core cannot reject, and an undelivered cancel only lets the
            // request finish normally, so this path has no user-facing report.
            self.requestCancellation(of: operationID) { error in
                assertionFailure("Cancelling operation \(operationID) was not delivered: \(error)")
            }
        }
    }

    /// Asks the core to cancel `operationID` without waiting for it. The core always admits the request,
    /// ignores an operation that already settled, and stops one that has not started as soon as it starts.
    /// A failure to deliver the request is reported through `onFailure`.
    nonisolated func requestCancellation(
        of operationID: String,
        onFailure: @escaping @MainActor @Sendable (Error) -> Void
    ) {
        Task {
            do {
                try await self.cancelOperation(operationId: operationID)
            } catch {
                await onFailure(error)
            }
        }
    }
}
