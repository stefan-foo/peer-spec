import AppKit
import Combine
import Foundation
import SwiftUI

/// Identifies a row in the catalog without coupling navigation to a filtered projection.
enum CatalogSelection: Hashable {
    case project(String)
    case specification(String)
    case document(specificationID: String, relativePath: String)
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

/// A document the core was told is displayed, with the saved revision that is displayed.
struct RegisteredOpenDocument: Equatable {
    let document: DocumentKey
    let revision: String
}

/// One failed diagram at one saved source revision; repeated clicks reopen its pending repair.
struct DiagramRepairKey: Hashable {
    let document: DocumentKey
    let revision: String
    let span: UInt32
}

/// Separates formatted and source scroll coordinates for one saved document.
struct ReaderPositionKey: Hashable {
    let document: DocumentKey
    let mode: ReaderMode
}

/// Carries a heading anchor that the core validated (`validateHeadingAnchor`) and a unique identity, so repeated
/// outline actions remain observable.
struct OutlineRequest: Equatable {
    let id: UInt64
    let anchor: String
}

/// User-editable Add project input, retained if validation or persistence fails.
struct AddProjectDraft {
    var path = ""
    var label = ""
    var trust: ProjectTrust = .untrusted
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

/// Retains a specification's identity and visible input while its name is edited.
struct RenameSpecificationDraft: Identifiable {
    let specification: SpecificationRow
    var title: String
    var id: String { specification.id }
}

/// User-editable creation input and the core-produced destination preview.
struct CreationDraft: Equatable {
    var projectID = ""
    var root = ""
    var title = ""
    var folder = ""
}

/// Retains actionable failure content for nonmodal presentation without discarding selection or input.
struct WorkbenchAlert: Identifiable {
    let id = UUID()
    let title: String
    let message: String
    var severity: WorkbenchErrorPresentation.Severity = .error
}

extension WorkbenchAlert {
    /// Presents `error` by its stable code; `context` names what the failure applies to, such as a path.
    init(title: String, error: Error, context: String? = nil) {
        let presentation = WorkbenchErrorPresentation.present(error)
        self.init(title: title, message: context.map { "\($0)\n\(presentation.text)" } ?? presentation.text,
                  severity: presentation.severity)
    }
}

/// Reads the explicit isolated data directory that native validation passes with `--data-directory`.
/// Without it the core resolves `PEERSPEC_HOME` or the default `~/.peerspec`; the app never computes a default.
struct WorkbenchLaunchConfiguration {
    /// The validated override, or nil when the core chooses the directory.
    let dataDirectory: URL?

    init(arguments: [String]) throws {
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
            dataDirectory = nil
        }
    }
}

/// Owns the main-window catalog, selection and cancellable workbench requests.
/// All observable mutations are isolated to the main actor; Rust remains authoritative for catalog and files.
@MainActor
final class WorkbenchViewModel: ObservableObject {
    @Published private(set) var appearancePreference = AppearancePreference.system
    @Published private(set) var inlineDiscussionTabLayout = InlineDiscussionTabLayout.arrows
    @Published private(set) var externalApplicationPath = ""
    @Published private(set) var isSavingPreferences = false
    @Published private(set) var preferencesLoaded = false
    @Published private(set) var projectSort = ProjectSortKey.manual
    @Published private(set) var specificationSort = SpecificationSortKey.alphabeticalAscending
    @Published private(set) var manualProjectOrder: [String] = []
    @Published var showAllSpecificationProjectIDs: Set<String> = []
    private var activityRefreshTask: Task<Void, Never>?
    let repositories = RepositoryWorkspace()
    /// The published catalog for lookups: every registered project and specification, available or not.
    @Published private(set) var catalog: CatalogSnapshot?
    /// What the sidebar shows, ordered, searched and projected by the core (`catalogView`).
    @Published private(set) var visibleCatalog: CatalogPresentation?
    /// The core's archive of specifications whose source is unavailable, in catalog order.
    @Published private(set) var archivedSpecifications: [SpecificationRow] = []
    @Published var selection: CatalogSelection?
    @Published private(set) var documents: [DocumentEntry] = []
    @Published private(set) var documentInventoryWarnings: [String] = []
    @Published private(set) var outstandingProposals: [ProposalSummary] = []
    @Published private(set) var proposalAffectedPaths: Set<String> = []
    @Published private(set) var proposalDiscoveryFailure: String?
    @Published var selectedDocumentPath: String?
    @Published private(set) var documentSnapshot: DocumentSnapshot? { didSet { registerOpenDocument() } }
    @Published private(set) var documentChangedOnDisk = false
    @Published private(set) var selectedAsset: AssetData? { didSet { registerOpenDocument() } }
    @Published private(set) var isLoadingCatalog = false
    @Published private(set) var isLoadingDocuments = false
    @Published private(set) var isLoadingDocument = false
    @Published private(set) var catalogFailure: String?
    @Published private(set) var documentFailure: String?
    @Published var query = ""
    @Published private(set) var isCatalogSearchVisible = false
    @Published private(set) var catalogSearchActivationID: UInt64 = 0
    @Published var isStartingInlineDiscussion = false
    var diagramRepairDrafts: [DiagramRepairKey: String] = [:]
    @Published var readerMode: ReaderMode = .read
    @Published private(set) var readerZoom: CGFloat = 1
    @Published var expandedProjectIDs: Set<String> = []
    @Published var expandedSpecificationIDs: Set<String> = []
    @Published var isOutlineVisible = false
    @Published var discussionRevealID: UUID?
    @Published var requestedOutline: OutlineRequest?
    @Published var alert: WorkbenchAlert?

    @Published var isShowingAddProject = false
    @Published var isShowingArchive = false
    @Published var addProjectDraft = AddProjectDraft()
    @Published var addProjectFailure: String?
    @Published var updatingProjectTrustIDs: Set<String> = []
    @Published private(set) var isAddingProject = false
    @Published var renameSpecificationDraft: RenameSpecificationDraft?
    @Published private(set) var renameSpecificationFailure: String?
    @Published private(set) var isRenamingSpecification = false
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

