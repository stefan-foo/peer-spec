import Foundation

/// The typed reactions one interested object has to the core's change notices. Each handler receives only the
/// identifiers of the kind it names and re-reads the state it shows; a notice carries no payload to apply.
/// Handlers run on the main actor, in notice order, and must not suspend the observer: start a task for
/// asynchronous work.
struct ChangeHandlers {
    var catalog: (@MainActor () -> Void)?
    var document: (@MainActor (_ specificationID: String, _ relativePath: String, _ revision: String) -> Void)?
    var conversation: (@MainActor (_ conversationID: String) -> Void)?
    var run: (@MainActor (_ runID: String) -> Void)?
    var steering: (@MainActor (_ runID: String) -> Void)?
    var editing: (@MainActor (_ specificationID: String) -> Void)?
    var recovery: (@MainActor (_ specificationID: String) -> Void)?
    var progress: (@MainActor (_ operationID: String, _ progress: OperationProgress) -> Void)?
    var followUps: (@MainActor (_ conversationID: String) -> Void)?
    var discussionGroup: (@MainActor (_ projectID: String?, _ specificationID: String?) -> Void)?
    var settings: (@MainActor (_ area: SettingsArea) -> Void)?
    /// Notices were missed: re-read every visible snapshot.
    var resync: (@MainActor () -> Void)?

    @MainActor
    fileprivate func handle(_ kind: ChangeKind) {
        switch kind {
        case .catalogChanged:
            catalog?()
        case let .documentChanged(specificationId, relativePath, revision):
            document?(specificationId, relativePath, revision)
        case let .conversationChanged(conversationId, _):
            conversation?(conversationId)
        case let .runChanged(runId, _):
            run?(runId)
        case let .steeringChanged(runId, _):
            steering?(runId)
        case let .editingChanged(specificationId, _):
            editing?(specificationId)
        case let .recoveryChanged(specificationId):
            recovery?(specificationId)
        case .operationSettled:
            // Long operations are awaited by the call that started them; nothing displays a settled operation.
            break
        case let .operationProgressed(operationId, value):
            progress?(operationId, value)
        case let .followUpsChanged(conversationId, _):
            followUps?(conversationId)
        case let .settingsChanged(area):
            settings?(area)
        case let .discussionGroupChanged(projectId, specificationId):
            discussionGroup?(projectId, specificationId)
        case let .creationProposalChanged(conversationId, _):
            conversation?(conversationId)
        case .presenceChanged:
            // Presence is not presented natively yet (SPEC-018); it never needs a re-read.
            break
        case .resync:
            resync?()
        }
    }
}

/// The application's one observer of the core's change feed: a single long-poll loop on `waitForChanges`
/// that hands each notice, in order, to the objects that registered for it.
///
/// Ownership: the application model creates it when the workbench opens and stops it when the workbench
/// closes. The wait pending in the core at that moment can still hold the workbench, and so the data
/// directory's lock, until it times out. Observers are held weakly by their owner; an owner that goes away
/// stops receiving notices without unregistering. Nothing here retries on behalf of an observer: a failed
/// re-read is the observer's to show, and the next notice drives its next re-read.
@MainActor
final class WorkbenchChanges {
    /// Longest the core holds one wait; an empty answer simply starts the next wait.
    private static let waitTimeoutMilliseconds: UInt64 = 30_000
    /// Pause before the next wait after a failed one, growing by one step per consecutive failure.
    private static let backoffStepSeconds = 1
    private static let backoffCapSeconds = 5

    private struct Observer {
        weak var owner: AnyObject?
        let handlers: ChangeHandlers
    }

    private var observers: [ObjectIdentifier: Observer] = [:]
    private var loop: Task<Void, Never>?
    private var consecutiveFailures = 0
    /// Shows a failure of the feed itself, once per run of consecutive failures. A cancelled wait is silent.
    var failureDidOccur: @MainActor (Error) -> Void = { _ in }

    /// Reads the feed's newest sequence before returning, so every change committed after this call reaches
    /// the observers, then waits for changes until `stop()`.
    ///
    /// A failed wait is shown once and retried after a short pause, because the views must keep receiving
    /// updates. The loop ends when stopped, when this observer is released, or when the workbench is closed,
    /// which no retry can undo. It holds the observer weakly while it waits.
    init(workbench: Workbench) {
        let start = workbench.latestChangeSequence()
        loop = Task { [weak self] in
            var cursor = start
            while !Task.isCancelled {
                do {
                    let notices = try await workbench.waitForChanges(
                        afterSequence: cursor, timeoutMs: WorkbenchChanges.waitTimeoutMilliseconds)
                    guard !Task.isCancelled, let self else { return }
                    consecutiveFailures = 0
                    // A `Resync` carries the newest sequence, so continuing from the last notice is correct for it too.
                    for notice in notices {
                        cursor = notice.sequence
                        deliver(notice.kind)
                    }
                } catch {
                    // A closed workbench never delivers changes again: report it once and stop waiting.
                    if WorkbenchErrorPresentation.present(error).code == WorkbenchErrorPresentation.Code.closed.rawValue {
                        if !Task.isCancelled, let self, consecutiveFailures == 0 { failureDidOccur(error) }
                        return
                    }
                    guard !Task.isCancelled, let pause = self?.pauseAfterFailure(error) else { return }
                    do { try await Task.sleep(for: pause) } catch { return }
                }
            }
        }
    }

    deinit { loop?.cancel() }

    /// Stops observing. Idempotent. A wait already pending in the core ends at its own timeout.
    func stop() {
        loop?.cancel()
        loop = nil
        observers.removeAll()
    }

    /// Registers `handlers` for as long as `owner` lives or until `stopObserving(owner:)`. An owner has one
    /// registration; registering again replaces it.
    func observe(owner: AnyObject, _ handlers: ChangeHandlers) {
        pruneReleasedObservers()
        observers[ObjectIdentifier(owner)] = Observer(owner: owner, handlers: handlers)
    }

    func stopObserving(owner: AnyObject) {
        observers[ObjectIdentifier(owner)] = nil
    }

    private func pruneReleasedObservers() {
        observers = observers.filter { $0.value.owner != nil }
    }

    private func deliver(_ kind: ChangeKind) {
        pruneReleasedObservers()
        for observer in Array(observers.values) { observer.handlers.handle(kind) }
    }

    /// Shows the first failure of a run of failures, except a cancelled wait, which is silent, and returns how
    /// long to pause before the next wait.
    private func pauseAfterFailure(_ error: Error) -> Duration {
        guard !WorkbenchErrorPresentation.isCancellation(error) else { return .milliseconds(200) }
        consecutiveFailures += 1
        if consecutiveFailures == 1 { failureDidOccur(error) }
        return .seconds(min(Self.backoffCapSeconds, consecutiveFailures * Self.backoffStepSeconds))
    }
}
