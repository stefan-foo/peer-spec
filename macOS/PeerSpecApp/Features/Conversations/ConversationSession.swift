import Foundation
import SwiftUI

/// The explicit behavior chosen for the next composer submission; changing it never submits.
enum ComposerMode: String, CaseIterable, Identifiable {
    case note, discuss, proposeChanges
    var id: Self { self }
    init(_ stored: DiscussionComposerMode) {
        switch stored { case .comment: self = .note; case .ask: self = .discuss; case .agent: self = .proposeChanges }
    }
    var stored: DiscussionComposerMode {
        switch self { case .note: .comment; case .discuss: .ask; case .proposeChanges: .agent }
    }
    var label: String {
        switch self { case .note: "Comment"; case .discuss: "Ask"; case .proposeChanges: "Agent" }
    }
    var sendHelp: String {
        switch self {
        case .note: "Save a note without starting Codex"
        case .discuss: "Post your message and ask Codex to discuss it"
        case .proposeChanges: "Post your message and ask Codex to propose changes for review"
        }
    }
}

/// Main-actor composer identity shared by docked and detached views. Rust owns
/// persistence; this object retains unsaved input and serializes save acknowledgements.
@MainActor
final class ConversationSession: ObservableObject, Identifiable {
    /// Existing contexts retain their policy; a fresh context adopts the current policy.
    @Published private(set) var newerContainmentPolicy: ContainmentPolicyNotice?
    let id: String
    var openReference: @MainActor (String, String) async throws -> Void = { _, _ in
        throw WorkbenchError.unavailable("Reference navigation is unavailable.")
    }
    private let workbench: Workbench
    let editingActivity: EditingActivityPresentation
    let agent: AgentRunPresentation
    let followUps: ConversationFollowUps
    let agentSettings: AgentSettings
    let review: ProposalReviewSession
    let draftRefinement: DraftRefinement
    @Published private(set) var saved: Draft
    @Published var title: String { didSet { scheduleSave() } }
    @Published var body: String { didSet { if body != oldValue { draftRefinement.draftDidChange() }; scheduleSave() } }
    @Published private(set) var messages: [Message] = []
    @Published private(set) var conversation: Conversation?
    /// Messages beyond the version the person last read, as the core reports it for the discussion lists. The
    /// workspace sets it from each list it reads; it is false for an unposted discussion.
    @Published private(set) var isUnread = false
    @Published private(set) var anchor: DiscussionAnchor? { didSet { registerVisibleAnchorSources() } }
    @Published private(set) var isSaving = false
    @Published private(set) var isPosting = false
    @Published private(set) var isClosing = false
    @Published var failure: String?
    let transcriptPosition = ConversationTranscriptPosition()
    var visibleTranscriptMessageID: String? {
        get { transcriptPosition.messageID }
        set {
            if transcriptPosition.messageID != newValue { transcriptPosition.reveal(newValue) }
        }
    }
    @Published var showSource = false
    /// Autosaved per discussion; a changed selection also seeds new composers in this workspace.
    @Published var composerMode: ComposerMode {
        didSet {
            if composerMode != .discuss { showsAskModeWarning = false }
            if composerMode != oldValue { composerModeDidChange(composerMode) }
            scheduleSave()
        }
    }
    @Published var showsAskModeWarning = false
    @Published private(set) var isDequeuingForAsk = false

    var scheduledEditingJob: EditingJob? { editingActivity.sessionJob(conversationID: saved.conversationId) }
    /// Sequential work shares this chat's personal context; Single worker has a separate binding.
    var askConflictingEditingJob: EditingJob? {
        scheduledEditingJob.flatMap { $0.mode == .sequentialSessions ? $0 : nil }
    }
    var canDequeueForAsk: Bool {
        guard let job = askConflictingEditingJob else { return true }
        return !job.run.status.isActive && ([.queued, .needsResubmission].contains(job.state) || job.canResume)
    }
    var askModeWarning: String {
        canDequeueForAsk
            ? "Sending in Ask removes this chat's job from the editing queue. Use a new chat to ask while keeping this job scheduled."
            : "This chat is executing editing work or has changes to resolve. Stop its job and resolve any changes before using Ask, or use a new chat."
    }

    /// Selection changes only the next submission's behavior; scheduled work remains intact.
    func selectComposerMode(_ mode: ComposerMode) { composerMode = mode }

    /// An explicit Ask send withdraws waiting work before posting; dispatch races retain the draft.
    func confirmDequeueAndSendAsk() {
        guard composerMode == .discuss, !isDequeuingForAsk, canDequeueForAsk, let conversationID = saved.conversationId,
              let snapshot = editingActivity.snapshot else { return }
        isDequeuingForAsk = true
        Task {
            defer { isDequeuingForAsk = false }
            do {
                _ = try await workbench.dequeueEditingSession(conversationId: conversationID, revision: snapshot.revision)
                await editingActivity.refresh()
                guard scheduledEditingJob == nil else { throw WorkbenchError.conflict( "Editing work changed. Try sending in Ask again.") }
                showsAskModeWarning = false
                failure = nil
                isDequeuingForAsk = false
                activateComposerAction()
            } catch {
                failure = WorkbenchErrorPresentation.describe(error)
                await editingActivity.refresh()
            }
        }
    }

    var stoppedEditingJob: EditingJob? {
        guard composerMode == .proposeChanges else { return nil }
        return scheduledEditingJob.flatMap { $0.canResume ? $0 : nil }
    }

    /// The composer stops its originating queue job, including Single worker execution.
    func stopComposerRun() {
        if let job = composerEditingRun { editingActivity.stopSession(job) }
        else { agent.stop() }
    }
    private var composerEditingRun: EditingJob? {
        guard let job = scheduledEditingJob, job.run.status.isActive,
              composerMode != .discuss || job.mode != .singleWorker else { return nil }
        return job
    }
    var composerStopHelp: String {
        composerEditingRun != nil ? "Stop this session's job; continue within five seconds or skip it" : "Stop the active Codex turn"
    }
    var composerModeDidChange: @MainActor (ComposerMode) -> Void = { _ in }
    @Published private(set) var modelSelection: InlineChatDefaults? { didSet { scheduleSave() } }
    /// Nil follows app settings; explicit session approval is autosaved with composer choices.
    @Published private(set) var automaticallyApplyEdits: Bool? { didSet { scheduleSave() } }
    private var savedComposerPreferences: ComposerPreferences

    var modelID: String { currentModelSelection.model.modelId }
    var reasoningEffort: String { currentModelSelection.reasoningEffort }
    var selectedModel: AgentModel? { agentSettings.setup?.models.first { $0.id == modelID } }
    var supportedEfforts: [String] { selectedModel?.reasoningEfforts ?? [] }
    /// What the composer's pickers show: the discussion's own choice, else the Settings defaults. The core applies
    /// the same precedence, and the specification's worker override, and validates the result when it admits or
    /// dispatches a turn; `composerState` reports it.
    private var currentModelSelection: InlineChatDefaults {
        InlineChatDefaults(
            model: modelSelection?.model ?? .codex(agentSettings.modelID),
            reasoningEffort: modelSelection?.reasoningEffort ?? agentSettings.reasoningEffort
        )
    }
    private var composerPreferences: ComposerPreferences {
        ComposerPreferences(mode: composerMode.stored, model: modelSelection,
                            automaticallyApplyEdits: automaticallyApplyEdits)
    }

    var effectiveAutomaticEditApproval: Bool { automaticallyApplyEdits ?? agentSettings.automaticallyApplyEdits }
    var canChangeEditApproval: Bool {
        !isClosing && !isPosting && !isAdmittingAgentAction && !hasPendingAgentAction
    }

    /// Changes approval for future requests only; an admitted turn retains its captured authority.
    func selectEditApproval(_ approval: Bool) {
        guard canChangeEditApproval else { return }
        automaticallyApplyEdits = approval
    }

    func selectModel(_ id: String) {
        guard !isClosing, let model = agentSettings.setup?.models.first(where: { $0.id == id }) else { return }
        modelSelection = InlineChatDefaults(model: .codex(id), reasoningEffort:
            model.reasoningEfforts.contains(reasoningEffort) ? reasoningEffort : model.defaultReasoningEffort)
    }

