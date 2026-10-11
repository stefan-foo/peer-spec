import Foundation

/// Runs one asynchronous re-read at a time on the main actor. A request made while the re-read runs does not
/// start a second one; it makes the running one repeat once after it finishes, so the last request is always
/// read after it was made and re-reads never complete out of order.
///
/// Change notices drive it: any number of notices arriving during one re-read cost one further re-read.
@MainActor
final class CoalescedRefresh {
    private let operation: @MainActor () async -> Void
    private var task: Task<Void, Never>?
    private var isRequested = false

    init(_ operation: @escaping @MainActor () async -> Void) {
        self.operation = operation
    }

    func request() {
        isRequested = true
        guard task == nil else { return }
        task = Task { [weak self] in
            while let current = self, current.isRequested {
                current.isRequested = false
                await current.operation()
            }
            self?.task = nil
        }
    }

    /// Requests a re-read and waits until it and any requests coalesced with it have finished.
    /// Mutation callers use this before presenting state that depends on the committed change.
    func refresh() async {
        request()
        await task?.value
    }

    /// Drops a pending repeat and lets the running re-read finish.
    func cancel() {
        isRequested = false
        task?.cancel()
    }
}