    @Published private(set) var discussionInbox: DiscussionInbox?
    @Published private(set) var conversations: ConversationWorkspace?
    /// Identifies the one inline thread currently presented over the reader.
    @Published private(set) var focusedDiscussionID: String?
    /// Invalidates older asynchronous marker selections when the visible inline editor changes.
    var inlineDiscussionNavigationGeneration: UInt64 = 0
    /// A current renderer rectangle used only for native inline presentation placement.
    @Published private(set) var focusedDiscussionGeometry: RenderedDiscussionGeometry?
    @Published var isChatVisible = false
    let commandPalette = CommandPalette()
    let readerScrollOverview = ReaderScrollOverview()
    /// Current visibility, including temporary disclosure when opening a specific discussion.
    @Published var isInlineChatRailExpanded = false
    /// Explicit disclosure choice; opening a discussion does not replace this saved preference.
    private var preferredInlineChatRailExpanded = false
    /// Saved layout choice retained across document navigation and application launches.
    @Published var isInlineChatRailDocked = false
    /// Filters the list across document navigation without dismissing a retained conversation.
    @Published var inlineChatStatusFilter: InlineChatStatusFilter = .all
    /// Preferred floating discussion size retained across navigation; available reader space bounds rendering.
    @Published var inlineChatRailSize: CGSize?
    @Published var inlineChatRailDiscussionID: String?
    @Published var discussionToReattach: ConversationSession?
    @Published var sourceReveal: SourceRevealRequest?
    private var referenceNavigationID = UUID()
    private(set) var workbench: Workbench?
    /// The one observer of the core's change feed; exists exactly while `workbench` does.
    private(set) var changes: WorkbenchChanges?
    /// Names this interface in the data directory's holder record, which another application shows when it finds the directory in use.
    static let interfaceName = "Peer Spec for macOS"
    /// Nil when the launch arguments were invalid; that failure is then already reported through `catalogFailure`.
    private let launchConfiguration: WorkbenchLaunchConfiguration?
    /// The directory the core resolved when it opened the store, reused by a restart, including isolated validation runs.
    var dataDirectoryURL: URL? { workbench.map { URL(fileURLWithPath: $0.dataDirectory(), isDirectory: true) } }
    /// Why the core refused the data directory; the startup refusal screen replaces the workbench while it is set.
    @Published private(set) var storeRefusal: StoreRefusal?
    /// A failed Start fresh attempt, shown beside the refusal that offered it.
    @Published private(set) var freshStartFailure: String?
    /// Where Start fresh archived the earlier data directory, until the user dismisses the notice.
    @Published private(set) var freshStartArchive: String?
    private var isStarting = false
    private(set) var isOpeningSpecification = false
    private var savingRootsProjectID: String?
    /// Registers the running project scan with the core so Cancel can reach it; set only while Add runs.
    private var addProjectOperationID: String?
    /// Registers the running root-save scan with the core so Cancel can reach it; set only while Save runs.
    private var saveRootsOperationID: String?
    private var creatingSpecificationProjectID: String?
    private var catalogLifecycle: UInt64 = 0
    private var searchTask: Task<Void, Never>?
    private var documentListTask: Task<Void, Never>?
    private var documentTask: Task<Void, Never>?
    private var documentLoadGeneration: UInt64 = 0
    private var creationPreviewTask: Task<Void, Never>?
    private var catalogGeneration: UInt64 = 0
    private var documentListGeneration: UInt64 = 0
    private(set) var documentGeneration: UInt64 = 0
    private var creationGeneration: UInt64 = 0
    private var outlineRequestID: UInt64 = 0
    private var selectedDocumentBySpecification: [String: String] = [:]
    private var discussionViewBySpecification: [String: Bool] = [:]
    private var selectionPreferenceKey: String? {
        dataDirectoryURL.map { "native.window.lastSpecification.\($0.path)" }
    }
    private var readerModeByDocument: [DocumentKey: ReaderMode] = [:]
    private var readingPositions: [ReaderPositionKey: CGPoint] = [:]
    private var refreshGenerations: [String: UInt64] = [:]
    private var refreshTasks: [String: Task<Void, Never>] = [:]
    /// Reloads the published catalog after a `CatalogChanged` notice and reconciles the open specification's
    /// documents with it; notices that arrive during a reload cost one more.
    private lazy var catalogRefresh = CoalescedRefresh { [weak self] in await self?.reloadCatalogAndReconcileOpenDocuments() }
    private lazy var proposalRefresh = CoalescedRefresh { [weak self] in await self?.readOutstandingProposals() }
    /// Newest revision the core announced for a document while it was loading, compared when the load adopts its own.
    private var announcedDuringLoad: [DocumentKey: String] = [:]
    /// The document most recently registered with the core as displayed, so an unchanged one is not registered again.
    private var registeredOpenDocument: RegisteredOpenDocument?
    init(arguments: [String] = CommandLine.arguments) {
        do {
            launchConfiguration = try WorkbenchLaunchConfiguration(arguments: arguments)
            workbench = nil
            catalogFailure = nil
        } catch {
            launchConfiguration = nil
            workbench = nil
            catalogFailure = Self.describe(error)
        }
        repositories.model = self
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

    /// Repository controls follow the selected project, specification or document.
    var repositoryProject: ProjectRow? {
        if let selectedProject { return selectedProject }
        guard let id = selectedSpecification?.projectId else { return nil }
        return catalog?.projects.first { $0.id == id }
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

    /// The recovery blockers of the open workbench; nil while no workbench is open.
    var recoveryBlockers: RecoveryBlockers? { conversations?.agentSettings.recovery }

    /// Resolves the current native inline presentation from the retained workspace identity.
    var focusedDiscussion: ConversationSession? {
        guard let focusedDiscussionID else { return nil }
        return conversations?.sessions[focusedDiscussionID]
    }

    var canStartCreation: Bool {
        catalog?.projects.contains(where: { !$0.roots.isEmpty }) == true
    }

    var canCreateSpecification: Bool {
        creationPlan != nil && creationFailure == nil && !isPreviewingCreation && !isCreatingSpecification
    }

    func start() async {
        await openWorkbench(startingFresh: false)
    }

    /// After the user confirmed it: archives the data directory refused as `needsFreshStart` beside itself and
    /// opens a new baseline store. The core never deletes the archive; its path stays in `freshStartArchive`.
    func startFresh() async {
        guard case .needsFreshStart? = storeRefusal else { return }
        await openWorkbench(startingFresh: true)
    }

    func dismissFreshStartArchive() {
        freshStartArchive = nil
    }

    /// Stops observing, drops the workspaces that retain the workbench and closes it, so the data directory's
    /// exclusive lock is released when this returns, even while another reference to the workbench exists. The
    /// quit and restart flow ends here after agents have stopped and drafts are saved; native validation uses it
    /// to reopen one directory in a new model, which simulates a restart. It does not stop agents or flush drafts.
    /// The model no longer has a workbench afterwards, even when closing fails.
    func closeWorkbench() async throws {
        proposalRefresh.cancel()
        searchTask?.cancel()
        documentListTask?.cancel()
        documentTask?.cancel()
        creationPreviewTask?.cancel()
        activityRefreshTask?.cancel()
        catalogRefresh.cancel()
        refreshTasks.values.forEach { $0.cancel() }
        // Stop the observer first: closing resolves its pending wait with `Closed`, which it would show.
        changes?.stop()
        changes = nil
        discussionInbox?.stop()
        discussionInbox = nil
        conversations = nil
        let closing = workbench
        workbench = nil
        try await closing?.close()
    }

    /// Starts the change-feed observer for a newly opened workbench and registers the model's own reactions:
    /// catalog changes reload the published catalog, an announced
    /// revision of the open document raises the changed-on-disk notice, and a resynchronization re-reads both.
    private func observeChanges(of workbench: Workbench) -> WorkbenchChanges {
        let observer = WorkbenchChanges(workbench: workbench)
        observer.failureDidOccur = { [weak self] error in
            self?.alert = WorkbenchAlert(title: "Live updates are interrupted", error: error)
        }
        observer.observe(owner: self, ChangeHandlers(
            catalog: { [weak self] in self?.catalogRefresh.request() },
            document: { [weak self] specificationID, relativePath, revision in
                self?.documentRevisionWasAnnounced(
                    DocumentKey(specificationID: specificationID, relativePath: relativePath), revision: revision)
            },
            conversation: { [weak self] _ in self?.proposalRefresh.request() },
            progress: { [weak self] operationID, progress in
                self?.repositories.acceptProgress(operationID: operationID, progress: progress)
            },
            discussionGroup: { [weak self] _, _ in self?.proposalRefresh.request() },
            resync: { [weak self] in self?.resynchronize() }
        ))
        changes = observer
        return observer
    }

    private func resynchronize() {
        catalogRefresh.request()
        proposalRefresh.request()
    }

    /// Discovers outstanding evidence independently of the discussion's resolution or attention.
    /// Retaining a composer provides the existing review owner without selecting or marking it read.
    private func readOutstandingProposals() async {
        guard let workbench, let conversations, let specificationID = selectedSpecification?.id else { return }
        do {
            let result = try await workbench.outstandingProposals(specificationId: specificationID)
            for summary in result.proposals {
                try Task.checkCancellation()
                _ = try await conversations.retainDiscussion(conversationID: summary.conversationId)
            }
            guard !Task.isCancelled, selectedSpecification?.id == specificationID else { return }
            outstandingProposals = result.proposals
            proposalAffectedPaths = Set(result.affectedPaths)
            proposalDiscoveryFailure = nil
        } catch let error where Self.isCancellation(error) {
            return
        } catch {
            guard selectedSpecification?.id == specificationID else { return }
            proposalDiscoveryFailure = Self.describe(error)
        }
    }

    /// Reloads the catalog a `CatalogChanged` notice announced, then reads the open specification's document
    /// inventory again, because the core's background scans that follow file events publish only that notice.
    private func reloadCatalogAndReconcileOpenDocuments() async {
        await readCatalog()
        guard let specificationID = selectedSpecification?.id else { return }
        await reconcileOpenDocuments(specificationID: specificationID)
    }

    /// Tells the core which document is displayed and at which saved revision, so it announces a change of the
    /// saved bytes (`DocumentChanged`) after the refresh that a file event starts.
    private func registerOpenDocument() {
        let displayed: RegisteredOpenDocument?
        if let snapshot = documentSnapshot {
            displayed = RegisteredOpenDocument(
                document: DocumentKey(specificationID: snapshot.specificationId, relativePath: snapshot.relativePath),
                revision: snapshot.revision)
        } else if let asset = selectedAsset, let specification = selectedSpecification, let path = selectedDocumentPath {
            displayed = RegisteredOpenDocument(
                document: DocumentKey(specificationID: specification.id, relativePath: path), revision: asset.revision)
        } else {
            displayed = nil
        }
        guard displayed != registeredOpenDocument, let workbench else { return }
        do {
            try workbench.setOpenDocuments(documents: displayed.map {
                [OpenDocument(specificationId: $0.document.specificationID, relativePath: $0.document.relativePath,
                              revision: $0.revision)]
            } ?? [])
            registeredOpenDocument = displayed
        } catch {
            alert = WorkbenchAlert(title: "Document changes are not observed", error: error)
        }
    }

    /// The core announced the saved revision of a document. The open document is compared at once, or when its
    /// load in progress adopts its own revision, so a change committed during the load is never lost.
    private func documentRevisionWasAnnounced(_ key: DocumentKey, revision: String) {
        guard let specification = selectedSpecification, let path = selectedDocumentPath,
              key == DocumentKey(specificationID: specification.id, relativePath: path) else { return }
        if isLoadingDocument {
            announcedDuringLoad[key] = revision
        } else if let displayed = documentSnapshot?.revision ?? selectedAsset?.revision {
            documentChangedOnDisk = revision != displayed
        }
    }

    /// Applies the revision announced while the document was loading, now that the load has adopted its own.
    private func compareAnnouncedRevisionAfterLoad() {
        defer { announcedDuringLoad.removeAll() }
        guard let specification = selectedSpecification, let path = selectedDocumentPath,
              let announced = announcedDuringLoad[DocumentKey(specificationID: specification.id, relativePath: path)],
              let displayed = documentSnapshot?.revision ?? selectedAsset?.revision else { return }
        documentChangedOnDisk = announced != displayed
    }

    private func openWorkbench(startingFresh: Bool) async {
        guard !isStarting, workbench == nil, let launchConfiguration else { return }
        isStarting = true
        isLoadingCatalog = true
        catalogFailure = nil
        freshStartFailure = nil
        defer {
            isStarting = false
            if workbench == nil { isLoadingCatalog = false }
        }
        let dataDirectory = launchConfiguration.dataDirectory?.path

        do {
            let startedWorkbench: Workbench
            if startingFresh {
                startedWorkbench = try await Workbench.startFresh(dataDirectory: dataDirectory, interface: Self.interfaceName)
            } else {
                startedWorkbench = try await Workbench(dataDirectory: dataDirectory, interface: Self.interfaceName)
            }
            // Record the archive before any later setup step can fail so its path is never lost.
            if let archive = startedWorkbench.archivedDirectory() { freshStartArchive = archive }
            storeRefusal = nil
            try Task.checkCancellation()
            let preferences = try await startedWorkbench.presentationPreferences()
            guard let appearance = AppearancePreference(rawValue: preferences.appearance) else {
                throw CocoaError(.coderReadCorrupt)
            }
            appearancePreference = appearance
            externalApplicationPath = preferences.externalApplicationPath
            guard let projectSort = ProjectSortKey(preference: preferences.projectSort),
                  let specificationSort = SpecificationSortKey(preference: preferences.specificationSort),
                  let tabLayout = InlineDiscussionTabLayout(rawValue: preferences.inlineDiscussionTabLayout) else {
                throw CocoaError(.coderReadCorrupt)
            }
            self.projectSort = projectSort
            self.specificationSort = specificationSort
            inlineDiscussionTabLayout = tabLayout
            isInlineChatRailDocked = preferences.inlineChatRailDocked
            preferredInlineChatRailExpanded = preferences.inlineChatRailExpanded
            isInlineChatRailExpanded = preferences.inlineChatRailExpanded
            manualProjectOrder = preferences.manualProjectOrder
            preferencesLoaded = true
            // The cursor is read before the first snapshot below, so no later change is missed.
            let changes = observeChanges(of: startedWorkbench)
            workbench = startedWorkbench
            discussionInbox = DiscussionInbox(workbench: startedWorkbench, changes: changes)
            discussionInbox?.requestRefresh()
            try await startedWorkbench.startFileEvents()
            try await repositories.loadSelections(workbench: startedWorkbench)
            conversations = ConversationWorkspace(workbench: startedWorkbench, changes: changes) { [weak self] specificationID, relativePaths in
                self?.reloadAcceptedSource(specificationID: specificationID, relativePaths: relativePaths)
            } didDelete: { [weak self] session in
                guard let self else { return }
                // The reader derives markers from the workspace, which it does not observe directly.
                self.objectWillChange.send()
                if self.focusedDiscussionID == session.id { self.dismissFocusedDiscussion() }
                if self.discussionToReattach?.id == session.id { self.discussionToReattach = nil }
            }
            conversations?.navigateToEditingOrigin = { [weak self] session in
                guard let self, let conversations, specification(id: session.saved.specificationId) != nil else {
                    throw WorkbenchError.unavailable("Reopen the originating specification's project to view its chat.")
                }
                select(.specification(session.saved.specificationId))
                await documentListTask?.value
                guard selectedSpecification?.id == session.saved.specificationId else { throw CancellationError() }
                conversations.selectDiscussion(specificationID: session.saved.specificationId, draftID: session.id)
                if session.saved.scope == .inline { await openInlineDiscussion(session) }
                else { isChatVisible = true }
                NSApp.windows.first { $0.isVisible && $0.identifier?.rawValue == "workbench" }?.makeKeyAndOrderFront(nil)
            }
            conversations?.agentSettings.recovery.failureDidOccur = { [weak self] error in
                self?.alert = WorkbenchAlert(title: "Recovery state could not be read", error: error)
            }
            conversations?.activityDidChange = { [weak self] in
                guard let self else { return }
                activityRefreshTask?.cancel()
                activityRefreshTask = Task { [weak self] in
                    do { try await Task.sleep(for: .milliseconds(100)) } catch { return }
                    await self?.reloadCatalog()
                }
            }
            conversations?.openReference = { [weak self] specificationID, reference in
                guard let self else { throw CancellationError() }
                try await self.openMessageReference(specificationID: specificationID, reference: reference)
            }
            await conversations?.agentSettings.loadConfiguration()
            // Provider discovery is setup only: it validates the configured executable and model
            // availability without creating a conversation or starting an agent turn.
            conversations?.agentSettings.discover()
            await reloadCatalog()
            await refreshRegisteredProjects()
            await refreshStandaloneSpecifications()
        } catch let error where Self.isCancellation(error) {
            return
        } catch {
            if case let WorkbenchError.StoreRefused(refusal, _, _) = error {
                storeRefusal = refusal
            } else if startingFresh {
                // The refusal that offered Start fresh stays visible with the failure beside it.
                freshStartFailure = Self.describe(error)
            } else {
                storeRefusal = nil
                catalogFailure = Self.describe(error)
            }
        }
    }

    /// Publishes preferences only after the core confirms persistence; one write is admitted at a time.
    func savePreferences(appearance: AppearancePreference? = nil, externalApplicationPath: String? = nil,
                         projectSort: ProjectSortKey? = nil, specificationSort: SpecificationSortKey? = nil,
                         manualProjectOrder: [String]? = nil,
                         inlineDiscussionTabLayout: InlineDiscussionTabLayout? = nil,
                         inlineChatRailDocked: Bool? = nil, inlineChatRailExpanded: Bool? = nil) {
        guard let workbench, preferencesLoaded, !isSavingPreferences else { return }
        isSavingPreferences = true
        Task {
            await writePreferences(
                to: workbench, appearance: appearance, externalApplicationPath: externalApplicationPath,
                projectSort: projectSort, specificationSort: specificationSort, manualProjectOrder: manualProjectOrder,
                inlineDiscussionTabLayout: inlineDiscussionTabLayout, inlineChatRailDocked: inlineChatRailDocked,
                inlineChatRailExpanded: inlineChatRailExpanded)
        }
    }

    /// Writes the preferences that are not nil over the saved ones. The caller has set `isSavingPreferences`; it is
    /// cleared when the write and, after an ordering change, the sidebar's new order have both been published.
    private func writePreferences(
        to workbench: Workbench, appearance: AppearancePreference? = nil, externalApplicationPath: String? = nil,
        projectSort: ProjectSortKey? = nil, specificationSort: SpecificationSortKey? = nil,
        manualProjectOrder: [String]? = nil, inlineDiscussionTabLayout: InlineDiscussionTabLayout? = nil,
        inlineChatRailDocked: Bool? = nil, inlineChatRailExpanded: Bool? = nil
    ) async {
        defer { isSavingPreferences = false }
        let selectedAppearance = appearance ?? appearancePreference
        let selectedApplication = externalApplicationPath ?? self.externalApplicationPath
        let selectedProjectSort = projectSort ?? self.projectSort
        let selectedSpecificationSort = specificationSort ?? self.specificationSort
        let selectedManualOrder = manualProjectOrder ?? self.manualProjectOrder
        let selectedTabLayout = inlineDiscussionTabLayout ?? self.inlineDiscussionTabLayout
        let selectedRailDocked = inlineChatRailDocked ?? isInlineChatRailDocked
        let selectedRailExpanded = inlineChatRailExpanded ?? preferredInlineChatRailExpanded
        let orderingChanged = selectedProjectSort != self.projectSort
            || selectedSpecificationSort != self.specificationSort || selectedManualOrder != self.manualProjectOrder
        do {
            try await workbench.savePresentationPreferences(preferences: PresentationPreferences(
                appearance: selectedAppearance.rawValue,
                externalApplicationPath: selectedApplication,
                inlineDiscussionTabLayout: selectedTabLayout.rawValue,
                inlineChatRailDocked: selectedRailDocked,
                inlineChatRailExpanded: selectedRailExpanded,
                projectSort: selectedProjectSort.preference,
                specificationSort: selectedSpecificationSort.preference,
                manualProjectOrder: selectedManualOrder
            ))
            appearancePreference = selectedAppearance
            self.externalApplicationPath = selectedApplication
            self.inlineDiscussionTabLayout = selectedTabLayout
            self.isInlineChatRailDocked = selectedRailDocked
            self.preferredInlineChatRailExpanded = selectedRailExpanded
            if inlineChatRailExpanded != nil { self.isInlineChatRailExpanded = selectedRailExpanded }
            self.projectSort = selectedProjectSort
            self.specificationSort = selectedSpecificationSort
            self.manualProjectOrder = selectedManualOrder
            NSApp.appearance = selectedAppearance.nsAppearance
            if orderingChanged { await scheduleCatalogView().value }
        } catch {
            alert = WorkbenchAlert(title: "Unable to save preferences", error: error)
        }
    }

    /// The order the sidebar shows, as the core takes it.
    private var catalogSort: CatalogSort {
        CatalogSort(projects: projectSort, specifications: specificationSort, manualProjectOrder: manualProjectOrder)
    }

    /// Commits a move among all opened projects. The core computes the complete manual order to save from the
    /// insertion gap, so a filtered or hidden row can never be reordered by accident.
    func moveProject(_ id: String, to index: Int) {
        guard projectSort == .manual, query.isEmpty, let workbench, preferencesLoaded, !isSavingPreferences,
              let destination = UInt64(exactly: index) else { return }
        isSavingPreferences = true
        let sort = catalogSort
        Task {
            do {
                let order = try await workbench.movedManualOrder(sort: sort, projectId: id, destination: destination)
                await writePreferences(to: workbench, manualProjectOrder: order)
            } catch {
                isSavingPreferences = false
                alert = WorkbenchAlert(title: "Couldn’t move project", error: error)
            }
        }
    }

    func reloadCatalog() async {
        await catalogRefresh.refresh()
    }

    /// Serial catalog reads share the notice refresh. Search generations affect only the sidebar
    /// presentation; a mutation invalidates the snapshot through its catalog lifetime.
    private func readCatalog() async {
        guard let workbench else { return }
        let lifecycle = catalogLifecycle
        isLoadingCatalog = true
        catalogFailure = nil
        do {
            let snapshot = try await workbench.listCatalog()
            guard lifecycle == catalogLifecycle, !Task.isCancelled else { return }
            await acceptCatalog(snapshot).value
        } catch let error where Self.isCancellation(error) {
            return
        } catch {
            guard lifecycle == catalogLifecycle else { return }
            catalogFailure = Self.describe(error)
        }
        if lifecycle == catalogLifecycle { isLoadingCatalog = false }
    }

    func setSearchQuery(_ value: String) {
        query = value
        scheduleCatalogView()
    }

    /// Reveals catalog filtering without altering the selected project, specification, document or draft.
    func activateCatalogSearch() {
        isCatalogSearchVisible = true
        catalogSearchActivationID &+= 1
    }

    /// Clears the transient catalog filter and returns the sidebar to its normal tree state.
    func dismissCatalogSearch() {
        isCatalogSearchVisible = false
        setSearchQuery("")
    }

    func select(_ newSelection: CatalogSelection?) {
        switch newSelection {
        case let .project(id):
            guard project(id: id) != nil else { return }
        case let .specification(id), let .document(id, _):
            guard specification(id: id) != nil else { return }
        case .none: break
        }
        let previouslyShowingDiscussions = isChatVisible
        dismissDiscussionPresentation()
        guard selection != newSelection else { return }
        let previousSpecificationID = selectedSpecification?.id
        selection = newSelection
        if previousSpecificationID != selectedSpecification?.id {
            if let previousSpecificationID {
                discussionViewBySpecification[previousSpecificationID] = previouslyShowingDiscussions
            }
            isChatVisible = selectedSpecification.flatMap { discussionViewBySpecification[$0.id] } ?? false
            outstandingProposals = []
            proposalAffectedPaths = []
            proposalDiscoveryFailure = nil
        }
        if selectedSpecification != nil { proposalRefresh.request() }
        if let key = selectionPreferenceKey {
            if let id = selectedSpecification?.id { UserDefaults.standard.set(id, forKey: key) }
            else { UserDefaults.standard.removeObject(forKey: key) }
        }
        repositories.activate(project: repositoryProject)
        clearRequestedOutline()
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
            documentInventoryWarnings = []
            selectedDocumentPath = nil
            documentChangedOnDisk = false
            documentSnapshot = nil
            selectedAsset = nil
            documentFailure = nil
            isLoadingDocuments = false
            isLoadingDocument = false
        }
    }

    /// Opens the originating specification before reusing checked discussion navigation.
    func openNotification(_ notification: AgentCompletionNotification) async {
        guard let conversations, let session = conversations.sessions[notification.draftID],
              session.saved.specificationId == notification.specificationID,
              specification(id: notification.specificationID) != nil else {
            alert = WorkbenchAlert(title: "Discussion unavailable", message: "Reopen the discussion's project to view this notification.")
            return
        }
        select(.specification(notification.specificationID))
        await documentListTask?.value
        guard selectedSpecification?.id == notification.specificationID else { return }
        conversations.selectDiscussion(specificationID: notification.specificationID, draftID: session.id)
        if session.saved.scope == .inline, selectedSpecification?.available == true {
            await openInlineDiscussion(session)
        } else {
            isChatVisible = true
        }
        guard selectedSpecification?.id == notification.specificationID else { return }
        conversations.clearNotifications(for: session.id)
    }

    func selectDocument(path: String?) {
        guard let specification = selectedSpecification else { return }
        if let path {
            selection = .document(specificationID: specification.id, relativePath: path)
            expandedSpecificationIDs.insert(specification.id)
        }
        dismissDiscussionPresentation()
        guard selectedDocumentPath != path else { return }
        selectedDocumentPath = path
        documentChangedOnDisk = false
        documentSnapshot = nil
        selectedAsset = nil
        documentFailure = nil
        clearRequestedOutline()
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
        if selectedDocument?.kind == .sourceText, mode == .read { return }
        if readerMode != mode { focusedDiscussionGeometry = nil }
        readerMode = mode
        guard let specification = selectedSpecification, let selectedDocumentPath else { return }
        readerModeByDocument[DocumentKey(
            specificationID: specification.id,
            relativePath: selectedDocumentPath
        )] = mode
    }

    /// Magnification changes presentation only; source offsets and document revisions remain unchanged.
    func setReaderZoom(_ value: CGFloat) {
        guard value.isFinite else { return }
        readerZoom = min(4, max(0.5, value))
    }

    func readingPosition(for key: DocumentKey, mode: ReaderMode) -> CGPoint {
        readingPositions[ReaderPositionKey(document: key, mode: mode)] ?? .zero
    }

    func setReadingPosition(_ position: CGPoint, for key: DocumentKey, mode: ReaderMode) {
        readingPositions[ReaderPositionKey(document: key, mode: mode)] = position
    }

    /// Loads retained discussion metadata only for the selected specification.
    func loadDiscussions(specificationID: String) async {
        guard selectedSpecification?.id == specificationID, let conversations else { return }
        await conversations.load(specificationID: specificationID)
        await conversations.loadDiscussionSummaries(specificationID: specificationID)
        await conversations.refreshInlineAnchors(specificationID: specificationID)
        objectWillChange.send()
    }

    /// Presents one retained thread without turning the document detail into a discussion list.
    func focusDiscussion(
        specificationID: String,
        draftID: String,
        geometry: RenderedDiscussionGeometry? = nil,
        refreshMessages: Bool = true
    ) {
        guard selectedSpecification?.id == specificationID,
              let conversations,
              let session = conversations.sessions[draftID],
              session.saved.specificationId == specificationID else { return }
        inlineDiscussionNavigationGeneration &+= 1
        conversations.selectDiscussion(specificationID: specificationID, draftID: draftID,
                                       refreshMessages: refreshMessages)
        focusedDiscussionID = draftID
        focusedDiscussionGeometry = geometry
    }

    /// Dismisses only the local inline presentation; the retained draft and thread remain available.
    func dismissFocusedDiscussion() {
        inlineDiscussionNavigationGeneration &+= 1
        inlineChatRailDiscussionID = nil
        focusedDiscussionID = nil
        focusedDiscussionGeometry = nil
    }

    /// Closes in-window discussion presentations before navigation while retaining their drafts and history.
    func dismissDiscussionPresentation() {
        isChatVisible = false
        dismissFocusedDiscussion()
    }

    func showAddProject() {
        addProjectFailure = nil
        isShowingAddProject = true
    }

    func showRenameSpecification(_ specification: SpecificationRow) {
        guard !isRenamingSpecification,
              !removingProjectIDs.contains(specification.projectId ?? "") else { return }
        renameSpecificationFailure = nil
        renameSpecificationDraft = RenameSpecificationDraft(specification: specification, title: specification.title)
    }

    func renameSpecification() async {
        guard let workbench, let draft = renameSpecificationDraft, !isRenamingSpecification else { return }
        isRenamingSpecification = true
        renameSpecificationFailure = nil
        defer { isRenamingSpecification = false }
        do {
            _ = try await workbench.renameSpecification(specificationId: draft.id, title: draft.title)
            invalidateCatalogRequests()
            await reloadCatalog()
            renameSpecificationDraft = nil
        } catch {
            renameSpecificationFailure = Self.describe(error)
        }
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
              !removingProjectIDs.contains(project.id), !repositories.isWorking else { return false }
        guard !isAddingProject, !isOpeningSpecification,
              renameProjectDraft?.project.id != project.id,
              rootSettingsDraft?.projectID != project.id,
              savingRootsProjectID != project.id,
              creatingSpecificationProjectID != project.id,
              !(isShowingCreation && creationDraft.projectID == project.id) else {
            alert = WorkbenchAlert(
                title: "Project is in use",
                message: "Finish or dismiss the project or specification form, then choose Close Project again."
            )
            return false
        }

        let specificationIDs = Set(currentProject.specifications.map(\.id))
        guard !conversations.hasActiveAgentRuns(specificationIDs: specificationIDs) else {
            alert = WorkbenchAlert(title: "Codex is still working", message: "Open this project's discussion and stop or finish its Codex turn before closing the project.")
            return false
        }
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
                title: "Project has unsaved work",
                message: "Return to the affected chat to save or cancel its correction, retry an unsaved draft, or confirm its pending message. Then choose Close Project again. Your input has been retained."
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
            alert = WorkbenchAlert(title: "Couldn’t remove project", error: error)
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
        let draft = addProjectDraft
        let operationID = UUID().uuidString
        addProjectOperationID = operationID
        defer { addProjectOperationID = nil }
        do {
            let result = try await workbench.perform(operationID: operationID) { id in
                try await workbench.addProject(operationId: id, path: draft.path, label: draft.label, trust: draft.trust)
            }
            invalidateCatalogRequests()
            await reloadCatalog()
            expandedProjectIDs.insert(result.projectId)
            select(.project(result.projectId))
            addProjectDraft = AddProjectDraft()
            isShowingAddProject = false
        } catch let error where Self.isCancellation(error) {
            // A cancelled scan is not a failure: the form and its input stay open, and the catalog is
            // reread because the core may have registered the project before it stopped.
            isAddingProject = false
            invalidateCatalogRequests()
            await reloadCatalog()
            return
        } catch {
            addProjectFailure = Self.describe(error)
        }
        isAddingProject = false
    }

    /// Cancels the project scan started by Add; the core settles it as cancelled and commits nothing further.
    func cancelAddProject() {
        guard let workbench, let addProjectOperationID else { return }
        requestCancellation(of: addProjectOperationID, workbench: workbench)
    }

    /// Delivers a user-initiated cancel; the cancelled request settles through its own call.
    private func requestCancellation(of operationID: String, workbench: Workbench) {
        workbench.requestCancellation(of: operationID) { [weak self] error in
            self?.alert = WorkbenchAlert(title: "Couldn’t cancel the operation", error: error)
        }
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
        } catch let error where Self.isCancellation(error) {
            return
        } catch {
            alert = WorkbenchAlert(title: "Couldn’t locate specification", error: error, context: path)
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
        } catch let error where Self.isCancellation(error) {
            return
        } catch {
            alert = WorkbenchAlert(title: "Couldn’t open specification", error: error, context: path)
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
        let operationID = UUID().uuidString
        saveRootsOperationID = operationID
        defer { saveRootsOperationID = nil }
        do {
            _ = try await workbench.perform(operationID: operationID) { id in
                try await workbench.setProjectRoots(
                    operationId: id,
                    projectId: draft.projectID,
                    roots: draft.roots
                )
            }
            invalidateCatalogRequests()
            await reloadCatalog()
            rootSettingsDraft = nil
        } catch let error where Self.isCancellation(error) {
            // A cancelled save is not a failure: the draft stays open and the catalog is reread to show
            // whatever the core committed before it stopped.
            isSavingRoots = false
            invalidateCatalogRequests()
            await reloadCatalog()
            return
        } catch {
            rootSettingsFailure = Self.describe(error)
        }
        isSavingRoots = false
    }

    /// Cancels the scan started by Save; the core settles it as cancelled and commits nothing further.
    func cancelSaveRootSettings() {
        guard let workbench, let saveRootsOperationID else { return }
        requestCancellation(of: saveRootsOperationID, workbench: workbench)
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
                title: "Configure specification locations",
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
        } catch let error where Self.isCancellation(error) {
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
        refreshProject(projectID: projectID)
    }

    /// Cancels observations of the old checkout before an explicit Rust Git operation. `membership` is what the
    /// core says the checkout contains.
    func beginRepositoryCheckout(membership: RepositoryMembership) {
        invalidateCatalogRequests()
        for projectID in membership.projectIds {
            refreshTasks[projectID]?.cancel()
            refreshTasks[projectID] = nil
            refreshGenerations[projectID, default: 0] &+= 1
        }
        if let specification = selectedSpecification, membership.specificationIds.contains(specification.id) {
            documentListTask?.cancel()
            documentTask?.cancel()
            documentListGeneration &+= 1
            documentGeneration &+= 1
        }
    }

    /// Reconciles every affected opened project, then adopts the checked-out reader source.
    func finishRepositoryCheckout(membership: RepositoryMembership) async {
        invalidateCatalogRequests()
        await reloadCatalog()
        for projectID in membership.projectIds {
            await startProjectRefresh(projectID: projectID)?.value
        }
        if let specification = selectedSpecification, membership.specificationIds.contains(specification.id) {
            await reconcileOpenDocuments(specificationID: specification.id)
            reloadOpenDocument()
        }
    }

    /// Manual refresh adopts this project's open document without changing selection.
    /// Keep this reader intent independent of scans that filesystem events can supersede.
    func refreshProject(projectID: String) {
        guard startProjectRefresh(projectID: projectID) != nil,
              selectedSpecification?.projectId == projectID else { return }
        reloadOpenDocument()
    }

    func requestOutline(_ entry: OutlineEntry) {
        guard documentSnapshot?.outline.contains(where: { $0.anchor == entry.anchor }) == true else {
            alert = WorkbenchAlert(
                title: "Outline location unavailable",
                message: "The selected heading no longer belongs to the active document."
            )
            return
        }
        dismissDiscussionPresentation()
        setReaderMode(.read)
        issueOutlineRequest(anchor: entry.anchor)
    }

    func openDocumentLink(relativePath: String, fragment: String?, generation: UInt64) {
        guard generation == documentGeneration else { return }
        guard documents.contains(where: { $0.relativePath == relativePath }) else {
            alert = WorkbenchAlert(
                title: "Linked document unavailable",
                message: "The linked path is not in this specification’s approved document inventory: \(relativePath)"
            )
            return
        }
        selectDocument(path: relativePath)
        if let fragment, !fragment.isEmpty {
            issueOutlineRequest(anchor: fragment)
        }
    }

    /// Resolves in the originating discussion, then reveals exact source or opens the saved editor.
    /// A navigation change during resolution cancels the pending reveal without disturbing drafts.
    func openMessageReference(specificationID: String, reference: String) async throws {
        guard let workbench, preferencesLoaded else { throw CancellationError() }
        let requestID = UUID()
        referenceNavigationID = requestID
        let generation = documentGeneration
        let target = try await workbench.resolveReference(specificationId: specificationID, reference: reference)
        try Task.checkCancellation()
        guard generation == documentGeneration, referenceNavigationID == requestID else { return }
        switch target {
        case let .specification(targetID, relativePath, revision, start, end):
            select(.specification(targetID))
            await documentListTask?.value
            try Task.checkCancellation()
            guard selectedSpecification?.id == targetID, referenceNavigationID == requestID else { return }
            guard documents.contains(where: { $0.relativePath == relativePath }) else {
                throw WorkbenchError.unavailable("The referenced document is no longer available.")
            }
            selectDocument(path: relativePath)
            if let snapshot = documentSnapshot, snapshot.revision != revision {
                loadDocument(specificationID: targetID, relativePath: relativePath)
            }
            setReaderMode(.source)
            sourceReveal = SourceRevealRequest(relativePath: relativePath, revision: revision, startUtf8: start, endUtf8: end)
            isChatVisible = false
        case let .openInEditor(path, line):
            try await ExternalEditor.open(fileURL: URL(fileURLWithPath: path), line: line,
                                          applicationPath: externalApplicationPath)
        case let .revealOnly(path):
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
        }
    }

    /// Asks the core whether `anchor` is a valid heading anchor and, if it is, publishes the request. A newer
    /// request, or a navigation that clears the requested outline, supersedes one still being validated.
    private func issueOutlineRequest(anchor: String) {
        outlineRequestID &+= 1
        let id = outlineRequestID
        Task {
            do {
                let validated = try await validateHeadingAnchor(anchor: anchor)
                guard id == outlineRequestID else { return }
                requestedOutline = OutlineRequest(id: id, anchor: validated)
            } catch let error where Self.isCancellation(error) {
                return
            } catch {
                guard id == outlineRequestID else { return }
                alert = WorkbenchAlert(
                    title: "Outline location unavailable",
                    message: "The document link contains an invalid heading location.")
            }
        }
    }

    /// Drops the requested outline and any request still being validated.
    private func clearRequestedOutline() {
        outlineRequestID &+= 1
        requestedOutline = nil
    }

    /// Serves one image of the displayed document to the renderer. The renderer names the revision it was
    /// rendered against; a different revision on disk fails the request, so the image shows as unavailable
    /// instead of silently differing from its text, and the existing changed-on-disk reload offer appears.
    func loadDocumentAsset(_ request: ReaderAssetRequest, generation: UInt64) async throws -> AssetData {
        guard generation == documentGeneration, let workbench else { throw CancellationError() }
        let asset = try await workbench.readAsset(
            specificationId: request.specificationID, relativePath: request.relativePath
        )
        guard generation == documentGeneration else { throw CancellationError() }
        guard asset.revision == request.revision else {
            documentChangedOnDisk = true
            throw ReaderAssetError.revisionChanged(expected: request.revision, actual: asset.revision)
        }
        return asset
    }

    private func refreshRegisteredProjects() async {
        guard let registeredProjects = catalog?.projects else { return }
        for project in registeredProjects {
            guard !Task.isCancelled else { return }
            let task = startProjectRefresh(projectID: project.id, failureTitle: "Project refresh failed")
            await task?.value
        }
    }

    /// Adopts a catalog snapshot for lookups and starts reading the sidebar's presentation of it from the core. The
    /// returned task ends when that presentation has been published or superseded.
    @discardableResult
    private func acceptCatalog(_ snapshot: CatalogSnapshot) -> Task<Void, Never> {
        searchTask?.cancel()
        catalogGeneration &+= 1
        isLoadingCatalog = false
        let isInitialCatalog = catalog == nil
        catalogFailure = nil
        catalog = snapshot
        if isInitialCatalog {
            expandedProjectIDs.formUnion(snapshot.projects.map(\.id))
            if selection == nil, let key = selectionPreferenceKey,
               let id = UserDefaults.standard.string(forKey: key),
               specification(id: id)?.available == true {
                select(.specification(id))
            }
        }
        let openedSpecificationIDs = Set(snapshot.projects
            .filter { !removingProjectIDs.contains($0.id) && !repositories.affectsProject(id: $0.id) }
            .flatMap(\.specifications).map(\.id)
            + snapshot.standaloneSpecs.filter { !repositories.affectsSpecification(id: $0.id) }.map(\.id))
        conversations?.resumeOpenedSpecifications(openedSpecificationIDs)
        if !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { visibleCatalog = nil }
        return scheduleCatalogView()
    }

    /// Separates catalog lifetimes so a pre-mutation scan/filter cannot restore
    /// a removed row, including after that same project identity is reopened.
    private func invalidateCatalogRequests() {
        catalogLifecycle &+= 1
        catalogGeneration &+= 1
        searchTask?.cancel()
        isLoadingCatalog = false
    }

    /// Reads the sidebar's catalog from the core: ordered by the saved sorts, searched by the query and projected
    /// to the specifications the sidebar shows. A search waits briefly for further typing. The previous
    /// presentation stays until the new one arrives, and a newer request supersedes an older one.
    @discardableResult
    private func scheduleCatalogView() -> Task<Void, Never> {
        searchTask?.cancel()
        catalogGeneration &+= 1
        let generation = catalogGeneration
        let query = query
        let isSearching = !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        guard let workbench else { return Task {} }
        let sort = catalogSort
        isLoadingCatalog = isSearching || visibleCatalog == nil
        let task = Task {
            do {
                if isSearching { try await Task.sleep(for: .milliseconds(100)) }
                let presentation = try await workbench.catalogView(sort: sort, query: query, visibility: .sidebar)
                guard generation == catalogGeneration, !Task.isCancelled else { return }
                visibleCatalog = presentation
                archivedSpecifications = presentation.archived
                catalogFailure = nil
                isLoadingCatalog = false
            } catch let error where Self.isCancellation(error) {
                return
            } catch {
                guard generation == catalogGeneration else { return }
                let message = Self.describe(error)
                catalogFailure = message
                isLoadingCatalog = false
                if visibleCatalog != nil {
                    alert = WorkbenchAlert(title: isSearching ? "Search failed" : "Projects could not be updated", message: message)
                }
            }
        }
        searchTask = task
        return task
    }

    /// Reconciles discovery without replacing the reader's captured bytes or its live draft.
    /// Only the displayed file's revision determines whether an explicit reload is offered.
    private func reconcileOpenDocuments(specificationID: String) async {
        guard let workbench, selectedSpecification?.id == specificationID else { return }
        guard selectedSpecification?.available == true else {
            loadDocuments(specificationID: specificationID)
            return
        }
        guard let path = selectedDocumentPath,
              let displayedRevision = documentSnapshot?.revision ?? selectedAsset?.revision else {
            loadDocuments(specificationID: specificationID)
            return
        }
        let generation = documentGeneration
        do {
            let inventory = try await workbench.documentInventory(specificationId: specificationID)
            let entries = inventory.entries
            guard generation == documentGeneration, selectedSpecification?.id == specificationID,
                  !Task.isCancelled else { return }
            documents = entries
            documentInventoryWarnings = inventory.warnings
            guard let entry = entries.first(where: { $0.relativePath == path }) else {
                loadDocuments(specificationID: specificationID)
                return
            }
            // The saved bytes' revision is read without rendering or loading images; the document is
            // read again only when the displayed revision differs and the person adopts the change.
            let revision: String
            switch entry.kind {
            case .markdown, .sourceText:
                revision = try await workbench.documentRevision(
                    specificationId: specificationID, relativePath: path)
            case .image:
                revision = try await workbench.readAsset(
                    specificationId: specificationID, relativePath: path).revision
            case .unsupported:
                return
            }
            guard generation == documentGeneration, !Task.isCancelled else { return }
            documentChangedOnDisk = revision != displayedRevision
        } catch let error where Self.isCancellation(error) {
            return
        } catch {
            guard generation == documentGeneration, !Task.isCancelled else { return }
            if case WorkbenchError.NotFound = error {
                reconcileMissingSource(specificationID: specificationID)
            } else {
                alert = WorkbenchAlert(title: "Document check failed", error: error)
            }
        }
    }

    /// Accepted proposals replace only affected reader content; unrelated reading state stays intact.
    func reloadAcceptedSource(specificationID: String, relativePaths: Set<String>) {
        guard selectedSpecification?.id == specificationID else { return }
        if let path = selectedDocumentPath, relativePaths.contains(path) {
            loadDocument(specificationID: specificationID, relativePath: path, clearsStaleSourceReveal: true)
        }
        Task { await self.loadDiscussions(specificationID: specificationID) }
    }

    /// Explicitly adopts current disk content, then discards any stale source-reveal request without altering its retained anchor evidence.
    func reloadOpenDocument() {
        guard let specification = selectedSpecification, let path = selectedDocumentPath else { return }
        loadDocument(specificationID: specification.id, relativePath: path, clearsStaleSourceReveal: true)
        Task { await self.loadDiscussions(specificationID: specification.id) }
    }

    private func loadDocuments(specificationID: String) {
        documentListTask?.cancel()
        documentTask?.cancel()
        documentListGeneration &+= 1
        documentGeneration &+= 1
        let generation = documentListGeneration
        documents = []
        documentInventoryWarnings = []
        selectedDocumentPath = selectedDocumentBySpecification[specificationID]
        documentChangedOnDisk = false
        documentSnapshot = nil
        selectedAsset = nil
        documentFailure = nil
        isLoadingDocuments = specification(id: specificationID)?.available == true
        isLoadingDocument = false
        guard isLoadingDocuments else { return }
        guard let workbench else { return }
        documentListTask = Task {
            do {
                let inventory = try await workbench.documentInventory(specificationId: specificationID)
                let entries = inventory.entries
                guard generation == documentListGeneration, !Task.isCancelled else { return }
                documents = entries
                documentInventoryWarnings = inventory.warnings
                isLoadingDocuments = false
                let preferred = selectedDocumentBySpecification[specificationID]
                if let preferred, entries.contains(where: { $0.relativePath == preferred }) {
                    selection = .document(specificationID: specificationID, relativePath: preferred)
                    activateDocument(specificationID: specificationID, relativePath: preferred)
                } else if let first = entries.first {
                    selectedDocumentPath = nil
                    selectDocument(path: first.relativePath)
                } else {
                    selectedDocumentPath = nil
                }
            } catch let error where Self.isCancellation(error) {
                return
            } catch {
                guard generation == documentListGeneration else { return }
                isLoadingDocuments = false
                if case WorkbenchError.NotFound = error {
                    documentFailure = nil
                    reconcileMissingSource(specificationID: specificationID)
                } else {
                    documentFailure = Self.describe(error)
                }
            }
        }
    }

    private func activateDocument(specificationID: String, relativePath: String) {
        guard selectedDocumentPath != relativePath || documentSnapshot == nil && selectedAsset == nil else {
            return
        }
        selectedDocumentPath = relativePath
        documentChangedOnDisk = false
        documentSnapshot = nil
        selectedAsset = nil
        documentFailure = nil
        clearRequestedOutline()
        selectedDocumentBySpecification[specificationID] = relativePath
        let key = DocumentKey(specificationID: specificationID, relativePath: relativePath)
        readerMode = readerModeByDocument[key] ?? .read
        loadDocument(specificationID: specificationID, relativePath: relativePath)
    }

    private func loadDocument(
        specificationID: String,
        relativePath: String,
        clearsStaleSourceReveal: Bool = false
    ) {
        documentTask?.cancel()
        documentLoadGeneration &+= 1
        let generation = documentLoadGeneration
        let retainsContent = documentSnapshot?.specificationId == specificationID
            && documentSnapshot?.relativePath == relativePath
        if !retainsContent {
            documentGeneration &+= 1
            documentSnapshot = nil
            selectedAsset = nil
        }
        announcedDuringLoad.removeAll()
        documentChangedOnDisk = false
        documentFailure = nil
        isLoadingDocument = true
        guard let workbench else { return }
        let entry = documents.first { $0.relativePath == relativePath }
        documentTask = Task {
            var adoptedCurrentDocument = false
            do {
                switch entry?.kind {
                case .image:
                    let asset = try await workbench.readAsset(
                        specificationId: specificationID,
                        relativePath: relativePath
                    )
                    guard generation == documentLoadGeneration, !Task.isCancelled else { return }
                    selectedAsset = asset
                    adoptedCurrentDocument = true
                case .markdown, .sourceText:
                    // Cancelling this task, when a newer load supersedes it, cancels the core operation.
                    let snapshot = try await workbench.perform { id in
                        try await workbench.readDocument(
                            operationId: id,
                            specificationId: specificationID,
                            relativePath: relativePath
                        )
                    }
                    guard generation == documentLoadGeneration, !Task.isCancelled else { return }
                    if retainsContent { documentGeneration &+= 1 }
                    documentSnapshot = snapshot
                    if entry?.kind == .sourceText { readerMode = .source }
                    adoptedCurrentDocument = true
                case .unsupported:
                    break
                case .none:
                    documentFailure = "The selected file is no longer in this specification’s document inventory."
                }
            } catch let error where Self.isCancellation(error) {
                return
            } catch {
                guard generation == documentLoadGeneration, !Task.isCancelled else { return }
                if case WorkbenchError.NotFound = error {
                    documentFailure = nil
                    reconcileMissingSource(specificationID: specificationID)
                } else {
                    documentFailure = Self.describe(error)
                }
            }
            if generation == documentLoadGeneration, !Task.isCancelled {
                if clearsStaleSourceReveal, adoptedCurrentDocument,
                   sourceReveal?.relativePath == relativePath {
                    sourceReveal = nil
                }
                isLoadingDocument = false
                compareAnnouncedRevisionAfterLoad()
            }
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
            } catch let error where Self.isCancellation(error) {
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
        failureTitle: String = "Refresh failed"
    ) -> Task<Void, Never>? {
        guard let workbench, project(id: projectID) != nil,
              !removingProjectIDs.contains(projectID),
              !repositories.affectsProject(id: projectID) else { return nil }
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
                // Cancelling this task, when a newer scan supersedes it, cancels the core operation.
                let snapshot = try await workbench.perform { id in
                    try await workbench.refreshProject(operationId: id, projectId: projectID)
                }
                guard refreshGenerations[projectID] == generation,
                      lifecycle == catalogLifecycle, !Task.isCancelled else { return }
                await acceptCatalog(snapshot).value
                // The sidebar read does not carry this task's cancellation; a checkout or newer refresh may have
                // superseded it meanwhile.
                guard refreshGenerations[projectID] == generation,
                      lifecycle == catalogLifecycle, !Task.isCancelled else { return }
                if let selectedSpecification,
                   selectedSpecification.projectId == projectID {
                    let specificationID = selectedSpecification.id
                    await reconcileOpenDocuments(specificationID: specificationID)
                }
            } catch let error where Self.isCancellation(error) {
                return
            } catch {
                guard refreshGenerations[projectID] == generation,
                      lifecycle == catalogLifecycle, !Task.isCancelled else { return }
                alert = WorkbenchAlert(title: failureTitle, error: error)
            }
        }
        refreshTasks[projectID] = task
        return task
    }