    func selectReasoningEffort(_ effort: String) {
        guard !isClosing, supportedEfforts.contains(effort) else { return }
        modelSelection = InlineChatDefaults(model: .codex(modelID), reasoningEffort: effort)
    }
    @Published var editingMessage: Message?
    @Published var correctionText = ""
    @Published var isCorrecting = false
    @Published private(set) var isReattaching = false
    @Published private(set) var isRenamingConversationTitle = false
    @Published var renamedConversationTitle = ""
    @Published private(set) var pageAfter: Int64 = 0
    /// Whether the core reports messages after the shown page; the page size is the core's.
    @Published private(set) var hasNextPage = false
    /// The message the core currently lets a person correct, from the conversation snapshot read with the page.
    @Published private(set) var editableMessageID: String?
    /// The core's answer about this discussion's composer, read for the posted discussion or, before the first
    /// post, for its draft. Absent until the first read; the admission then decides.
    @Published private(set) var composerState: ComposerState?
    /// The composer choices `composerState` was read for, so a state read before a later choice was saved is
    /// never taken for the answer to the choices now shown.
    private var composerStateChoices: ComposerPreferences?
    /// Why the composer answer could not be read; shown instead of silently holding Send back.
    @Published private(set) var composerStateFailure: String?
    private var loadedMessageConversationID: String?
    private var loadedMessageVersion: Int64?
    private var loadedMessagePage: Int64?
    private var pendingMessageLoad: (id: UUID, conversationID: String, page: Int64, task: Task<Void, Never>)?
    @Published private(set) var refinementProposal: ProposalSummary?
    @Published private(set) var composerFocus: UUID?
    @Published private(set) var isAdmittingAgentAction = false
    @Published private(set) var mayDiscardPendingAgentAction = false
    private var saveTask: Task<Void, Never>?
    private var isDeleted = false
    private var submissionTask: Task<Void, Never>?
    /// Registers the running skill-mention validation with the core so closing can cancel it.
    private var skillValidationOperationID: String?
    private var correctionTask: Task<Void, Never>?
    private var reattachmentTask: Task<Bool, Never>?
    private var resolutionTask: Task<Void, Never>?
    @Published private(set) var isResolving = false
    /// The composer submission in progress: its behavior frozen at the click, and its core identity once the
    /// first call is made. Retained after an uncertain failure so a retry reuses the same identity.
    private var frozenSubmission: FrozenSubmission?
    /// A posted comment's explicit action (Continue conversation) that the core has not yet acknowledged.
    private var pendingAgentAction: PendingAgentAction?
    /// True once the pending action has been sent to the core, so a retry must not re-run the pre-send save.
    private var hasEnteredCoreAdmission = false
    @Published private var actionableComment: ActionableComment?
    /// Delivery evidence for the turn the last submission steered; the request identity is the submission's.
    @Published private(set) var steering: AgentSteering?
    @Published private(set) var steeringComment: Message?
    @Published private(set) var steeringFailure: String?
    @Published private(set) var steeringRequestID: String?
    private var steeringRunID: String?
    private lazy var steeringRefresh = CoalescedRefresh { [weak self] in await self?.refreshSteering() }
    private lazy var conversationRefresh = CoalescedRefresh { [weak self] in await self?.reconcileConversation() }
    private lazy var composerRefresh = CoalescedRefresh { [weak self] in await self?.refreshComposerState() }
    private lazy var anchorRefresh = CoalescedRefresh { [weak self] in _ = await self?.loadAnchor() }
    private var agentActionTask: Task<Void, Never>?
    private var pendingReattachment: (id: String, anchorVersion: Int64)?
    private var loadGeneration: UInt64 = 0
    /// The workspace owns deletion coordination so inline, docked and detached views share one request path.
    var deletionRequested: @MainActor () -> Void = {}
    var editorOpened: @MainActor () -> Void = {}
    var lastEditorClosed: @MainActor () -> Void = {}
    private(set) var visibleEditorCount = 0
    private var sourceViewIDs: Set<String> = []

    /// Each visible inline editor keeps its source independently of reader navigation and other windows.
    func retainAnchorSource(viewID: String) {
        guard !isDeleted, sourceViewIDs.insert(viewID).inserted else { return }
        registerAnchorSource(viewID: viewID)
    }

    /// Called by the owning editor's actual disappearance; repeated release callbacks are harmless.
    func releaseAnchorSource(viewID: String) {
        guard sourceViewIDs.contains(viewID) else { return }
        do {
            try workbench.setOpenDocumentsForView(viewId: viewID, documents: [])
            sourceViewIDs.remove(viewID)
        } catch {
            failure = "Discussion source tracking could not be released: \(WorkbenchErrorPresentation.describe(error))"
        }
    }

    private func registerVisibleAnchorSources() {
        for viewID in sourceViewIDs { registerAnchorSource(viewID: viewID) }
    }

    private func registerAnchorSource(viewID: String) {
        let documents: [OpenDocument]
        if let anchor, case let .attached(path, revision, _, _) = anchor.attachment {
            documents = [OpenDocument(specificationId: saved.specificationId, relativePath: path, revision: revision)]
        } else { documents = [] }
        do { try workbench.setOpenDocumentsForView(viewId: viewID, documents: documents) }
        catch { failure = "Discussion source tracking could not be updated: \(WorkbenchErrorPresentation.describe(error))" }
    }

    /// Shared presentations keep an empty composer alive until its last editor leaves.
    func editorAppeared() {
        visibleEditorCount += 1
        composerRefresh.request()
        editorOpened()
    }

    func editorDisappeared() {
        visibleEditorCount -= 1
        if visibleEditorCount == 0 { lastEditorClosed() }
    }

