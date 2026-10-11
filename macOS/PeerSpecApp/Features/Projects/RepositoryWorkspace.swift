import AppKit
import SwiftUI

/// Binds a destructive confirmation to the source checkout and inspected target identity/HEAD.
struct WorktreeDeletionDraft {
    let project: ProjectRow
    let source: RepositorySnapshot
    let target: RepositorySnapshot
}

/// Retains the chosen committed branch, destination and spec subset through native checkout errors.
struct WorktreeCheckoutDraft: Identifiable {
    let id = UUID()
    let project: ProjectRow
    let snapshot: RepositorySnapshot
    var reference: String
    var newBranch = ""
    var detached = false
    var useExisting = true
    var selectedPaths: Set<String> = []
    var showAll = false
}

/// Edits sidebar visibility without changing a spec's source authority or retained history.
struct SpecificationVisibilityDraft: Identifiable {
    let project: ProjectRow
    var showAll: Bool
    var selectedPaths: Set<String>
    var id: String { project.id }
}

/// Main-actor repository presentation and explicit commands for one workbench window.
/// Rust owns Git, identity checks and persistence; cached snapshots never grant checkout authority.
@MainActor
final class RepositoryWorkspace: ObservableObject {
    weak var model: WorkbenchViewModel?
    @Published var browserProjectID: String?
    @Published private(set) var snapshots: [String: RepositorySnapshot] = [:]
    @Published private(set) var failures: [String: String] = [:]
    @Published private(set) var loadingIDs: Set<String> = []
    @Published private(set) var selections: [String: Set<String>] = [:]
    @Published private(set) var isWorking = false
    /// The core operation behind `isWorking`, so Cancel can reach it; nil while no command runs.
    @Published private(set) var runningOperationID: String?
    @Published private(set) var operationProgress: OperationProgress?
    @Published var checkoutDraft: WorktreeCheckoutDraft?
    @Published var deletionDraft: WorktreeDeletionDraft?
    @Published private(set) var branchPreview: RepositoryBranchPreview?
    @Published private(set) var isLoadingPreview = false
    @Published private(set) var checkoutFailure: String?
    @Published var visibilityDraft: SpecificationVisibilityDraft?
    @Published private(set) var visibilityFailure: String?
    /// The opened projects and specifications inside the checkout that a running Git command changes, from the
    /// core's component-wise membership; nil while no checkout runs.
    private(set) var checkoutMembership: RepositoryMembership?
    private var inspectedIDs: Set<String> = []
    private var loadGenerations: [String: UInt64] = [:]
    private var previewGeneration: UInt64 = 0

    func loadSelections(workbench: Workbench) async throws {
        let saved = try await workbench.projectSpecificationSelections()
        selections = Dictionary(uniqueKeysWithValues: saved.map { ($0.projectId, Set($0.relativePaths)) })
    }

    /// Whether the running checkout changes this project's folder.
    func affectsProject(id: String) -> Bool {
        checkoutMembership?.projectIds.contains(id) == true
    }

    /// Whether the running checkout changes this specification's folder.
    func affectsSpecification(id: String) -> Bool {
        checkoutMembership?.specificationIds.contains(id) == true
    }

    func activate(project: ProjectRow?) {
        guard let project, !inspectedIDs.contains(project.id), !loadingIDs.contains(project.id) else { return }
        Task { await refresh(project: project) }
    }

