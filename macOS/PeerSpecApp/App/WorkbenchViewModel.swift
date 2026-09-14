import AppKit
import Foundation

/// Identifies a row in the catalog without coupling navigation to a filtered projection.
enum CatalogSelection: Hashable {
    case project(String)
    case specification(String)
    case document(specificationID: String, relativePath: String)
}

/// Selects the catalog field searched by the Rust workbench.
enum CatalogSearchScope: String, CaseIterable, Identifiable {
    case all = "All"
    case projects = "Projects"
    case specifications = "Specifications"

    var id: Self { self }

    var coreValue: SearchScope {
        switch self {
        case .all: .all
        case .projects: .projects
        case .specifications: .specifications
        }
    }
}

/// Selects formatted reading or exact saved source for the active document.
enum ReaderMode: String, CaseIterable, Identifiable {
    case read = "Read"
    case source = "Source"

    var id: Self { self }
}

/// Stable identity for document-specific presentation state.
struct DocumentKey: Hashable {
    let specificationID: String
    let relativePath: String
}

/// Separates formatted and source scroll coordinates for one saved document.
struct ReaderPositionKey: Hashable {
    let document: DocumentKey
    let mode: ReaderMode
}

/// Carries a validated DOM target and a unique identity so repeated outline actions remain observable.
struct OutlineRequest: Equatable {
    let id: UInt64
    let anchor: String

    init?(id: UInt64, anchor: String) {
        guard Self.isValid(anchor) else { return nil }
        self.id = id
        self.anchor = anchor
    }

    private static func isValid(_ anchor: String) -> Bool {
        if anchor.hasPrefix("h-") {
            let offset = anchor.dropFirst(2)
            return !offset.isEmpty
                && offset.count <= 20
                && offset.allSatisfy { $0.isASCII && $0.isNumber }
        }
        guard anchor.hasPrefix("md-") else { return false }
        let slug = anchor.dropFirst(3)
        guard !slug.isEmpty, slug.utf8.count <= 4_096 else { return false }
        return slug.unicodeScalars.allSatisfy {
            CharacterSet.alphanumerics.contains($0) || $0 == "_" || $0 == "-"
        }
    }
}

/// User-editable Add project input, retained if validation or persistence fails.
struct AddProjectDraft {
    var path = ""
    var label = ""
}

/// User-editable root configuration, retained until a successful save or dismissal.
struct RootSettingsDraft: Identifiable {
    let projectID: String
    let projectLabel: String
    var roots: [String]

    var id: String { projectID }
}

/// Captures the displayed catalog version while a native rename form is edited.
struct RenameProjectDraft: Identifiable {
    let project: ProjectRow
    var label: String
    var id: String { project.id }
}

/// User-editable creation input and the core-produced destination preview.
struct CreationDraft: Equatable {
    var projectID = ""
    var root = ""
    var title = ""
    var folder = ""
}

/// Presents an actionable failure without discarding the selection or in-progress input.
struct WorkbenchAlert: Identifiable {
    let id = UUID()
    let title: String
    let message: String
    var dismissTitle = "OK"
}

/// Resolves the app-owned database directory, including an explicit isolated CLI location for native validation.
struct WorkbenchLaunchConfiguration {
    let dataDirectory: URL

    init(arguments: [String], fileManager: FileManager) throws {
        let option = "--data-directory"
        let matches = arguments.indices.filter { arguments[$0] == option }
        guard matches.count <= 1 else {
            throw CocoaError(.fileReadInvalidFileName, userInfo: [
                NSLocalizedDescriptionKey: "Use --data-directory only once."
            ])
        }
        if let index = matches.first {
            let valueIndex = arguments.index(after: index)
            guard arguments.indices.contains(valueIndex), !arguments[valueIndex].isEmpty else {
                throw CocoaError(.fileReadInvalidFileName, userInfo: [
                    NSLocalizedDescriptionKey: "--data-directory requires an absolute path."
                ])
            }
            let value = arguments[valueIndex]
            guard value.hasPrefix("/") else {
                throw CocoaError(.fileReadInvalidFileName, userInfo: [
                    NSLocalizedDescriptionKey: "--data-directory must be an absolute path."
                ])
            }
            dataDirectory = URL(fileURLWithPath: value, isDirectory: true).standardizedFileURL
        } else {
            let support = try fileManager.url(
                for: .applicationSupportDirectory,
                in: .userDomainMask,
                appropriateFor: nil,
                create: true
            )
            dataDirectory = support.appendingPathComponent("PeerSpec", isDirectory: true)
        }
    }
}