    private func refreshStandaloneSpecifications() async {
        guard let workbench else { return }
        let lifecycle = catalogLifecycle
        do {
            let snapshot = try await workbench.perform { id in
                try await workbench.refreshStandaloneSpecifications(operationId: id)
            }
            guard lifecycle == catalogLifecycle, !Task.isCancelled else { return }
            await acceptCatalog(snapshot).value
            guard lifecycle == catalogLifecycle, !Task.isCancelled else { return }
            if let specification = selectedSpecification, specification.projectId == nil {
                await reconcileOpenDocuments(specificationID: specification.id)
            }
        } catch let error where Self.isCancellation(error) {
            return
        } catch {
            alert = WorkbenchAlert(title: "Specification refresh failed", error: error)
        }
    }

    /// A removed source schedules catalog reconciliation; permission, encoding and storage errors stay visible.
    private func reconcileMissingSource(specificationID: String) {
        guard let specification = specification(id: specificationID) else { return }
        if let projectID = specification.projectId {
            startProjectRefresh(projectID: projectID)
        } else {
            Task { await refreshStandaloneSpecifications() }
        }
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
        WorkbenchErrorPresentation.describe(error)
    }

    /// A cancelled operation, from the core or from task cancellation, is never shown as a failure here.
    private static func isCancellation(_ error: Error) -> Bool {
        WorkbenchErrorPresentation.isCancellation(error)
    }
}
