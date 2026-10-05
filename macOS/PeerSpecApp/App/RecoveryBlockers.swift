import Foundation

/// Where a recovery blocker is shown. It mirrors the core's scopes: a specification (source operations and
/// queue activation), a project (a failed specification creation) or a discussion (an unrecovered agent run).
enum RecoveryBlockerScope: Hashable {
    case specification(String)
    case project(String)
    case discussion(String)
}

/// Main-actor presentation of the core's recovery blockers.
///
/// The core classifies every interrupted operation at startup and after a failed step; this object only reads the
/// resulting blockers and forwards the person's confirmed action. It re-reads all blockers when the core announces
/// `RecoveryChanged` or `CatalogChanged` (and after a resynchronization), so a blocker disappears as soon as the
/// core settles it, whoever caused that. Reading never touches a file, and nothing here starts a provider.
@MainActor
final class RecoveryBlockers: ObservableObject {
    @Published private(set) var blockers: [RecoveryBlocker] = []
    /// Operations with a confirmed action in flight, so one action is admitted at a time per operation.
    @Published private(set) var resolving: Set<String> = []
    /// The core's reason an action was refused or failed, by operation; the blocker stays and offers its actions.
    @Published private(set) var actionFailures: [String: String] = [:]
    /// Shows a failure to read the blockers. A failed read keeps the blockers last read.
    var failureDidOccur: @MainActor (Error) -> Void = { _ in }
    private let workbench: Workbench
    private lazy var refresh = CoalescedRefresh { [weak self] in await self?.reload() }

    init(workbench: Workbench, changes: WorkbenchChanges) {
        self.workbench = workbench
        changes.observe(owner: self, ChangeHandlers(
            catalog: { [weak self] in self?.refresh.request() },
            recovery: { [weak self] _ in self?.refresh.request() },
            resync: { [weak self] in self?.refresh.request() }
        ))
        refresh.request()
    }

    func blockers(in scope: RecoveryBlockerScope) -> [RecoveryBlocker] {
        blockers.filter { $0.placement == scope }
    }

    /// Sends the person's confirmed action to the core and re-reads the blockers. A refusal keeps the blocker and
    /// shows the core's reason beside it.
    func resolve(_ blocker: RecoveryBlocker, action: RecoveryAction) async {
        guard let operationID = blocker.operationID, !resolving.contains(operationID) else { return }
        resolving.insert(operationID)
        defer { resolving.remove(operationID) }
        do {
            switch action {
            case .complete:
                try await workbench.resolveSourceOperation(operationId: operationID, action: .complete)
            case .revert:
                try await workbench.resolveSourceOperation(operationId: operationID, action: .revert)
            case .abandon:
                try await workbench.resolveSourceOperation(operationId: operationID, action: .abandon)
            case .discard:
                try await workbench.discardCreation(operationId: operationID)
            }
            actionFailures[operationID] = nil
        } catch {
            actionFailures[operationID] = WorkbenchErrorPresentation.describe(error)
        }
        await reload()
    }

    private func reload() async {
        do {
            blockers = try await workbench.recoveryBlockers()
        } catch {
            // A closed workbench has nothing left to read; every other failure is shown and the next notice reads again.
            if case .Closed? = error as? WorkbenchError { return }
            guard !WorkbenchErrorPresentation.isCancellation(error) else { return }
            failureDidOccur(error)
        }
    }
}