/// Owns the main-window catalog, selection and cancellable workbench requests.
/// All observable mutations are isolated to the main actor; Rust remains authoritative for catalog and files.
@MainActor
final class WorkbenchViewModel: ObservableObject {
    @Published private(set) var catalog: CatalogSnapshot?
    @Published private(set) var visibleCatalog: CatalogSnapshot?
    @Published var selection: CatalogSelection?
    @Published private(set) var documents: [DocumentEntry] = []
    @Published var selectedDocumentPath: String?
    @Published private(set) var documentSnapshot: DocumentSnapshot?
    @Published private(set) var selectedAsset: AssetData?
    @Published private(set) var isLoadingCatalog = false
    @Published private(set) var isLoadingDocuments = false
    @Published private(set) var isLoadingDocument = false
    @Published private(set) var catalogFailure: String?
    @Published private(set) var documentFailure: String?
    @Published var query = ""
    @Published var searchScope: CatalogSearchScope = .all
    @Published var readerMode: ReaderMode = .read
    @Published var expandedProjectIDs: Set<String> = []
    @Published var expandedSpecificationIDs: Set<String> = []
    @Published var isOutlineVisible = false
    @Published var requestedOutline: OutlineRequest?
    @Published var alert: WorkbenchAlert?

    @Published var isShowingAddProject = false
    @Published var addProjectDraft = AddProjectDraft()
    @Published var addProjectFailure: String?
    @Published private(set) var isAddingProject = false
    @Published var renameProjectDraft: RenameProjectDraft?
    @Published private(set) var renameProjectFailure: String?
    @Published private(set) var isRenamingProject = false
    @Published private(set) var removingProjectIDs: Set<String> = []

    @Published var rootSettingsDraft: RootSettingsDraft?
    @Published var rootSettingsFailure: String?
    @Published private(set) var isSavingRoots = false

    @Published var isShowingCreation = false
    @Published var creationDraft = CreationDraft()
    @Published private(set) var creationPlan: CreationPlan?
    @Published var creationFailure: String?
    @Published private(set) var isPreviewingCreation = false
    @Published private(set) var isCreatingSpecification = false

    @Published private(set) var conversations: ConversationWorkspace?
    @Published var isChatVisible = false
    private var workbench: Workbench?
    private let dataDirectoryPath: String?
    private var isStarting = false
    private var isOpeningSpecification = false
    private var savingRootsProjectID: String?
    private var creatingSpecificationProjectID: String?
    private var catalogLifecycle: UInt64 = 0
    private var searchTask: Task<Void, Never>?
    private var documentListTask: Task<Void, Never>?
    private var documentTask: Task<Void, Never>?
    private var creationPreviewTask: Task<Void, Never>?
    private var catalogGeneration: UInt64 = 0
    private var documentListGeneration: UInt64 = 0
    private(set) var documentGeneration: UInt64 = 0
    private var creationGeneration: UInt64 = 0
    private var outlineRequestID: UInt64 = 0
    private var selectedDocumentBySpecification: [String: String] = [:]
    private var readerModeByDocument: [DocumentKey: ReaderMode] = [:]
    private var readingPositions: [ReaderPositionKey: CGPoint] = [:]
    private var refreshGenerations: [String: UInt64] = [:]
    private var refreshTasks: [String: Task<Void, Never>] = [:]

    private lazy var projectWatches = ProjectWatchSet { [weak self] projectID in
        self?.refreshProjectAfterFileEvent(projectID: projectID)
    }
    private lazy var standaloneSpecificationWatch = StandaloneSpecificationWatchSet { [weak self] specificationID in
        self?.refreshStandaloneSpecificationAfterFileEvent(specificationID: specificationID)
    }

    init(
        fileManager: FileManager = .default,
        arguments: [String] = CommandLine.arguments
    ) {
        do {
            let configuration = try WorkbenchLaunchConfiguration(
                arguments: arguments,
                fileManager: fileManager
            )
            dataDirectoryPath = configuration.dataDirectory.path
            workbench = nil
            catalogFailure = nil
        } catch {
            dataDirectoryPath = nil
            workbench = nil
            catalogFailure = Self.describe(error)
        }
    }

    deinit {
        searchTask?.cancel()
        documentListTask?.cancel()
        documentTask?.cancel()
        creationPreviewTask?.cancel()
        refreshTasks.values.forEach { $0.cancel() }
    }

    var selectedProject: ProjectRow? {
        guard case let .project(id) = selection else { return nil }
        return project(id: id)
    }