    /// Refresh reads Git metadata only; discovery in another worktree requires a separate Open action.
    func refresh(project: ProjectRow) async {
        guard let workbench = model?.workbench, !isWorking else { return }
        let generation = (loadGenerations[project.id] ?? 0) &+ 1
        loadGenerations[project.id] = generation
        loadingIDs.insert(project.id)
        failures[project.id] = nil
        defer { if loadGenerations[project.id] == generation { loadingIDs.remove(project.id) } }
        do {
            let snapshot = try await workbench.repositorySnapshot(projectId: project.id)
            guard generation == loadGenerations[project.id], !Task.isCancelled else { return }
            snapshots[project.id] = snapshot
            inspectedIDs.insert(project.id)
        } catch {
            guard generation == loadGenerations[project.id] else { return }
            failures[project.id] = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Runs one Git command under an operation identifier that `cancelRunningOperation` can reach.
    private func perform<Value>(on workbench: Workbench, _ command: @MainActor (String) async throws -> Value) async throws -> Value {
        let operationID = UUID().uuidString
        operationProgress = nil
        runningOperationID = operationID
        defer { if runningOperationID == operationID { runningOperationID = nil; operationProgress = nil } }
        return try await workbench.perform(operationID: operationID, command)
    }

    /// A late notice from an earlier operation cannot replace this operation's displayed progress.
    func acceptProgress(operationID: String, progress: OperationProgress) {
        guard runningOperationID == operationID else { return }
        operationProgress = progress
    }

    /// Cancels the running Git command; it settles as cancelled, which is not shown as a failure.
    func cancelRunningOperation() {
        guard let operationID = runningOperationID, let workbench = model?.workbench else { return }
        workbench.requestCancellation(of: operationID) { [weak self] error in
            self?.model?.alert = WorkbenchAlert(title: "Couldn’t cancel the operation", error: error)
        }
    }

    func fetchBranches(project: ProjectRow) async {
        guard let workbench = model?.workbench, !isWorking else { return }
        isWorking = true
        failures[project.id] = nil
        defer { isWorking = false }
        do {
            snapshots[project.id] = try await perform(on: workbench) { id in
                try await workbench.fetchRepositoryBranches(operationId: id, projectId: project.id)
            }
        } catch {
            // A cancelled fetch leaves the displayed branches as they were.
            if !WorkbenchErrorPresentation.isCancellation(error) { failures[project.id] = WorkbenchErrorPresentation.describe(error) }
        }
    }

    func showBrowser(project: ProjectRow) async {
        guard let model else { return }
        await refresh(project: project)
        guard snapshots[project.id] != nil || failures[project.id] != nil else {
            model.alert = WorkbenchAlert(title: "Git unavailable", message: "This project is not in a Git worktree.")
            return
        }
        model.select(.project(project.id))
        browserProjectID = project.id
    }

    func showCheckout(project: ProjectRow, reference: String) {
        guard let snapshot = snapshots[project.id], !isWorking else { return }
        checkoutFailure = nil
        branchPreview = nil
        checkoutDraft = WorktreeCheckoutDraft(project: project, snapshot: snapshot, reference: reference)
        Task { await previewBranch() }
    }

    func previewBranch() async {
        guard let draft = checkoutDraft, let workbench = model?.workbench else { return }
        previewGeneration &+= 1
        let generation = previewGeneration
        isLoadingPreview = true
        checkoutFailure = nil
        branchPreview = nil
        checkoutDraft?.selectedPaths = []
        defer { if generation == previewGeneration { isLoadingPreview = false } }
        do {
            let preview = try await workbench.repositoryBranchPreview(projectId: draft.project.id, reference: draft.reference)
            guard generation == previewGeneration, checkoutDraft?.id == draft.id,
                  checkoutDraft?.reference == draft.reference else { return }
            branchPreview = preview
        } catch {
            guard generation == previewGeneration else { return }
            checkoutFailure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Opens/creates exactly the previewed branch and stores the requested subset before navigation.
    func submitCheckout() async {
        guard let model, let workbench = model.workbench, let draft = checkoutDraft,
              let preview = branchPreview, preview.reference == draft.reference, !isWorking else { return }
        let branch = draft.snapshot.branches.first { $0.reference == draft.reference }
        let existing = draft.useExisting && draft.newBranch.isEmpty && !draft.detached ? branch?.worktreePath : nil
        guard draft.showAll || !draft.selectedPaths.isEmpty else { return }
        isWorking = true
        checkoutFailure = nil
        defer { isWorking = false }
        do {
            let paths = draft.showAll ? nil : draft.selectedPaths.sorted()
            let opened: AddProjectResult
            if let existing {
                opened = try await perform(on: workbench) { id in
                    try await workbench.openRepositoryWorktree(operationId: id, projectId: draft.project.id, path: existing)
                }
                try await workbench.saveProjectSpecificationSelection(projectId: opened.projectId, relativePaths: paths)
            } else {
                opened = try await perform(on: workbench) { id in
                    try await workbench.createRepositoryWorktree(operationId: id, projectId: draft.project.id,
                        expectedGeneration: draft.project.catalogGeneration, expectedRevision: draft.snapshot.revision,
                        reference: draft.reference, expectedBranchHead: preview.head, relativePaths: paths,
                        destination: nil, newBranch: draft.newBranch.isEmpty ? nil : draft.newBranch,
                        detached: draft.detached)
                }
            }
            try await loadSelections(workbench: workbench)
            await model.reloadCatalog()
            model.expandedProjectIDs.insert(opened.projectId)
            guard let project = model.catalog?.projects.first(where: { $0.id == opened.projectId }) else {
                throw WorkbenchError.unavailable("The worktree was opened but is no longer in the catalog. Reopen its folder.")
            }
            let chosen = project.specifications.first { $0.available && (draft.showAll || draft.selectedPaths.contains($0.relativePath)) }
            if let chosen { model.select(.specification(chosen.id)) }
            else { model.select(.project(project.id)) }
            // Drop isWorking only after all durable mutations and presentation publication finish.
            isWorking = false
            await refresh(project: project)
            await refresh(project: draft.project)
            checkoutDraft = nil
            browserProjectID = nil
        } catch {
            // A cancelled checkout is not a failure; the form stays open and the catalog is reread below.
            if !WorkbenchErrorPresentation.isCancellation(error) { checkoutFailure = WorkbenchErrorPresentation.describe(error) }
            do { try await loadSelections(workbench: workbench) }
            catch { checkoutFailure = (checkoutFailure ?? "") + " Could not reload sidebar selections: " + WorkbenchErrorPresentation.describe(error) }
            await model.reloadCatalog()
        }
    }

    /// Freezes drafts throughout checkout, refusing active runs or correction input before Git starts.
    func switchBranch(project: ProjectRow, reference: String, newBranch: String? = nil) async {
        guard let model, let workbench = model.workbench, let snapshot = snapshots[project.id],
              let workspace = model.conversations, !isWorking else { return }
        isWorking = true
        failures[project.id] = nil
        let membership: RepositoryMembership
        do {
            membership = try await workbench.repositoryMembership(root: snapshot.root)
        } catch {
            isWorking = false
            failures[project.id] = WorkbenchErrorPresentation.describe(error)
            return
        }
        let ids = Set(membership.specificationIds)
        guard !model.isCreatingSpecification, !model.isSavingRoots,
              model.rootSettingsDraft == nil, !model.isAddingProject,
              model.renameProjectDraft == nil, !model.isShowingCreation else {
            isWorking = false
            failures[project.id] = "Finish or dismiss the project/specification form before switching branches."
            return
        }
        guard !workspace.hasActiveAgentRuns(specificationIDs: ids) else {
            isWorking = false
            failures[project.id] = "Stop or finish this worktree's active agent turn before switching branches."
            return
        }
        checkoutMembership = membership
        defer { checkoutMembership = nil; isWorking = false; workspace.cancelRemoval(specificationIDs: ids) }
        guard await workspace.prepareToRemove(specificationIDs: ids) else {
            failures[project.id] = "Save or cancel the affected discussion's correction or pending input before switching branches."
            return
        }
        model.beginRepositoryCheckout(membership: membership)
        do {
            _ = try await perform(on: workbench) { id in
                try await workbench.switchRepositoryBranch(operationId: id, projectId: project.id,
                    expectedGeneration: project.catalogGeneration, expectedRevision: snapshot.revision,
                    reference: reference, newBranch: newBranch)
            }
        } catch {
            // A cancelled switch is not a failure; the checkout is reconciled below either way.
            if !WorkbenchErrorPresentation.isCancellation(error) { failures[project.id] = WorkbenchErrorPresentation.describe(error) }
        }
        checkoutMembership = nil
        await model.finishRepositoryCheckout(membership: membership)
        isWorking = false
        let commandFailure = failures[project.id]
        await refresh(project: project)
        if let commandFailure { failures[project.id] = commandFailure }
    }

    func showDeletion(project: ProjectRow, path: String) async {
        guard let workbench = model?.workbench, let snapshot = snapshots[project.id], !isWorking else { return }
        isWorking = true
        failures[project.id] = nil
        defer { isWorking = false }
        do {
            let target = try await workbench.previewRepositoryWorktreeDeletion(projectId: project.id, path: path)
            deletionDraft = WorktreeDeletionDraft(project: project, source: snapshot, target: target)
        } catch { failures[project.id] = WorkbenchErrorPresentation.describe(error) }
    }

    /// Flushes retained discussion drafts before a confirmed deletion and reconciles affected readers.
    func deleteWorktree(_ draft: WorktreeDeletionDraft) async {
        guard let model, let workbench = model.workbench, let workspace = model.conversations, !isWorking else { return }
        let root = draft.target.root
        isWorking = true
        failures[draft.project.id] = nil
        let membership: RepositoryMembership
        do {
            membership = try await workbench.repositoryMembership(root: root)
        } catch {
            isWorking = false
            failures[draft.project.id] = WorkbenchErrorPresentation.describe(error)
            return
        }
        let ids = Set(membership.specificationIds)
        let affectedProjects = model.catalog?.projects.filter { membership.projectIds.contains($0.id) } ?? []
        guard !model.isCreatingSpecification, !model.isSavingRoots, model.rootSettingsDraft == nil,
              !model.isAddingProject, !model.isOpeningSpecification, model.renameProjectDraft == nil, !model.isShowingCreation else {
            isWorking = false
            failures[draft.project.id] = "Finish or dismiss the project/specification form before deleting a worktree."
            return
        }
        guard !workspace.hasActiveAgentRuns(specificationIDs: ids) else {
            isWorking = false
            failures[draft.project.id] = "Stop or finish this worktree's active agent turn before deleting it."
            return
        }
        checkoutMembership = membership
        var deleted = false
        defer {
            checkoutMembership = nil
            isWorking = false
            if !deleted { workspace.cancelRemoval(specificationIDs: ids) }
        }
        guard await workspace.prepareToRemove(specificationIDs: ids) else {
            failures[draft.project.id] = "Save or cancel the affected discussion's correction or pending input before deleting the worktree."
            return
        }
        model.beginRepositoryCheckout(membership: membership)
        do {
            _ = try await perform(on: workbench) { id in
                try await workbench.deleteRepositoryWorktree(operationId: id, projectId: draft.project.id,
                    expectedGeneration: draft.project.catalogGeneration, expectedRevision: draft.source.revision,
                    path: root, expectedWorktreeRevision: draft.target.revision)
            }
            deleted = true
            if model.selectedSpecification.map({ ids.contains($0.id) }) == true ||
                affectedProjects.contains(where: { $0.id == model.selectedProject?.id }) {
                model.select(.project(draft.project.id))
            }
            workspace.completeRemoval(specificationIDs: ids)
            for project in affectedProjects {
                model.expandedProjectIDs.remove(project.id)
                snapshots[project.id] = nil
                inspectedIDs.remove(project.id)
            }
        } catch {
            // A cancelled deletion is not a failure; the worktree state is reconciled below either way.
            if !WorkbenchErrorPresentation.isCancellation(error) { failures[draft.project.id] = WorkbenchErrorPresentation.describe(error) }
        }
        checkoutMembership = nil
        await model.finishRepositoryCheckout(membership: membership)
        isWorking = false
        let commandFailure = failures[draft.project.id]
        await refresh(project: draft.project)
        if let commandFailure { failures[draft.project.id] = commandFailure }
    }

    func openWorktree(project: ProjectRow, path: String) async {
        guard let model, let workbench = model.workbench, !isWorking else { return }
        isWorking = true
        failures[project.id] = nil
        defer { isWorking = false }
        do {
            let opened = try await perform(on: workbench) { id in
                try await workbench.openRepositoryWorktree(operationId: id, projectId: project.id, path: path)
            }
            await model.reloadCatalog()
            guard let row = model.catalog?.projects.first(where: { $0.id == opened.projectId }) else {
                throw WorkbenchError.unavailable("The opened worktree is no longer in the catalog.")
            }
            model.expandedProjectIDs.insert(row.id)
            model.select(.project(row.id))
            showVisibility(project: row)
            isWorking = false
            await refresh(project: row)
        } catch {
            if !WorkbenchErrorPresentation.isCancellation(error) { failures[project.id] = WorkbenchErrorPresentation.describe(error) }
        }
    }

    func showVisibility(project: ProjectRow) {
        visibilityFailure = nil
        visibilityDraft = SpecificationVisibilityDraft(project: project,
            showAll: selections[project.id] == nil,
            selectedPaths: selections[project.id] ?? Set(project.specifications.filter(\.available).map(\.relativePath)))
    }

    func saveVisibility() async {
        guard let model, let workbench = model.workbench, let draft = visibilityDraft, !isWorking else { return }
        isWorking = true
        visibilityFailure = nil
        defer { isWorking = false }
        do {
            try await workbench.saveProjectSpecificationSelection(projectId: draft.project.id,
                relativePaths: draft.showAll ? nil : draft.selectedPaths.sorted())
            try await loadSelections(workbench: workbench)
            await model.reloadCatalog()
            visibilityDraft = nil
            browserProjectID = nil
        } catch { visibilityFailure = WorkbenchErrorPresentation.describe(error) }
    }
}