    var isEmptyUnpostedDraft: Bool {
        saved.conversationId == nil && body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    init(workbench: Workbench, draft: Draft, agentSettings: AgentSettings,
         sourceDidChange: @escaping @MainActor (String, Set<String>) -> Void = { _, _ in }) {
        self.workbench = workbench
        self.agentSettings = agentSettings
        editingActivity = agentSettings.editingActivity(for: draft.specificationId)
        followUps = ConversationFollowUps(workbench: workbench, changes: agentSettings.changes)
        agent = AgentRunPresentation(workbench: workbench, changes: agentSettings.changes)
        agent.editingActivity = editingActivity
        review = ProposalReviewSession(workbench: workbench, sourceDidChange: sourceDidChange,
                                      decisionDidFinish: { [weak agentSettings] specificationID in
            await agentSettings?.refreshEditingActivity(for: specificationID)
        })
        draftRefinement = DraftRefinement(workbench: workbench, specificationID: draft.specificationId)
        self.id = draft.id
        self.saved = draft
        self.title = draft.title
        self.body = draft.body
        self.composerMode = ComposerMode(draft.composerPreferences.mode)
        self.modelSelection = draft.composerPreferences.model
        self.automaticallyApplyEdits = draft.composerPreferences.automaticallyApplyEdits
        self.savedComposerPreferences = draft.composerPreferences
        agentSettings.changes.observe(owner: self, ChangeHandlers(
            document: { [weak self] specificationID, relativePath, _ in
                guard let self, !self.sourceViewIDs.isEmpty,
                      specificationID == self.saved.specificationId,
                      relativePath == self.anchor?.relativePath else { return }
                self.anchorRefresh.request()
            },
            conversation: { [weak self] conversationID in self?.conversationNoticeArrived(conversationID) },
            run: { [weak self] runID in self?.runNoticeArrived(runID) },
            steering: { [weak self] runID in self?.steeringNoticeArrived(runID) },
            editing: { [weak self] specificationID in self?.editingNoticeArrived(specificationID) },
            resync: { [weak self] in self?.resynchronize() }
        ))
        Task { await editingActivity.refresh() }
    }

    /// One acknowledged human comment that may explicitly trigger the next agent action.
    private struct ActionableComment {
        let conversationID: String
        let message: Message
        var messageID: String { message.id }
    }

    /// An immutable action-admission request retained until the core acknowledges its run identity. It acts on an
    /// already posted comment, so it has no draft to submit; the core resolves the provider choice from the
    /// discussion's saved composer model, else the Settings defaults.
    private struct PendingAgentAction {
        let runID: String
        let conversationID: String
        let expectedMessageVersion: Int64
        let triggerMessageID: String
        let intent: AgentActionIntent
        let refinementProposalID: String?
    }

    /// The behavior of one composer submission, captured when Send is chosen so a later change to the picker,
    /// the active run or the editing mode cannot alter a submission that may already have reached the core.
    private struct FrozenSubmission {
        /// What the core keys a retry on: the submission identity, the saved draft revision it submits and the
        /// digest of the exact submitted content. Nil until the first call to the core.
        struct Identity {
            let id: String
            let draftRevision: Int64
            let contentDigest: String
        }
        let mode: ComposerMode
        /// The live turn this submission steers; nil starts or queues a turn instead.
        let targetRunID: String?
        /// The discussion's explicit model and effort; nil leaves the core to apply its defaults.
        let choice: InlineChatDefaults?
        let refinementID: String?
        /// Nil uses an immediate submission; otherwise the same identity transfers the draft into follow-ups.
        let followUpMode: FollowUpMode?
        let allowsNewTurn: Bool
        var identity: Identity?

        var submitMode: SubmitMode {
            if targetRunID != nil { return .steer(allowNewTurn: allowsNewTurn) }
            switch mode {
            case .note: return .post
            case .discuss: return .ask
            case .proposeChanges: return .agent
            }
        }
    }

    var hasUnsavedInput: Bool {
        title != saved.title || body != saved.body || composerPreferences != savedComposerPreferences
    }
    var hasPendingAgentAction: Bool { pendingAgentAction != nil }
    var canRetirePendingAgentAction: Bool {
        pendingAgentAction != nil && mayDiscardPendingAgentAction && !isAdmittingAgentAction
    }
    var selectedComment: Message? { actionableComment?.message }
    var selectableComments: [Message] {
        var comments = messages.filter { $0.author.isLocalHuman }
        if let selectedComment, !comments.contains(where: { $0.id == selectedComment.id }) {
            comments.append(selectedComment)
        }
        return comments.sorted { $0.ordinal < $1.ordinal }
    }
    var usesSingleWorker: Bool { editingActivity.snapshot?.effectiveMode == .singleWorker }

    /// The core's composer answer, only while it describes the choices the composer shows now. A mode, model or
    /// effort picked a moment ago is saved first and the state re-read; until then the answer is unknown.
    private var currentComposerState: ComposerState? {
        guard let composerState, composerStateChoices == composerPreferences else { return nil }
        return composerState
    }
    /// An Agent submission would be queued rather than started.
    private var queuesEditingSession: Bool { currentComposerState?.nextSubmissionQueued == true }
    /// A new editing submission is refused until the pending mode change settles; Ask stays available.
    private var blocksNewEditingSubmission: Bool {
        if case .modeChangePending = currentComposerState?.sendUnavailable { return true }
        return false
    }
    var hasPendingMessageSubmission: Bool { frozenSubmission?.identity != nil }
    var composerModeLabel: String { composerModeLabel(for: composerMode) }
    /// "Submit work" names what the Agent mode does when the specification's worker takes the draft.
    func composerModeLabel(for mode: ComposerMode) -> String {
        mode == .proposeChanges && composerState?.editingAction == .submitWork ? "Submit work" : mode.label
    }
    private var composerIntent: AgentActionIntent {
        composerMode == .discuss ? .answer : .requestEdit
    }
    /// Send is the discussion's Stop: its own turn is running and the next message steers it instead of
    /// starting or queuing another admission.
    var hasComposerActiveRun: Bool {
        if composerEditingRun != nil { return true }
        return agent.hasActiveRun && !queuesEditingSession
            && !(composerMode == .proposeChanges && composerState?.editingAction == .submitWork)
    }

    /// The next Ask/Agent meets the discussion's own turn, as opposed to the specification worker.
    private var followsOwnTurn: Bool {
        composerMode != .note && agent.activeRun != nil && currentComposerState != nil
            && !queuesEditingSession
            && !(composerMode == .proposeChanges && currentComposerState?.editingAction == .submitWork)
    }
    var queuesFollowUp: Bool { frozenSubmission?.followUpMode != nil || followsOwnTurn }
    var canSteerComposerMessage: Bool {
        canSubmitComposerMessage && followsOwnTurn && agent.activeRun?.status == .running
    }
    var sendsFollowUpInsteadOfStop: Bool { queuesFollowUp && !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    /// Selection is local presentation state; choosing or posting a comment never invokes Codex.
    func selectComment(messageID: String) {
        guard !isClosing, let message = selectableComments.first(where: { $0.id == messageID }),
              let conversation else { return }
        actionableComment = ActionableComment(conversationID: conversation.id, message: message)
    }

    /// Validates the exact displayed row before freezing its action input.
    func canAct(on message: Message) -> Bool {
        !isClosing && message.author.isLocalHuman
            && messages.contains { $0.id == message.id && $0.version == message.version }
    }

    func canStartAgentAction(for message: Message) -> Bool {
        canAct(on: message) && canBeginAgentAction
    }

    private var canBeginAgentAction: Bool {
        !isClosing && pendingAgentAction == nil && !isAdmittingAgentAction
            && (!agent.hasActiveRun || queuesEditingSession) && !agent.isStarting
    }

    /// Follows the delivery of the comment a submission steered into a live turn. The request identity is the
    /// submission's, and `SteeringChanged` notices for the run drive each re-read; nothing polls.
    private func followSteering(requestID: String, runID: String, comment: Message?) {
        steeringRequestID = requestID
        steeringRunID = runID
        steeringComment = comment
        steeringFailure = nil
        steering = nil
        steeringRefresh.request()
    }

    /// Checks the retained request without sending the comment again or starting a new turn.
    func reconcileSteering() {
        guard steeringRequestID != nil, !isClosing else { return }
        steeringRefresh.request()
    }

    private func steeringNoticeArrived(_ runID: String) {
        guard runID == steeringRunID, !isClosing else { return }
        steeringRefresh.request()
    }

    /// Reads the retained receipt. A failed read is shown and leaves later notices, and the Check control,
    /// able to read again; it never ends the observation of the request.
    private func refreshSteering() async {
        guard let requestID = steeringRequestID, !isClosing else { return }
        do {
            let current = try await workbench.agentSteering(requestId: requestID)
            guard steeringRequestID == requestID else { return }
            guard let current else {
                steeringFailure = "No steering receipt is available. The comment has not been resent."
                return
            }
            steering = current
            steeringFailure = nil
            switch current.status {
            case .delivered, .rejected:
                steeringRequestID = nil
                steeringRunID = nil
            case .uncertain, .queued, .sending:
                break
            }
        } catch {
            guard steeringRequestID == requestID, !WorkbenchErrorPresentation.isCancellation(error) else { return }
            steeringFailure = "Steering status is unavailable: \(WorkbenchErrorPresentation.describe(error))"
        }
    }

    /// A visible discussion follows other actors' changes: new messages reload the transcript, and resolution,
    /// title or read-state changes update the shown conversation. Hidden sessions load when they are opened.
    private func conversationNoticeArrived(_ conversationID: String) {
        guard conversationID == saved.conversationId, visibleEditorCount > 0, !isClosing, !isDeleted else { return }
        conversationRefresh.request()
        composerRefresh.request()
    }

    /// A turn of this discussion starting or ending changes which message may still be corrected and whether the
    /// next send steers it, so both answers are read again.
    private func runNoticeArrived(_ runID: String) {
        guard agent.runs.contains(where: { $0.runId == runID }), visibleEditorCount > 0, !isClosing, !isDeleted else { return }
        conversationRefresh.request()
        composerRefresh.request()
    }

    /// The specification's editing mode, queue or options changed, which the composer's answer includes.
    private func editingNoticeArrived(_ specificationID: String) {
        guard specificationID == saved.specificationId, visibleEditorCount > 0, !isClosing, !isDeleted else { return }
        composerRefresh.request()
    }

    /// Re-reads the composer answer after a change outside this session that it depends on, such as saved
    /// provider settings or discovered models.
    func composerInputsDidChange() {
        guard !isClosing, !isDeleted else { return }
        composerRefresh.request()
    }

    private func reconcileConversation() async {
        guard visibleEditorCount > 0, !isClosing, !isDeleted, !isPosting,
              let conversationID = saved.conversationId else { return }
        do {
            let snapshot = try await workbench.conversationSnapshot(conversationId: conversationID)
            guard !isDeleted, !isPosting, let shown = conversation else { return }
            newerContainmentPolicy = snapshot.newerContainmentPolicy
            editableMessageID = snapshot.editableMessageId
            let current = snapshot.conversation
            guard shown != current else { return }
            if current.messageVersion > shown.messageVersion {
                await loadMessages(after: pageAfter)
            } else {
                applyResolutionReceipt(current)
            }
        } catch {
            guard !isDeleted, !WorkbenchErrorPresentation.isCancellation(error) else { return }
            failure = "Discussion could not refresh: \(WorkbenchErrorPresentation.describe(error))"
        }
    }

    /// Reads the core's composer answer for this discussion, or for its draft until the first post: the
    /// persisted mode and choices, the specification's editing state and the cached provider discovery. It starts
    /// no provider process. The answer is read for the choices already saved, so `currentComposerState` can tell
    /// when it is outdated.
    func refreshComposerState() async {
        guard !isDeleted, !isClosing else { return }
        let conversationID = saved.conversationId
        let draftID = id
        let choices = savedComposerPreferences
        do {
            let state: ComposerState
            if let conversationID {
                state = try await workbench.composerState(conversationId: conversationID)
            } else {
                state = try await workbench.composerStateForDraft(draftId: draftID)
            }
            guard !isDeleted, saved.conversationId == conversationID else { return }
            composerState = state
            composerStateChoices = choices
            composerStateFailure = nil
        } catch {
            guard !isDeleted, saved.conversationId == conversationID,
                  !WorkbenchErrorPresentation.isCancellation(error) else { return }
            composerState = nil
            composerStateFailure = "Send availability could not be read: \(WorkbenchErrorPresentation.describe(error))"
        }
    }

    /// Notices were missed, so the receipt and the discussion may both have changed.
    private func resynchronize() {
        if !sourceViewIDs.isEmpty { anchorRefresh.request() }
        steeringRefresh.request()
        conversationRefresh.request()
        composerRefresh.request()
    }

    var hasActionableComment: Bool { actionableComment != nil }
    var canRequestDeletion: Bool { !isClosing && !agent.hasActiveRun }
    var actionableCommentID: String? { actionableComment?.messageID }
    var canSend: Bool {
        !isPosting && !isClosing && !isDequeuingForAsk
            && !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    var showsResumeAction: Bool {
        composerMode != .note && actionableComment != nil
            && !(composerMode == .proposeChanges && composerState?.editingAction == .submitWork)
            && body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    var canResumeAgentAction: Bool {
        if stoppedEditingJob != nil { return !isClosing && !editingActivity.isSaving }
        if isDequeuingForAsk || (composerMode == .discuss && askConflictingEditingJob != nil && !canDequeueForAsk) { return false }
        guard showsResumeAction, let target = actionableComment,
              conversation?.id == target.conversationID,
              frozenSubmission == nil, steeringRequestID == nil else { return false }
        // This target was read independently of the visible transcript page. Row actions
        // still require visible exact versions; paging must not disable the composer target.
        return canBeginAgentAction && target.message.author.isLocalHuman && canSendAsAdvised
    }
    var canSubmitComposerMessage: Bool {
        canSubmitComposerMessage(mode: frozenSubmission?.mode ?? composerMode)
    }
    private func canSubmitComposerMessage(mode: ComposerMode) -> Bool {
        guard canSend else { return false }
        if frozenSubmission?.identity != nil { return !isAdmittingAgentAction && !agent.isStarting }
        if mode == .note { return true }
        if mode == .discuss && askConflictingEditingJob != nil && !canDequeueForAsk { return false }
        if mode == .proposeChanges && editingActivity.snapshot == nil { return false }
        guard pendingAgentAction == nil, !isAdmittingAgentAction, !agent.isStarting,
              steeringRequestID == nil else { return false }
        if frozenSubmission?.targetRunID != nil { return true }
        // Whether an Agent submission steers the running turn or is queued is the core's answer for the choices
        // shown; until it is read again after a choice, sending would steer a turn it should have queued behind.
        if mode == .proposeChanges, agent.hasActiveRun, currentComposerState == nil { return false }
        if followsOwnTurn { return true }
        if hasComposerActiveRun { return agent.activeRun?.status == .running }
        return canSendAsAdvised
    }

    /// Whether nothing this object does and nothing the core advises holds a send back. The admission validates
    /// the provider choice and the editing state again, so this is advice that avoids a refused send. The core
    /// answers for an unposted discussion through its draft, so the same notices apply before the first post.
    /// While no answer matches the choices shown (a choice was just made, so the answer is being read again), a
    /// posted discussion waits for it; an unposted one may still send, because the first post is also the
    /// admission, which refuses what the core would have advised against.
    private var canSendAsAdvised: Bool {
        guard agentSettings.sendBlockedReason == nil else { return false }
        return currentComposerState.map { $0.sendUnavailable == nil } ?? (saved.conversationId == nil)
    }

    /// Required decisions stay visible beside a nonempty draft or an explicitly selected posted input.
    var composerSendUnavailableReason: String? {
        if composerMode == .discuss, askConflictingEditingJob != nil { return askModeWarning }
        guard composerMode != .note, !hasComposerActiveRun, canSend || showsResumeAction,
              !isPosting, !isClosing, !hasPendingAgentAction else { return nil }
        if let reason = agentSettings.sendBlockedReason { return reason }
        if composerMode == .proposeChanges, editingActivity.snapshot == nil {
            return editingActivity.failure ?? "Loading editing settings…"
        }
        guard let state = currentComposerState else { return composerStateFailure }
        return state.sendUnavailable?.blockingMessage
    }

    var composerSendHelp: String {
        if let reason = composerSendUnavailableReason { return reason }
        if composerMode == .proposeChanges, blocksNewEditingSubmission {
            return "New edits are paused until existing work finishes or is resolved. Ask remains available."
        }
        if composerMode == .proposeChanges, let state = currentComposerState, state.nextSubmissionQueued {
            return state.waitingJobId != nil
                ? "Update this queued chat without changing its position"
                : state.editingAction == .submitWork ? "Queue this chat for the specification's worker" : "Queue this chat for editing"
        }
        if showsResumeAction {
            return composerMode == .discuss
                ? "Ask Codex about the selected comment"
                : "Ask Codex to propose changes from the selected comment"
        }
        if queuesFollowUp {
            return "Queue for the next turn (Enter); Command–Enter steers the current turn now"
        }
        return composerMode.sendHelp
    }
    /// Presents the core's typed author without inferring authorship from message content or timing.
    static func actorLabel(_ author: MessageActor) -> String {
        switch author {
        case .localHuman:
            "You"
        case let .provider(provider, _):
            provider.prefix(1).uppercased() + String(provider.dropFirst())
        }
    }

    /// Presents persisted UTC message evidence in the user's locale without changing ordering authority.
    static func messageTimestamp(_ recordedAt: String) -> (display: String, detail: String) {
        guard let date = messageTimestampParser.date(from: recordedAt) else {
            return (recordedAt, recordedAt)
        }
        return (messageTimeFormatter.string(from: date), messageTimestampFormatter.string(from: date))
    }

    private static let messageTimestampParser: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter
    }()

    private static let messageTimeFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.dateStyle = .none
        formatter.timeStyle = .short
        return formatter
    }()

    private static let messageTimestampFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.dateStyle = .medium
        formatter.timeStyle = .long
        return formatter
    }()

    func retrySave() { scheduleSave() }

    /// Prepares an explicit refinement in the shared composer without changing its text or submitting.
    func refine(_ proposal: ProposalSummary) {
        guard !isClosing, proposal.conversationId == saved.conversationId else { return }
        refinementProposal = proposal
        composerMode = .proposeChanges
        composerFocus = UUID()
    }

    /// Requests native input focus without changing draft contents or submitting.
    func prepareWorkerRequest(from message: Message) {
        guard !isClosing, !isPosting, !hasPendingAgentAction, body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        body = "Propose changes based on this posted discussion input:\n\n\(message.body)"
        composerMode = .proposeChanges
        composerFocus = UUID()
    }

    func focusComposer() {
        guard !isClosing else { return }
        composerFocus = UUID()
    }

    /// Sends a failed, source-anchored Mermaid render to the selected agent for a reviewed edit.
    /// The normal submission path retains its receipt and retry identity if admission is uncertain.
    func requestDiagramRepair(error: String, model: InlineChatDefaults) -> Bool {
        guard saved.scope == .inline, saved.conversationId == nil,
              body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              agentSettings.sendBlockedReason == nil else { return false }
        title = "Fix Mermaid diagram"
        body = "Fix the anchored Mermaid diagram so it renders. Preserve its intended meaning and propose the smallest source change for review. The renderer reported this error:\n\n\(error)"
        modelSelection = model
        composerMode = .proposeChanges
        guard canSubmitComposerMessage else { return false }
        submitComposerMessage()
        return true
    }

    func cancelRefinement() {
        guard !isClosing else { return }
        refinementProposal = nil
    }

    /// Starts an explicit durable rename; draft text is never interpreted as a conversation rename.
    func beginRenamingConversationTitle() {
        guard !isClosing, !isPosting, let conversation else { return }
        renamedConversationTitle = conversation.title
        isRenamingConversationTitle = true
    }

    func cancelRenamingConversationTitle() {
        isRenamingConversationTitle = false
        renamedConversationTitle = ""
    }

    /// Keeps an explicit human name authoritative over later provider thread metadata.
    func renameConversationTitle() {
        guard !isClosing, !isPosting, let conversation else { return }
        let expectedTitle = conversation.title
        let requestedTitle = renamedConversationTitle
        Task {
            do {
                let renamed = try await workbench.renameConversation(
                    conversationId: conversation.id,
                    expectedTitle: expectedTitle,
                    title: requestedTitle
                )
                applyConversation(renamed)
                cancelRenamingConversationTitle()
                failure = nil
            } catch {
                failure = "Discussion title was not renamed: \(WorkbenchErrorPresentation.describe(error))"
            }
        }
    }

    /// The application awaits this before termination; no pending debounce or
    /// submission acknowledgement is abandoned while the window is closing.
    func prepareToClose() async -> Bool {
        isClosing = true
        await draftRefinement.finishClosing()
        cancelSkillValidation()
        agent.beginClosingQuestions()
        review.beginClosing()
        await review.prepareToClose()
        await followUps.prepareToClose()
        await submissionTask?.value
        await correctionTask?.value
        await resolutionTask?.value
        _ = await reattachmentTask?.value
        await saveTask?.value
        await persistInput()
        let questionsSaved = await agent.flushQuestionDrafts()
        await agentActionTask?.value
        return questionsSaved && !hasUnsavedInput && frozenSubmission?.identity == nil && !hasPendingAgentAction
            && (editingMessage == nil || editingMessage?.body == correctionText)
    }

    /// Cancels the running skill-mention validation; it settles as cancelled and the closing session ignores it.
    private func cancelSkillValidation() {
        guard let operationID = skillValidationOperationID else { return }
        workbench.requestCancellation(of: operationID) { [weak self] error in
            self?.failure = "Skill selection validation could not be cancelled: \(WorkbenchErrorPresentation.describe(error))"
        }
    }

    func beginClosing() { isClosing = true; draftRefinement.cancel(); cancelSkillValidation(); agent.beginClosingQuestions(); review.beginClosing() }
    func cancelClose() {
        guard !isDeleted else { return }
        isClosing = false
        agent.cancelClosingQuestions()
        review.cancelClose()
    }

    /// Permanently retires this editor after a confirmed deletion; late view callbacks cannot autosave it.
    func completeDeletion() {
        for viewID in sourceViewIDs { releaseAnchorSource(viewID: viewID) }
        isDeleted = true
        agentSettings.changes.stopObserving(owner: self)
        beginClosing()
        saveTask?.cancel()
        loadGeneration &+= 1
        failure = nil
    }

    /// Starts the shared workspace-owned deletion flow after preventing new local mutations.
    func requestDeletion() {
        guard canRequestDeletion else { return }
        deletionRequested()
    }

    private func scheduleSave() {
        guard !isDeleted, saveTask == nil, hasUnsavedInput, !isPosting else { return }
        isSaving = true
        saveTask = Task {
            try? await Task.sleep(for: .milliseconds(200))
            await persistInput()
            isSaving = false
            saveTask = nil
        }
    }

    private func persistInput() async {
        guard !isDeleted else { return }
        if modelSelection == nil, !modelID.isEmpty, !reasoningEffort.isEmpty {
            modelSelection = currentModelSelection
        }
        while !isDeleted && hasUnsavedInput {
            let capturedPreferences = composerPreferences
            if capturedPreferences != savedComposerPreferences {
                do {
                    try await workbench.saveComposerPreferences(draftId: id, preferences: capturedPreferences)
                    savedComposerPreferences = capturedPreferences
                    saved.composerPreferences = capturedPreferences
                    composerRefresh.request()
                    failure = nil
                } catch {
                    failure = "Discussion choices not saved: \(WorkbenchErrorPresentation.describe(error)). Your choices are retained."
                    return
                }
            }
            guard title != saved.title || body != saved.body else { continue }
            let capturedTitle = title
            let capturedBody = body
            let expectedRevision = saved.revision
            do {
                saved = try await workbench.saveDraft(
                    draftId: id, expectedRevision: expectedRevision,
                    title: capturedTitle, body: capturedBody
                )
                failure = nil
            } catch {
                let saveFailure = WorkbenchErrorPresentation.describe(error)
                do {
                    let current = try await workbench.readDraft(draftId: id)
                    if current.revision == expectedRevision + 1,
                       current.title == capturedTitle, current.body == capturedBody {
                        saved = current
                        failure = nil
                        continue
                    }
                    failure = "Draft not saved: \(saveFailure)"
                } catch {
                    failure = "Draft save could not be reconciled: \(WorkbenchErrorPresentation.describe(error)). Your input is retained."
                }
                return
            }
        }
    }

    /// Posts the draft as a Comment. The submission keeps its retry identity after an uncertain failure and
    /// leaves visible input unchanged until the core confirms the committed draft revision.
    func postComment() {
        guard canSend, frozenSubmission == nil || frozenSubmission?.mode == .note else { return }
        if frozenSubmission == nil { frozenSubmission = freezeSubmission(mode: .note) }
        postComposerMessage()
    }

    /// Freezes the selected behavior, steering target and model choice before anything is saved. An uncertain
    /// submission retains them and its identity, even if the picker or the active run changes later.
    func submitComposerMessage(steerNow: Bool = false) {
        guard canSubmitComposerMessage else { return }
        if steerNow, frozenSubmission == nil, followsOwnTurn, !canSteerComposerMessage { return }
        if composerMode == .discuss, askConflictingEditingJob != nil {
            showsAskModeWarning = true
            return
        }
        if frozenSubmission == nil { frozenSubmission = freezeSubmission(mode: composerMode, steerNow: steerNow) }
        postComposerMessage()
    }

    private func freezeSubmission(mode: ComposerMode, steerNow: Bool = false) -> FrozenSubmission {
        let duringTurn = mode != .note && followsOwnTurn
        let target = duringTurn && steerNow ? agent.activeRun?.runId : nil
        let followUpMode: FollowUpMode? = duringTurn && !steerNow ? (mode == .discuss ? .ask : .agent) : nil
        return FrozenSubmission(
            mode: mode,
            targetRunID: target,
            choice: mode == .note ? nil : modelSelection,
            refinementID: mode == .proposeChanges && target == nil && followUpMode == nil ? refinementProposal?.proposalId : nil,
            followUpMode: followUpMode,
            allowsNewTurn: steerNow,
            identity: nil
        )
    }

    /// An empty Ask or Agent composer acts on the selected posted comment without adding a message.
    func activateComposerAction() {
        if composerMode == .discuss, askConflictingEditingJob != nil {
            guard !isDequeuingForAsk, canSubmitComposerMessage || canResumeAgentAction else { return }
            showsAskModeWarning = true
            return
        }
        if let job = stoppedEditingJob {
            editingActivity.resumeSession(job)
            return
        }
        if showsResumeAction {
            guard canResumeAgentAction, let target = actionableComment else { return }
            requestAgentAction(intent: composerIntent, target: target)
        } else {
            submitComposerMessage()
        }
    }

    /// Prepares Rust-owned skill metadata in this draft's scope without starting a model turn.
    /// Cancelling the calling task cancels the core's discovery operation.
    func discoverSkills() async throws -> SkillCatalog {
        let specificationID = saved.specificationId
        return try await workbench.perform { id in
            try await workbench.discoverSkills(operationId: id, specificationId: specificationID)
        }
    }

    /// Orders discovered skills for a completion query with the core's ranking.
    func rankSkills(_ skills: [AgentSkill], _ query: String) async throws -> [AgentSkill] {
        try await workbench.rankSkills(skills: skills, query: query)
    }

    /// The core operations this composer's skill completion uses.
    var skillCompletion: SkillCompletionSource {
        SkillCompletionSource(discover: discoverSkills, rank: rankSkills)
    }

    /// A rewrite stays in this session and cannot post or change its normal agent/model choices.
    func refineDraft() {
        guard canSend else { return }
        draftRefinement.start(draft: body) { [weak self] refined in
            guard let self, !isClosing, !isPosting else { return }
            body = refined
        }
    }

    private func postComposerMessage() {
        draftRefinement.cancel()
        isPosting = true
        submissionTask = Task {
            defer {
                isPosting = false
                submissionTask = nil
                skillValidationOperationID = nil
                // Before the first call to the core there is no identity to retry. A failed save or skill check
                // must not freeze an invisible Agent choice when the user next chooses Ask.
                if frozenSubmission?.identity == nil { frozenSubmission = nil }
                scheduleSave()
            }
            await saveTask?.value
            let mentionedBody = body
            do {
                // The core's codec decides which selections are active; a damaged one is refused here.
                if !(try await workbench.decodeSkillMentions(body: mentionedBody)).isEmpty {
                    let operationID = UUID().uuidString
                    skillValidationOperationID = operationID
                    let specificationID = saved.specificationId
                    try await workbench.perform(operationID: operationID) { id in
                        try await workbench.validateSkillMentions(
                            operationId: id, specificationId: specificationID, body: mentionedBody
                        )
                    }
                }
            } catch {
                failure = "Skill selection could not be validated: \(WorkbenchErrorPresentation.describe(error)). Your draft is retained; select the skill again."
                return
            }
            guard !isClosing else { return }
            await persistInput()
            guard !hasUnsavedInput else { return }
            await submitFrozen()
        }
    }

    /// Sends the frozen submission to the core in one `submitAndAct` call and presents what it did.
    /// A draft that changed since this text was prepared is re-read and submitted once more under a new identity.
    private func submitFrozen() async {
        for attempt in 0..<2 {
            guard var frozen = frozenSubmission else { return }
            let identity = frozen.identity ?? FrozenSubmission.Identity(
                id: UUID().uuidString,
                draftRevision: saved.revision,
                contentDigest: SubmissionDigest.hex(body: saved.body, mode: frozen.submitMode, targetRun: frozen.targetRunID)
            )
            frozen.identity = identity
            frozenSubmission = frozen
            let request = SubmitRequest(
                draftId: id,
                draftRevision: identity.draftRevision,
                submissionId: identity.id,
                contentDigest: identity.contentDigest,
                mode: frozen.submitMode,
                targetRun: frozen.targetRunID,
                choice: frozen.choice.map { AgentChoice(model: $0.model, reasoningEffort: $0.reasoningEffort, integrations: nil) },
                refinementId: frozen.refinementID
            )
            do {
                if let mode = frozen.followUpMode {
                    let receipt = try await workbench.queueFollowUp(request: FollowUpRequest(
                        draftId: request.draftId, draftRevision: request.draftRevision,
                        submissionId: request.submissionId, contentDigest: request.contentDigest,
                        mode: mode, choice: request.choice))
                    switch receipt {
                    case .queued:
                        await adoptQueuedFollowUp()
                    case let .submitted(receipt):
                        await adopt(receipt, frozen: frozen)
                    }
                } else {
                    let receipt = try await workbench.submitAndAct(request: request)
                    await adopt(receipt, frozen: frozen)
                }
                return
            } catch {
                let resubmit = await handleSubmissionFailure(error, frozen: frozen, identity: identity)
                guard resubmit, attempt == 0 else { return }
            }
        }
    }

    /// A queued receipt transfers text without posting it. Keep its retry identity until the cleared draft is read.
    private func adoptQueuedFollowUp() async {
        do {
            let current = try await workbench.readDraft(draftId: id)
            saved = current
            title = current.title
            body = current.body
            frozenSubmission = nil
            failure = nil
            await followUps.load(conversationID: current.conversationId)
        } catch {
            failure = "Follow-up kept, but the draft could not be refreshed: \(WorkbenchErrorPresentation.describe(error)) Send again to refresh the same request."
        }
    }

    /// Takes the selected version back after the current draft's text. Saving and transfer use the same
    /// submission lifetime so closing waits, typing is disabled, and an uncertain acknowledgement is reconciled.
    func editFollowUp(_ followUp: FollowUp) {
        guard !isPosting, !isClosing, !hasPendingMessageSubmission, !followUps.isChanging,
              saved.conversationId == followUp.conversationId else { return }
        isPosting = true
        draftRefinement.cancel()
        submissionTask = Task {
            defer { isPosting = false; submissionTask = nil; scheduleSave() }
            await saveTask?.value
            await persistInput()
            guard !hasUnsavedInput, !isClosing else { return }
            let revision = saved.revision
            let expectedBody = saved.body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? followUp.body : saved.body + "\n\n" + followUp.body
            do {
                let current = try await workbench.editFollowUp(followUpId: followUp.id, expectedVersion: followUp.version,
                                                             draftId: id, expectedDraftRevision: revision)
                saved = current
                title = current.title
                body = current.body
                failure = nil
                composerFocus = UUID()
                await followUps.refresh()
            } catch {
                let reason = WorkbenchErrorPresentation.describe(error)
                if WorkbenchErrorPresentation.mayHaveTakenEffect(error) {
                    do {
                        let current = try await workbench.readDraft(draftId: id)
                        let retained = try await workbench.listFollowUps(conversationId: followUp.conversationId)
                        if current.revision == revision + 1, current.body == expectedBody,
                           !retained.followUps.contains(where: { $0.id == followUp.id }) {
                            saved = current
                            title = current.title
                            body = current.body
                            failure = nil
                            composerFocus = UUID()
                            await followUps.refresh()
                            return
                        }
                    } catch {
                        failure = "Follow-up edit could not be checked: \(WorkbenchErrorPresentation.describe(error)). Your draft is retained."
                        return
                    }
                }
                failure = "Follow-up could not be edited: \(reason). Your draft is retained."
                await followUps.refresh()
            }
        }
    }

    /// Adopts a Send now result without constructing a draft receipt: this operation consumed only a follow-up.
    func adoptFollowUpDelivery(_ delivery: FollowUpDelivery) async {
        guard delivery.conversationId == saved.conversationId else { return }
        await loadNewestMessages()
        switch delivery.action {
        case let .turnStarted(runID), let .startedNewTurn(runID, _):
            await agent.adopt(runID: runID)
        case let .steered(runID):
            do {
                let page = try await workbench.messagePageContaining(conversationId: delivery.conversationId,
                                                                    messageId: delivery.messageId)
                followSteering(requestID: delivery.submissionId, runID: runID,
                               comment: page.messages.first(where: { $0.id == delivery.messageId }))
            } catch {
                failure = "Follow-up sent, but its steering message could not be read: \(WorkbenchErrorPresentation.describe(error))"
                followSteering(requestID: delivery.submissionId, runID: runID, comment: nil)
            }
        case .queued, .replacedQueued:
            await editingActivity.refresh()
        case .none:
            break
        }
    }

    /// Up and Escape are scoped to an empty native editor, after skill completion handles the key.
    func editNewestFollowUpFromEmptyComposer() -> Bool {
        guard body.isEmpty, let followUp = followUps.snapshot?.followUps.last,
              !isPosting, !isClosing, !hasPendingMessageSubmission, !followUps.isChanging else { return false }
        editFollowUp(followUp)
        return true
    }

    func stopFromEmptyComposer() -> Bool {
        guard body.isEmpty, hasComposerActiveRun, !isClosing else { return false }
        stopComposerRun()
        return true
    }

    /// Shows why a submission did not complete and decides what the composer keeps. Returns true when the draft
    /// changed since the submitted revision and its current text should be submitted again.
    private func handleSubmissionFailure(_ error: Error, frozen: FrozenSubmission,
                                         identity: FrozenSubmission.Identity) async -> Bool {
        let reason = WorkbenchErrorPresentation.describe(error)
        if WorkbenchErrorPresentation.mayHaveTakenEffect(error) {
            if frozen.followUpMode != nil {
                // Queued receipts live in a separate core table. Repeating queueFollowUp with this exact
                // identity replays either kind of receipt; submissionReceipt alone cannot prove absence.
                failure = "Follow-up not confirmed: \(reason) Your draft is kept; send again to check the same request."
                return false
            }
            // The outcome is unknown: ask the core what it recorded before anything is sent again. No receipt
            // means nothing was posted. The identity stays, so a retry can only replay what was recorded.
            do {
                guard let receipt = try await workbench.submissionReceipt(submissionId: identity.id) else {
                    failure = "Message not confirmed: \(reason) Nothing was posted. Your draft is kept; send again to retry."
                    return false
                }
                guard receipt.draftId == id, receipt.draftRevision == identity.draftRevision else {
                    failure = "Message not confirmed: the recorded receipt belongs to another draft. Your draft is kept."
                    return false
                }
                await adopt(receipt, frozen: frozen)
            } catch {
                failure = "Message not confirmed: \(reason) Its outcome could not be checked: \(WorkbenchErrorPresentation.describe(error)) Your draft is kept; send again to check it."
            }
            return false
        }
        // A typed refusal rolled everything back: nothing was posted and no identity needs retrying.
        if let workbenchError = error as? WorkbenchError, case .Conflict = workbenchError {
            do {
                let current = try await workbench.readDraft(draftId: id)
                if current.revision != identity.draftRevision {
                    frozenSubmission?.identity = nil
                    saved = current
                    title = current.title
                    body = current.body
                    failure = nil
                    return !current.body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                }
            } catch {
                failure = "Message not sent: \(reason) The draft could not be re-read: \(WorkbenchErrorPresentation.describe(error)) Your draft is kept."
                frozenSubmission = nil
                return false
            }
        }
        frozenSubmission = nil
        if WorkbenchErrorPresentation.present(error).code == WorkbenchErrorPresentation.Code.steeringTargetEnded.rawValue {
            failure = reason
        } else {
            failure = "Message not sent: \(reason) Your draft is kept."
        }
        return false
    }

    /// Presents a committed submission: the cleared draft, the posted message and what the core did with it.
    private func adopt(_ receipt: SubmitReceipt, frozen: FrozenSubmission) async {
        do {
            let current = try await workbench.readDraft(draftId: id)
            saved = current
            title = current.title
            body = current.body
        } catch {
            // The submission is committed. Its identity stays, so the next Send replays this receipt.
            failure = "Message sent, but the draft could not be refreshed: \(WorkbenchErrorPresentation.describe(error)) Send again to refresh it."
            return
        }
        frozenSubmission = nil
        failure = nil
        switch receipt.action {
        case .none:
            await loadNewestMessages()
            await captureActionableComment(from: receipt)
        case let .turnStarted(runId), let .startedNewTurn(runId, _):
            // An explicit Steer now may start a new turn if its frozen target ended before admission.
            clearRefinement(frozen.refinementID)
            await agent.adopt(runID: runId)
            await loadNewestMessages()
        case let .steered(runId):
            await loadNewestMessages()
            let comment: Message?
            do {
                comment = try await submittedMessage(receipt)
            } catch {
                comment = nil
                failure = "Comment was sent, but it could not be shown beside its steering status: \(WorkbenchErrorPresentation.describe(error))"
            }
            followSteering(requestID: receipt.submissionId, runID: runId, comment: comment)
        case .queued, .replacedQueued:
            // The queued receipt is the editing activity's job for this chat: its position and Run now control.
            clearRefinement(frozen.refinementID)
            await loadNewestMessages()
            await editingActivity.refresh()
        }
    }

    private func clearRefinement(_ proposalID: String?) {
        if let proposalID, refinementProposal?.proposalId == proposalID { refinementProposal = nil }
    }

    /// Locates the receipt's exact message without assuming it is still the newest or on the visible page.
    private func submittedMessage(_ receipt: SubmitReceipt) async throws -> Message? {
        let page = try await workbench.messagePageContaining(
            conversationId: receipt.conversationId, messageId: receipt.messageId)
        return page.messages.first { $0.id == receipt.messageId }
    }

    /// Retries only the retained action identity. It cannot create another human message or recapture its target.
    func retryAgentAction() {
        guard let request = pendingAgentAction, !isAdmittingAgentAction, !agent.isStarting, !isClosing else { return }
        admitAgentAction(request)
    }

    /// Explicitly retires a request known not to have reached the core so a later click can capture newer state.
    /// This never mutates the retained request or repurposes its run UUID.
    func retirePendingAgentAction() {
        guard canRetirePendingAgentAction else { return }
        pendingAgentAction = nil
        mayDiscardPendingAgentAction = false
        hasEnteredCoreAdmission = false
        failure = nil
        agent.clearFailure()
    }

    /// Continues the conversation from the selected posted comment with an empty composer: there is no draft to
    /// submit, so the explicit action goes to the core by its own retained run identity.
    private func requestAgentAction(intent: AgentActionIntent, target: ActionableComment) {
        guard canResumeAgentAction,
              actionableComment?.messageID == target.messageID,
              actionableComment?.message.version == target.message.version,
              let displayedConversation = conversation,
              displayedConversation.id == target.conversationID else { return }
        let refinementProposalID: String?
        switch intent {
        case .answer, .prepareWorkerRequest:
            refinementProposalID = nil
        case .requestEdit:
            guard refinementProposal?.conversationId == nil
                || refinementProposal?.conversationId == target.conversationID else { return }
            refinementProposalID = refinementProposal?.proposalId
        }
        let request = PendingAgentAction(
            runID: UUID().uuidString,
            conversationID: target.conversationID,
            expectedMessageVersion: displayedConversation.messageVersion,
            triggerMessageID: target.messageID,
            intent: intent,
            refinementProposalID: refinementProposalID
        )
        pendingAgentAction = request
        mayDiscardPendingAgentAction = false
        hasEnteredCoreAdmission = false
        admitAgentAction(request)
    }

    private func admitAgentAction(_ request: PendingAgentAction) {
        guard !isAdmittingAgentAction else { return }
        isAdmittingAgentAction = true
        agentActionTask = Task {
            defer {
                isAdmittingAgentAction = false
                agentActionTask = nil
            }
            if !hasEnteredCoreAdmission {
                // The core resolves the provider choice from the saved composer model, so it must be saved first.
                await saveTask?.value
                await persistInput()
                guard !hasUnsavedInput else {
                    mayDiscardPendingAgentAction = true
                    return
                }
            }
            guard !isClosing else {
                if pendingAgentAction?.runID == request.runID, !hasEnteredCoreAdmission {
                    mayDiscardPendingAgentAction = true
                }
                return
            }
            hasEnteredCoreAdmission = true
            switch await agent.beginAction(
                conversationID: request.conversationID,
                runID: request.runID,
                expectedMessageVersion: request.expectedMessageVersion,
                triggerMessageID: request.triggerMessageID,
                intent: request.intent,
                refinementProposalID: request.refinementProposalID
            ) {
            case .admitted:
                guard pendingAgentAction?.runID == request.runID else { return }
                pendingAgentAction = nil
                mayDiscardPendingAgentAction = false
                hasEnteredCoreAdmission = false
                clearRefinement(request.refinementProposalID)
                failure = nil
            case let .refused(message):
                mayDiscardPendingAgentAction = true
                failure = "Agent action was refused: \(message). Retire it, then choose an action again."
            case let .uncertain(message):
                mayDiscardPendingAgentAction = false
                failure = "Agent action was not confirmed: \(message). Retry its retained identity to reconcile it."
            }
        }
    }

    /// Reveals a newly posted answer while keeping the user's explicit agent target unchanged.
    func refreshPostedAnswer(messageID: String) async {
        guard saved.conversationId != nil else { return }
        await loadMessages(.containing(messageID))
    }

    /// Reuses a loaded page for quick editor navigation, sharing an in-flight first load.
    func ensureMessagesLoaded(after: Int64) async {
        guard !isDeleted, let conversationID = saved.conversationId else { return }
        if loadedMessageConversationID == conversationID,
           loadedMessagePage == after,
           loadedMessageVersion == conversation?.messageVersion { return }
        if let pending = pendingMessageLoad,
           pending.conversationID == conversationID,
           pending.page == after {
            await pending.task.value
            return
        }
        let loadID = UUID()
        let task = Task { [weak self] in
            guard let self else { return }
            await self.loadMessages(after: after)
        }
        pendingMessageLoad = (loadID, conversationID, after, task)
        await task.value
        if pendingMessageLoad?.id == loadID {
            pendingMessageLoad = nil
        }
    }

    /// Shows the transcript page after the message with ordinal `after` (0 for the first page).
    func loadMessages(after: Int64) async {
        await loadMessages(.after(after))
    }

    /// Shows the page that holds the newest message, so posting never returns the transcript to its first page.
    func loadNewestMessages() async {
        await loadMessages(.newest)
    }

    /// The transcript page to show; the core owns page size and boundaries.
    private enum MessageWindow {
        case after(Int64)
        case newest
        case containing(String)
    }

    private nonisolated func readMessagePage(_ window: MessageWindow, conversationID: String) async throws -> MessagePage {
        switch window {
        case let .after(ordinal):
            try await workbench.messagePage(conversationId: conversationID, after: ordinal)
        case .newest:
            try await workbench.latestMessagePage(conversationId: conversationID)
        case let .containing(messageID):
            try await workbench.messagePageContaining(conversationId: conversationID, messageId: messageID)
        }
    }

    private func loadMessages(_ window: MessageWindow) async {
        guard !isDeleted else { return }
        await loadAnchor()
        guard !isDeleted, let conversationID = saved.conversationId else { return }
        loadGeneration &+= 1
        let generation = loadGeneration
        do {
            async let current = workbench.conversationSnapshot(conversationId: conversationID)
            async let page = readMessagePage(window, conversationID: conversationID)
            async let newestHuman = workbench.latestHumanMessage(conversationId: conversationID)
            let (snapshot, displayedPage, latestHuman) = try await (current, page, newestHuman)
            guard loadGeneration == generation else { return }
            newerContainmentPolicy = snapshot.newerContainmentPolicy
            let displayedConversation = snapshot.conversation
            let selected = actionableComment
            var refreshedSelection: Message?
            if let selected {
                refreshedSelection = displayedPage.messages.first(where: { $0.id == selected.messageID })
                    ?? (latestHuman?.id == selected.messageID ? latestHuman : nil)
                if refreshedSelection == nil {
                    do {
                        let selectedPage = try await workbench.messagePageContaining(
                            conversationId: conversationID, messageId: selected.messageID)
                        refreshedSelection = selectedPage.messages.first(where: { $0.id == selected.messageID })
                    } catch WorkbenchError.Unavailable {
                        // The selected message no longer exists; the failure below says so.
                    }
                }
            }
            guard loadGeneration == generation else { return }
            applyConversation(displayedConversation)
            editableMessageID = snapshot.editableMessageId
            if pageAfter != displayedPage.after { visibleTranscriptMessageID = displayedPage.messages.first?.id }
            messages = displayedPage.messages
            if let selected, actionableComment?.messageID == selected.messageID {
                actionableComment = refreshedSelection.map {
                    ActionableComment(conversationID: displayedConversation.id, message: $0)
                }
                if refreshedSelection == nil {
                    failure = "The selected comment is no longer available. Choose another posted comment."
                }
            } else if actionableComment == nil {
                actionableComment = latestHuman.map {
                    ActionableComment(conversationID: displayedConversation.id, message: $0)
                }
            }
            pageAfter = displayedPage.after
            hasNextPage = displayedPage.hasMore
            loadedMessageConversationID = conversationID
            loadedMessageVersion = displayedConversation.messageVersion
            loadedMessagePage = displayedPage.after
            await agent.load(conversationID: conversationID)
            await followUps.load(conversationID: conversationID)
            await review.load(conversationID: conversationID)
            await refreshComposerState()
        } catch {
            guard loadGeneration == generation else { return }
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Find reads posted pages without changing the visible transcript, composer or agent state.
    func messagePageForFind(after: Int64) async throws -> MessagePage? {
        guard !isDeleted, let conversationID = saved.conversationId else { return nil }
        return try await workbench.messagePage(conversationId: conversationID, after: after)
    }

    /// A version check brackets Find pagination so concurrent posting/correction cannot mix revisions.
    func messageVersionForFind() async throws -> Int64? {
        guard !isDeleted, let conversationID = saved.conversationId else { return nil }
        return try await workbench.readConversation(conversationId: conversationID).messageVersion
    }

    /// Refreshes title metadata after a provider turn without changing pending draft input.
    @discardableResult
    func refreshConversationTitle() async -> Conversation? {
        guard !isDeleted, let conversationID = saved.conversationId else { return nil }
        do {
            let updated = try await workbench.readConversation(conversationId: conversationID)
            guard !isDeleted else { return nil }
            applyConversation(updated)
            return updated
        } catch {
            guard !isDeleted else { return nil }
            failure = "Discussion title could not refresh: \(WorkbenchErrorPresentation.describe(error))"
            return nil
        }
    }

    @Published private(set) var isCopyingDiscussion = false

    /// Reads all posted pages from one core snapshot; the pasteboard is changed only after success.
    func copyDiscussion() {
        guard let conversationID = saved.conversationId, !isCopyingDiscussion else { return }
        isCopyingDiscussion = true
        Task {
            defer { isCopyingDiscussion = false }
            do {
                let markdown = try await workbench.exportDiscussion(conversationId: conversationID)
                NSPasteboard.general.clearContents()
                guard NSPasteboard.general.setString(markdown, forType: .string) else {
                    throw WorkbenchError.unavailable("The clipboard could not accept this discussion.")
                }
            } catch { failure = WorkbenchErrorPresentation.describe(error) }
        }
    }

    var conversationDidChange: @MainActor (Conversation) -> Void = { _ in }

    private func applyConversation(_ updated: Conversation) {
        conversation = updated
        conversationDidChange(updated)
        guard title == saved.title else { return }
        saved.title = updated.title
        title = updated.title
    }

    /// Shows the core's unread state for this discussion in every presentation that observes the session.
    func applyUnread(_ unread: Bool) {
        if isUnread != unread { isUnread = unread }
    }

    /// Shares a bulk resolution with docked, inline and detached editors without clearing drafts or newer state.
    func applyResolutionReceipt(_ updated: Conversation) {
        guard saved.conversationId == updated.id else { return }
        if let current = conversation {
            guard current.messageVersion <= updated.messageVersion,
                  current.resolutionVersion <= updated.resolutionVersion else { return }
            var receipt = updated
            receipt.readMessageVersion = max(current.readMessageVersion, updated.readMessageVersion)
            applyConversation(receipt)
        } else {
            applyConversation(updated)
        }
    }

    /// Applies a confirmed read receipt without hiding a newer message observed meanwhile.
    func applyReadReceipt(_ updated: Conversation) {
        guard let current = conversation, current.id == updated.id,
              current.messageVersion <= updated.messageVersion,
              current.readMessageVersion <= updated.readMessageVersion else { return }
        applyConversation(updated)
    }

    /// Makes one acknowledged human message eligible for an explicit later action. The receipt remains the
    /// trigger authority even if the retained transcript page does not contain this newest message yet.
    /// The later action captures the displayed conversation version at its click.
    private func captureActionableComment(from receipt: SubmitReceipt) async {
        guard let displayedConversation = conversation,
              displayedConversation.id == receipt.conversationId else {
            failure = "Comment was saved, but its displayed discussion state is unavailable for an agent action."
            return
        }
        do {
            guard let message = try await workbench.latestHumanMessage(conversationId: receipt.conversationId),
                  message.id == receipt.messageId else {
                failure = "Comment was saved. Select it in the transcript page to target an agent action."
                return
            }
            actionableComment = ActionableComment(conversationID: receipt.conversationId, message: message)
        } catch {
            failure = "Comment was saved, but its action selection could not be loaded: \(WorkbenchErrorPresentation.describe(error))"
        }
    }

    /// Refreshes retained inline evidence without changing the transcript; false leaves the failure visible.
    @discardableResult
    func loadAnchor() async -> Bool {
        guard !isDeleted else { return false }
        do {
            let updated = try await workbench.readDiscussionAnchor(draftId: id, currentPath: nil)
            guard !isDeleted else { return false }
            anchor = updated
            return true
        } catch {
            guard !isDeleted else { return false }
            failure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }

    /// Reattaches retained inline evidence to a newly selected, core-validated source range.
    /// A failed acknowledgement retains its request ID so an explicit retry cannot create a second history entry.
    func reattach(
        snapshot: DocumentSnapshot,
        range: NSRange,
        kind: DiscussionAnchorKind
    ) async -> Bool {
        guard !isClosing,
              !isReattaching,
              snapshot.specificationId == saved.specificationId,
              range.location != NSNotFound,
              range.length > 0,
              let conversationID = saved.conversationId,
              let anchor else { return false }
        isReattaching = true
        let request: (id: String, anchorVersion: Int64)
        if let pendingReattachment, pendingReattachment.anchorVersion == anchor.attachmentVersion {
            request = pendingReattachment
        } else {
            request = (UUID().uuidString, anchor.attachmentVersion)
            pendingReattachment = request
        }
        let task = Task { [workbench] in
            do {
                let updated = try await workbench.reattachDiscussion(
                    request: ReattachDiscussionRequest(
                        conversationId: conversationID,
                        requestId: request.id,
                        expectedAnchorVersion: request.anchorVersion,
                        relativePath: snapshot.relativePath,
                        expectedRevision: snapshot.revision,
                        startUtf16: UInt64(range.location),
                        endUtf16: UInt64(NSMaxRange(range)),
                        kind: kind
                    )
                )
                self.anchor = updated
                self.pendingReattachment = nil
                self.failure = nil
                return true
            } catch {
                self.failure = "Discussion reattachment not confirmed: \(WorkbenchErrorPresentation.describe(error))"
                return false
            }
        }
        reattachmentTask = task
        let reattached = await task.value
        reattachmentTask = nil
        isReattaching = false
        return reattached
    }

    /// Offers a direct correction for the message the core allows to be corrected, when it is on the shown page.
    /// Only this presentation's own transient work is checked here: a send or start still in flight, or closing.
    var editableMessage: Message? {
        guard !isClosing, !isPosting, !agent.isStarting, let editableMessageID else { return nil }
        return messages.first { $0.id == editableMessageID }
    }

    func edit(_ message: Message) {
        guard editableMessage?.id == message.id else { return }
        editingMessage = message
        correctionText = message.body
    }

    /// Opens the correction sheet only when the transcript action still names the latest editable human message.
    func edit(messageID: String) {
        guard let message = messages.first(where: { $0.id == messageID }) else { return }
        edit(message)
    }

    func saveCorrection() {
        guard let message = editingMessage, !isCorrecting, !isClosing else { return }
        isCorrecting = true
        let text = correctionText
        correctionTask = Task {
            defer { isCorrecting = false; correctionTask = nil }
            do {
                _ = try await workbench.correctMessage(messageId: message.id, expectedVersion: message.version, body: text)
                editingMessage = nil
                failure = nil
                await loadMessages(after: pageAfter)
            } catch { failure = WorkbenchErrorPresentation.describe(error) }
        }
    }

    func toggleResolution() {
        guard !isClosing, resolutionTask == nil, let observed = conversation else { return }
        isResolving = true
        resolutionTask = Task {
            defer { resolutionTask = nil; isResolving = false }
            do {
                let updated = try await workbench.setConversationResolved(
                    conversationId: observed.id,
                    messageVersion: observed.messageVersion,
                    resolutionVersion: observed.resolutionVersion,
                    resolved: !observed.resolved
                )
                applyConversation(updated)
                failure = nil
            } catch {
                failure = WorkbenchErrorPresentation.describe(error)
                await loadMessages(after: pageAfter)
            }
        }
    }

}

extension MessageActor {
    /// Whether a person wrote the message, the precondition of every message action.
    var isLocalHuman: Bool {
        if case .localHuman = self { return true }
        return false
    }
}

extension SendUnavailableReason {
    /// Sentence-case text for the core's typed reason. Each reason is the admission's own refusal in advance and
    /// names what resolves it; a model list the core has not cached is no reason (the admission discovers its own).
    var blockingMessage: String {
        switch self {
        case .providerNotConfigured:
            "Codex is not set up. Configure it in Settings before sending."
        case let .providerUnavailable(detail):
            "Codex is unavailable: \(detail)"
        case .modelMissing:
            "Choose a model before sending."
        case .modelNotAdvertised:
            "This chat's saved model is unavailable. Choose another model or refresh models."
        case .effortUnsupported:
            "Choose a supported reasoning effort for this model."
        case let .modeChangePending(selectedMode):
            "Switching to \(selectedMode.label). Finish or resolve existing requests in Activity before sending edits. Ask remains available."
        }
    }
}