    var selectedSpecification: SpecificationRow? {
        switch selection {
        case let .specification(id), let .document(id, _):
            return specification(id: id)
        case .project, .none:
            return nil
        }
    }

    var selectedDocument: DocumentEntry? {
        guard let selectedDocumentPath else { return nil }
        return documents.first { $0.relativePath == selectedDocumentPath }
    }

    var canStartCreation: Bool {
        catalog?.projects.contains(where: { !$0.roots.isEmpty }) == true
    }

    var canCreateSpecification: Bool {
        creationPlan != nil && creationFailure == nil && !isPreviewingCreation && !isCreatingSpecification
    }

    func start() async {
        guard !isStarting, workbench == nil, let dataDirectoryPath else { return }
        isStarting = true
        isLoadingCatalog = true
        catalogFailure = nil
        defer {
            isStarting = false
            if workbench == nil { isLoadingCatalog = false }
        }

        do {
            let startedWorkbench = try await Workbench(dataDirectory: dataDirectoryPath)
            try Task.checkCancellation()
            workbench = startedWorkbench
            conversations = ConversationWorkspace(workbench: startedWorkbench)
            await reloadCatalog()
            await refreshRegisteredProjects()
        } catch is CancellationError {
            return
        } catch {
            catalogFailure = Self.describe(error)
        }
    }

    func reloadCatalog() async {
        guard let workbench else { return }
        catalogGeneration &+= 1
        let generation = catalogGeneration
        isLoadingCatalog = true
        catalogFailure = nil
        do {
            let snapshot = try await workbench.listCatalog()
            guard generation == catalogGeneration, !Task.isCancelled else { return }
            acceptCatalog(snapshot)
        } catch is CancellationError {
            return
        } catch {
            guard generation == catalogGeneration else { return }
            catalogFailure = Self.describe(error)
        }
        if generation == catalogGeneration { isLoadingCatalog = false }
    }

    func setSearchQuery(_ value: String) {
        query = value
        scheduleFilter()
    }

    func setSearchScope(_ value: CatalogSearchScope) {
        searchScope = value
        scheduleFilter()
    }

    func select(_ newSelection: CatalogSelection?) {
        switch newSelection {
        case let .project(id):
            guard project(id: id) != nil else { return }
        case let .specification(id), let .document(id, _):
            guard specification(id: id) != nil else { return }
        case .none: break
        }
        guard selection != newSelection else { return }
        let previousSpecificationID = selectedSpecification?.id
        selection = newSelection
        standaloneSpecificationWatch.replaceSpecification(selectedSpecification)
        requestedOutline = nil
        switch newSelection {
        case let .specification(id):
            expandedSpecificationIDs.insert(id)
            if previousSpecificationID != id {
                loadDocuments(specificationID: id)
            }
        case let .document(specificationID, relativePath):
            expandedSpecificationIDs.insert(specificationID)
            selectedDocumentBySpecification[specificationID] = relativePath
            if previousSpecificationID == specificationID,
               documents.contains(where: { $0.relativePath == relativePath }) {
                activateDocument(specificationID: specificationID, relativePath: relativePath)
            } else {
                loadDocuments(specificationID: specificationID)
            }
        case .project, .none:
            documentListTask?.cancel()
            documentTask?.cancel()
            documentListGeneration &+= 1
            documentGeneration &+= 1
            documents = []
            selectedDocumentPath = nil
            documentSnapshot = nil
            selectedAsset = nil
            documentFailure = nil
            isLoadingDocuments = false
            isLoadingDocument = false
        }
    }

    func selectDocument(path: String?) {
        guard let specification = selectedSpecification else { return }
        if let path {
            selection = .document(specificationID: specification.id, relativePath: path)
            expandedSpecificationIDs.insert(specification.id)
        }
        guard selectedDocumentPath != path else { return }
        selectedDocumentPath = path
        documentSnapshot = nil
        selectedAsset = nil
        documentFailure = nil
        requestedOutline = nil
        guard let path else {
            documentTask?.cancel()
            documentGeneration &+= 1
            isLoadingDocument = false
            return
        }
        selectedDocumentBySpecification[specification.id] = path
        let key = DocumentKey(specificationID: specification.id, relativePath: path)
        readerMode = readerModeByDocument[key] ?? .read
        loadDocument(specificationID: specification.id, relativePath: path)
    }

    func setSpecificationExpanded(_ specificationID: String, expanded: Bool) {
        if expanded {
            expandedSpecificationIDs.insert(specificationID)
            if selectedSpecification?.id != specificationID {
                select(.specification(specificationID))
            }
        } else {
            expandedSpecificationIDs.remove(specificationID)
        }
    }

    func setReaderMode(_ mode: ReaderMode) {
        readerMode = mode
        guard let specification = selectedSpecification, let selectedDocumentPath else { return }
        readerModeByDocument[DocumentKey(
            specificationID: specification.id,
            relativePath: selectedDocumentPath
        )] = mode
    }

    func readingPosition(for key: DocumentKey, mode: ReaderMode) -> CGPoint {
        readingPositions[ReaderPositionKey(document: key, mode: mode)] ?? .zero
    }

    func setReadingPosition(_ position: CGPoint, for key: DocumentKey, mode: ReaderMode) {
        readingPositions[ReaderPositionKey(document: key, mode: mode)] = position
    }

    func showAddProject() {
        addProjectFailure = nil
        isShowingAddProject = true
    }

    func showRenameProject(_ project: ProjectRow) {
        guard !removingProjectIDs.contains(project.id), !isRenamingProject else { return }
        renameProjectFailure = nil
        renameProjectDraft = RenameProjectDraft(project: project, label: project.label)
    }

    func renameProject() async {
        guard let workbench, let draft = renameProjectDraft, !isRenamingProject,
              !removingProjectIDs.contains(draft.project.id) else { return }
        isRenamingProject = true
        renameProjectFailure = nil
        defer { isRenamingProject = false }
        do {
            _ = try await workbench.renameProject(
                projectId: draft.project.id, label: draft.label,
                expectedGeneration: draft.project.catalogGeneration
            )
            invalidateCatalogRequests()
            await reloadCatalog()
            renameProjectDraft = nil
        } catch {
            renameProjectFailure = Self.describe(error)
        }
    }

    /// Removal freezes only this project's composers, then asks Rust to commit
    /// visibility. Source identity, saved drafts and reading positions are retained.
    @discardableResult
    func removeProject(_ project: ProjectRow) async -> Bool {
        guard let workbench, let conversations,
              let currentProject = self.project(id: project.id),
              !removingProjectIDs.contains(project.id) else { return false }
        guard !isAddingProject, !isOpeningSpecification,
              renameProjectDraft?.project.id != project.id,
              rootSettingsDraft?.projectID != project.id,
              savingRootsProjectID != project.id,
              creatingSpecificationProjectID != project.id,
              !(isShowingCreation && creationDraft.projectID == project.id) else {
            alert = WorkbenchAlert(
                title: "Project Is in Use",
                message: "Finish or dismiss the project or specification form, then choose Remove from Opened Projects again.",
                dismissTitle: "Return to Work"
            )
            return false
        }

        let specificationIDs = Set(currentProject.specifications.map(\.id))
        removingProjectIDs.insert(project.id)
        invalidateCatalogRequests()
        refreshTasks[project.id]?.cancel()
        refreshTasks[project.id] = nil
        refreshGenerations[project.id, default: 0] &+= 1
        var removed = false
        defer {
            removingProjectIDs.remove(project.id)
            if !removed { conversations.cancelRemoval(specificationIDs: specificationIDs) }
        }

        guard await conversations.prepareToRemove(specificationIDs: specificationIDs) else {
            alert = WorkbenchAlert(
                title: "Project Has Unsaved Work",
                message: "Return to the affected chat to save or cancel its correction, retry an unsaved draft, or confirm its pending message. Then choose Remove from Opened Projects again. Your input has been retained.",
                dismissTitle: "Return to Work"
            )
            return false
        }
        do {
            _ = try await workbench.removeProject(
                projectId: project.id, expectedGeneration: project.catalogGeneration
            )
            removed = true
            invalidateCatalogRequests()
            if selectedProject?.id == project.id || selectedSpecification?.projectId == project.id {
                select(nil)
            }
            conversations.completeRemoval(specificationIDs: specificationIDs)
            expandedProjectIDs.remove(project.id)
            // A command's snapshot can predate another project's removal. Remove
            // this row from the latest presentation before reading current state.
            if let catalog {
                acceptCatalog(CatalogSnapshot(
                    projects: catalog.projects.filter { $0.id != project.id },
                    standaloneSpecs: catalog.standaloneSpecs
                ))
            }
            await reloadCatalog()
            return true
        } catch {
            alert = WorkbenchAlert(
                title: "Couldn’t Remove Project", message: Self.describe(error),
                dismissTitle: "Return to Work"
            )
            await reloadCatalog()
            return false
        }
    }

    func chooseProjectDirectory() {
        let panel = NSOpenPanel()
        panel.title = "Choose a Project Folder"
        panel.prompt = "Choose"
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        addProjectDraft.path = url.path
        if addProjectDraft.label.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            addProjectDraft.label = url.lastPathComponent
        }
    }

    func addProject() async {
        guard let workbench, !isAddingProject, removingProjectIDs.isEmpty else { return }
        isAddingProject = true
        addProjectFailure = nil
        do {
            let result = try await workbench.addProject(
                path: addProjectDraft.path,
                label: addProjectDraft.label
            )
            invalidateCatalogRequests()
            await reloadCatalog()
            expandedProjectIDs.insert(result.projectId)
            select(.project(result.projectId))
            addProjectDraft = AddProjectDraft()
            isShowingAddProject = false
        } catch is CancellationError {
            isAddingProject = false
            return
        } catch {
            addProjectFailure = Self.describe(error)
        }
        isAddingProject = false
    }

    func chooseAndOpenSpecification() {
        let panel = NSOpenPanel()
        panel.title = "Open Specification"
        panel.prompt = "Open"
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { await openSpecification(path: url.path) }
    }

    func chooseAndRepairSpecification(_ specification: SpecificationRow) {
        let panel = NSOpenPanel()
        panel.title = "Locate \(specification.title)"
        panel.prompt = "Locate"
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { await repairSpecification(specificationID: specification.id, path: url.path) }
    }

    func repairSpecification(specificationID: String, path: String) async {
        guard let workbench, !isOpeningSpecification,
              let specification = specification(id: specificationID),
              specification.projectId.map({ !removingProjectIDs.contains($0) }) ?? true else { return }
        isOpeningSpecification = true
        defer { isOpeningSpecification = false }
        do {
            let row = try await workbench.repairSpecification(
                specificationId: specificationID,
                path: path
            )
            invalidateCatalogRequests()
            await reloadCatalog()
            select(.specification(row.id))
        } catch is CancellationError {
            return
        } catch {
            alert = WorkbenchAlert(title: "Couldn’t Locate Specification", message: Self.describe(error))
        }
    }

    func openSpecification(path: String) async {
        guard let workbench, !isOpeningSpecification, removingProjectIDs.isEmpty else { return }
        isOpeningSpecification = true
        defer { isOpeningSpecification = false }
        do {
            let row = try await workbench.openSpecification(path: path)
            invalidateCatalogRequests()
            await reloadCatalog()
            select(.specification(row.id))
        } catch is CancellationError {
            return
        } catch {
            alert = WorkbenchAlert(title: "Couldn’t Open Specification", message: Self.describe(error))
        }
    }

    func showRootSettings(for project: ProjectRow) {
        guard !removingProjectIDs.contains(project.id) else { return }
        rootSettingsFailure = nil
        rootSettingsDraft = RootSettingsDraft(
            projectID: project.id,
            projectLabel: project.label,
            roots: project.roots
        )
    }

    func saveRootSettings() async {
        guard let workbench, let draft = rootSettingsDraft, !isSavingRoots,
              !removingProjectIDs.contains(draft.projectID) else { return }
        isSavingRoots = true
        savingRootsProjectID = draft.projectID
        defer { savingRootsProjectID = nil }
        rootSettingsFailure = nil
        refreshTasks[draft.projectID]?.cancel()
        refreshTasks[draft.projectID] = nil
        refreshGenerations[draft.projectID] = (refreshGenerations[draft.projectID] ?? 0) &+ 1
        do {
            _ = try await workbench.setProjectRoots(
                projectId: draft.projectID,
                roots: draft.roots
            )
            invalidateCatalogRequests()
            await reloadCatalog()
            rootSettingsDraft = nil
        } catch is CancellationError {
            isSavingRoots = false
            return
        } catch {
            rootSettingsFailure = Self.describe(error)
        }
        isSavingRoots = false
    }

    func showCreation(for preferredProject: ProjectRow? = nil) {
        let selectedSpecificationProject = selectedSpecification?.projectId.flatMap { project(id: $0) }
        if let selected = preferredProject ?? selectedProject ?? selectedSpecificationProject,
           selected.roots.isEmpty {
            showRootSettings(for: selected)
            return
        }
        guard let chosenProject = preferredProject
            ?? selectedProject
            ?? selectedSpecificationProject
            ?? catalog?.projects.first(where: { !$0.roots.isEmpty }) else {
            alert = WorkbenchAlert(
                title: "Configure Specification Locations",
                message: "Add Specification is unavailable while every project has discovery disabled. Open Specification remains available."
            )
            return
        }
        guard !removingProjectIDs.contains(chosenProject.id) else { return }
        creationDraft = CreationDraft(
            projectID: chosenProject.id,
            root: chosenProject.roots.first ?? "",
            title: "",
            folder: ""
        )
        creationPlan = nil
        creationFailure = nil
        isShowingCreation = true
        scheduleCreationPreview()
    }

    func updateCreationDraft(_ update: (inout CreationDraft) -> Void) {
        update(&creationDraft)
        creationPlan = nil
        creationFailure = nil
        scheduleCreationPreview()
    }

    func rootsForCreationProject() -> [String] {
        project(id: creationDraft.projectID)?.roots ?? []
    }

    func createSpecification() async {
        guard canCreateSpecification, let workbench, let plan = creationPlan,
              !removingProjectIDs.contains(creationDraft.projectID) else { return }
        isCreatingSpecification = true
        creatingSpecificationProjectID = creationDraft.projectID
        defer { creatingSpecificationProjectID = nil }
        creationFailure = nil
        do {
            let row = try await workbench.createSpecification(
                projectId: creationDraft.projectID,
                root: creationDraft.root,
                title: creationDraft.title,
                folder: creationDraft.folder,
                planId: plan.planId
            )
            invalidateCatalogRequests()
            await reloadCatalog()
            isShowingCreation = false
            select(.specification(row.id))
        } catch is CancellationError {
            isCreatingSpecification = false
            return
        } catch {
            creationFailure = Self.describe(error)
            scheduleCreationPreview()
        }
        isCreatingSpecification = false
    }

    func refreshSelectedProject() {
        let projectID: String?
        switch selection {
        case let .project(id): projectID = id
        case let .specification(id): projectID = specification(id: id)?.projectId
        case let .document(specificationID, _): projectID = specification(id: specificationID)?.projectId
        case .none: projectID = nil
        }
        guard let projectID else { return }
        refreshProjectAfterFileEvent(projectID: projectID)
    }

    func startSourceDiscussion(snapshot: DocumentSnapshot, range: NSRange) {
        guard range.location != NSNotFound, range.length > 0, let conversations else { return }
        let specificationID = snapshot.specificationId
        Task {
            if let draftID = await conversations.newDiscussion(snapshot: snapshot, range: range) {
                conversations.selectedDraftIDs[specificationID] = draftID
                if selectedSpecification?.id == specificationID { isChatVisible = true }
            } else if let failure = conversations.failure {
                alert = WorkbenchAlert(title: "Discussion Not Created", message: failure)
            }
        }
    }

    func requestOutline(_ entry: OutlineEntry) {
        guard documentSnapshot?.outline.contains(where: { $0.anchor == entry.anchor }) == true else {
            alert = WorkbenchAlert(
                title: "Outline Location Unavailable",
                message: "The selected heading no longer belongs to the active document."
            )
            return
        }
        setReaderMode(.read)
        issueOutlineRequest(anchor: entry.anchor)
    }

    func openDocumentLink(relativePath: String, fragment: String?, generation: UInt64) {
        guard generation == documentGeneration else { return }
        guard documents.contains(where: { $0.relativePath == relativePath }) else {
            alert = WorkbenchAlert(
                title: "Linked Document Unavailable",
                message: "The linked path is not in this specification’s approved document inventory: \(relativePath)"
            )
            return
        }
        selectDocument(path: relativePath)
        if let fragment, !fragment.isEmpty {
            issueOutlineRequest(anchor: fragment)
        }
    }

    private func issueOutlineRequest(anchor: String) {
        outlineRequestID &+= 1
        guard let request = OutlineRequest(id: outlineRequestID, anchor: anchor) else {
            alert = WorkbenchAlert(
                title: "Outline Location Unavailable",
                message: "The document link contains an invalid heading location."
            )
            return
        }
        requestedOutline = request
    }

    func loadCapturedAsset(resourceID: String, generation: UInt64) async throws -> AssetData {
        guard generation == documentGeneration else { throw CancellationError() }
        guard let workbench else { throw CancellationError() }
        let asset = try await workbench.readCapturedAsset(resourceId: resourceID)
        guard generation == documentGeneration else { throw CancellationError() }
        return asset
    }

    private func refreshRegisteredProjects() async {
        guard let registeredProjects = catalog?.projects else { return }
        for project in registeredProjects {
            guard !Task.isCancelled else { return }
            let task = startProjectRefresh(projectID: project.id, failureTitle: "Project Refresh Failed")
            await task?.value
        }
    }

    private func acceptCatalog(_ snapshot: CatalogSnapshot) {
        searchTask?.cancel()
        catalogGeneration &+= 1
        isLoadingCatalog = false
        let isInitialCatalog = catalog == nil
        catalogFailure = nil
        catalog = snapshot
        if isInitialCatalog {
            expandedProjectIDs.formUnion(snapshot.projects.map(\.id))
        }
        projectWatches.replaceProjects(snapshot.projects)
        let openedSpecificationIDs = Set(snapshot.projects
            .filter { !removingProjectIDs.contains($0.id) }
            .flatMap(\.specifications).map(\.id) + snapshot.standaloneSpecs.map(\.id))
        conversations?.resumeOpenedSpecifications(openedSpecificationIDs)
        standaloneSpecificationWatch.replaceSpecification(selectedSpecification)
        if query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            visibleCatalog = snapshot
        } else {
            visibleCatalog = nil
            scheduleFilter()
        }
    }

    /// Separates catalog lifetimes so a pre-mutation scan/filter cannot restore
    /// a removed row, including after that same project identity is reopened.
    private func invalidateCatalogRequests() {
        catalogLifecycle &+= 1
        catalogGeneration &+= 1
        searchTask?.cancel()
        isLoadingCatalog = false
    }

    private func scheduleFilter() {
        searchTask?.cancel()
        catalogGeneration &+= 1
        let generation = catalogGeneration
        guard !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            visibleCatalog = catalog
            isLoadingCatalog = false
            return
        }
        guard let workbench else { return }
        let query = query
        let scope = searchScope.coreValue
        isLoadingCatalog = true
        searchTask = Task {
            do {
                try await Task.sleep(for: .milliseconds(100))
                let filtered = try await workbench.filterCatalog(query: query, scope: scope)
                guard generation == catalogGeneration, !Task.isCancelled else { return }
                visibleCatalog = filtered
                catalogFailure = nil
                isLoadingCatalog = false
            } catch is CancellationError {
                return
            } catch {
                guard generation == catalogGeneration else { return }
                let message = Self.describe(error)
                catalogFailure = message
                isLoadingCatalog = false
                if visibleCatalog != nil {
                    alert = WorkbenchAlert(title: "Search Failed", message: message)
                }
            }
        }
    }

    private func loadDocuments(specificationID: String) {
        documentListTask?.cancel()
        documentTask?.cancel()
        documentListGeneration &+= 1
        documentGeneration &+= 1
        let generation = documentListGeneration
        documents = []
        selectedDocumentPath = selectedDocumentBySpecification[specificationID]
        documentSnapshot = nil
        selectedAsset = nil
        documentFailure = nil
        isLoadingDocuments = true
        isLoadingDocument = false
        guard let workbench else { return }
        documentListTask = Task {
            do {
                let entries = try await workbench.listDocuments(specificationId: specificationID)
                guard generation == documentListGeneration, !Task.isCancelled else { return }
                documents = entries
                isLoadingDocuments = false
                let preferred = selectedDocumentBySpecification[specificationID]
                if let preferred, entries.contains(where: { $0.relativePath == preferred }) {
                    selection = .document(specificationID: specificationID, relativePath: preferred)
                    activateDocument(specificationID: specificationID, relativePath: preferred)
                } else if let preferred {
                    selectedDocumentPath = preferred
                    documentFailure = "The selected document is no longer available at \(preferred)."
                } else if let first = entries.first {
                    selectDocument(path: first.relativePath)
                }
            } catch is CancellationError {
                return
            } catch {
                guard generation == documentListGeneration else { return }
                isLoadingDocuments = false
                documentFailure = Self.describe(error)
            }
        }
    }

    private func activateDocument(specificationID: String, relativePath: String) {
        guard selectedDocumentPath != relativePath || documentSnapshot == nil && selectedAsset == nil else {
            return
        }
        selectedDocumentPath = relativePath
        documentSnapshot = nil
        selectedAsset = nil
        documentFailure = nil
        requestedOutline = nil
        selectedDocumentBySpecification[specificationID] = relativePath
        let key = DocumentKey(specificationID: specificationID, relativePath: relativePath)
        readerMode = readerModeByDocument[key] ?? .read
        loadDocument(specificationID: specificationID, relativePath: relativePath)
    }

    private func loadDocument(specificationID: String, relativePath: String) {
        documentTask?.cancel()
        documentGeneration &+= 1
        let generation = documentGeneration
        documentSnapshot = nil
        selectedAsset = nil
        documentFailure = nil
        isLoadingDocument = true
        guard let workbench else { return }
        let entry = documents.first { $0.relativePath == relativePath }
        documentTask = Task {
            do {
                switch entry?.kind {
                case .image:
                    let asset = try await workbench.readAsset(
                        specificationId: specificationID,
                        relativePath: relativePath
                    )
                    guard generation == documentGeneration, !Task.isCancelled else { return }
                    selectedAsset = asset
                case .markdown:
                    let snapshot = try await workbench.readDocument(
                        specificationId: specificationID,
                        relativePath: relativePath
                    )
                    guard generation == documentGeneration, !Task.isCancelled else { return }
                    documentSnapshot = snapshot
                case .unsupported, .none:
                    documentFailure = "This file type is not supported. Its path remains available in the document list."
                }
            } catch is CancellationError {
                return
            } catch {
                guard generation == documentGeneration else { return }
                documentFailure = Self.describe(error)
            }
            if generation == documentGeneration { isLoadingDocument = false }
        }
    }

    private func scheduleCreationPreview() {
        creationPreviewTask?.cancel()
        creationGeneration &+= 1
        let generation = creationGeneration
        creationPlan = nil
        let draft = creationDraft
        guard !draft.projectID.isEmpty, !draft.root.isEmpty, !draft.folder.isEmpty else {
            isPreviewingCreation = false
            return
        }
        guard let workbench else { return }
        isPreviewingCreation = true
        creationPreviewTask = Task {
            do {
                try await Task.sleep(for: .milliseconds(150))
                let plan = try await workbench.previewCreation(
                    projectId: draft.projectID,
                    root: draft.root,
                    folder: draft.folder
                )
                guard generation == creationGeneration, creationDraft == draft, !Task.isCancelled else { return }
                creationPlan = plan
                creationFailure = nil
            } catch is CancellationError {
                return
            } catch {
                guard generation == creationGeneration, creationDraft == draft else { return }
                creationFailure = Self.describe(error)
            }
            if generation == creationGeneration { isPreviewingCreation = false }
        }
    }

    @discardableResult
    private func startProjectRefresh(
        projectID: String,
        failureTitle: String = "Refresh Failed"
    ) -> Task<Void, Never>? {
        guard let workbench, project(id: projectID) != nil,
              !removingProjectIDs.contains(projectID) else { return nil }
        refreshTasks[projectID]?.cancel()
        let generation = (refreshGenerations[projectID] ?? 0) &+ 1
        refreshGenerations[projectID] = generation
        let lifecycle = catalogLifecycle
        let task = Task { [weak self] in
            guard let self else { return }
            defer {
                if refreshGenerations[projectID] == generation { refreshTasks[projectID] = nil }
            }
            do {
                let snapshot = try await workbench.refreshProject(projectId: projectID)
                guard refreshGenerations[projectID] == generation,
                      lifecycle == catalogLifecycle, !Task.isCancelled else { return }
                acceptCatalog(snapshot)
                if let selectedSpecification,
                   selectedSpecification.projectId == projectID {
                    let specificationID = selectedSpecification.id
                    loadDocuments(specificationID: specificationID)
                }
            } catch is CancellationError {
                return
            } catch {
                guard refreshGenerations[projectID] == generation,
                      lifecycle == catalogLifecycle, !Task.isCancelled else { return }
                alert = WorkbenchAlert(title: failureTitle, message: Self.describe(error))
            }
        }
        refreshTasks[projectID] = task
        return task
    }

    private func refreshProjectAfterFileEvent(projectID: String) {
        startProjectRefresh(projectID: projectID)
    }

    private func refreshStandaloneSpecificationAfterFileEvent(specificationID: String) {
        guard selectedSpecification?.id == specificationID else { return }
        loadDocuments(specificationID: specificationID)
    }

    private func project(id: String) -> ProjectRow? {
        catalog?.projects.first { $0.id == id }
    }

    private func specification(id: String) -> SpecificationRow? {
        guard let catalog else { return nil }
        return catalog.projects.lazy.flatMap(\.specifications).first { $0.id == id }
            ?? catalog.standaloneSpecs.first { $0.id == id }
    }

    private static func describe(_ error: Error) -> String {
        if let workbenchError = error as? WorkbenchError {
            switch workbenchError {
            case let .InvalidInput(message), let .Unavailable(message),
                 let .Conflict(message), let .Limit(message),
                 let .Storage(message), let .Io(message),
                 let .InvalidEncoding(message), let .RecoveryRequired(message):
                return message
            }
        }
        if let localized = error as? LocalizedError, let description = localized.errorDescription {
            return description
        }
        return String(describing: error)
    }
}
