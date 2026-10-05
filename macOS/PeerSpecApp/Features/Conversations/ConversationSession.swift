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
    let id: String
    var openReference: @MainActor (String, String) async throws -> Void = { _, _ in
        throw WorkbenchError.unavailable("Reference navigation is unavailable.")
    }
    private let workbench: Workbench
    let editingActivity: EditingActivityPresentation
    let agent: AgentRunPresentation
    let agentSettings: AgentSettings
    let review: ProposalReviewSession
    let draftRefinement: DraftRefinement
    @Published private(set) var saved: Draft
    @Published var title: String { didSet { scheduleSave() } }
    @Published var body: String { didSet { if body != oldValue { draftRefinement.draftDidChange() }; scheduleSave() } }
    @Published private(set) var messages: [Message] = []
    @Published private(set) var conversation: Conversation?
    @Published private(set) var anchor: DiscussionAnchor?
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
            if composerMode != oldValue { composerModeDidChange(composerMode) }
            scheduleSave()
        }
    }
    var composerModeDidChange: @MainActor (ComposerMode) -> Void = { _ in }
    @Published private(set) var modelSelection: InlineChatDefaults? { didSet { scheduleSave() } }
    /// Nil follows app settings; explicit session approval is autosaved with composer choices.
    @Published private(set) var automaticallyApplyEdits: Bool? { didSet { scheduleSave() } }
    private var savedComposerPreferences: ComposerPreferences

    var modelID: String { currentModelSelection.model }
    var reasoningEffort: String { currentModelSelection.reasoningEffort }
    var selectedModel: AgentModel? { agentSettings.setup?.models.first { $0.id == modelID } }
    var supportedEfforts: [String] { selectedModel?.reasoningEfforts ?? [] }
    private var currentModelSelection: InlineChatDefaults { providerSelection(forWorker: isWorkerSubmission) }

    /// An explicit discussion choice wins; worker overrides are considered only for worker submission.
    private func providerSelection(forWorker: Bool) -> InlineChatDefaults {
        let options = forWorker ? editingActivity.snapshot?.options : nil
        return InlineChatDefaults(
            model: modelSelection?.model ?? options?.workerModel ?? agentSettings.modelID,
            reasoningEffort: modelSelection?.reasoningEffort ?? options?.workerReasoning ?? agentSettings.reasoningEffort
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
        modelSelection = InlineChatDefaults(model: id, reasoningEffort:
            model.reasoningEfforts.contains(reasoningEffort) ? reasoningEffort : model.defaultReasoningEffort)
    }

    func selectReasoningEffort(_ effort: String) {
        guard !isClosing, supportedEfforts.contains(effort) else { return }
        modelSelection = InlineChatDefaults(model: modelID, reasoningEffort: effort)
    }
    @Published var editingMessage: Message?
    @Published var correctionText = ""
    @Published var isCorrecting = false
    @Published private(set) var isReattaching = false
    @Published private(set) var isRenamingConversationTitle = false
    @Published var renamedConversationTitle = ""
    @Published private(set) var pageAfter: Int64 = 0
    @Published private(set) var hasNextPage = false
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
    private var pendingSubmission: (id: String, revision: Int64)?
    private var pendingAgentAction: PendingAgentAction?
    private var pendingComposerMode: ComposerMode?
    private var pendingComposerIntent: AgentActionIntent?
    private var pendingComposerUsesWorker = false
    private var pendingComposerModel: InlineChatDefaults?
    private var pendingComposerReceipt: Submission?
    private var pendingComposerRefinementID: String?
    private var pendingComposerRunID: String?
    private var hasEnteredCoreAdmission = false
    @Published private var actionableComment: ActionableComment?
    @Published private(set) var steering: AgentSteering?
    @Published private(set) var steeringComment: Message?
    @Published private(set) var steeringFailure: String?
    @Published private(set) var steeringRequestID: String?
    private var steeringTask: Task<Void, Never>?
    private var steeringRunID: String?
    private lazy var steeringRefresh = CoalescedRefresh { [weak self] in await self?.refreshSteering() }
    private lazy var conversationRefresh = CoalescedRefresh { [weak self] in await self?.reconcileConversation() }
    private var agentActionTask: Task<Void, Never>?
    private var pendingReattachment: (id: String, anchorVersion: Int64)?
    private var loadGeneration: UInt64 = 0
    /// The workspace owns deletion coordination so inline, docked and detached views share one request path.
    var deletionRequested: @MainActor () -> Void = {}
    var editorOpened: @MainActor () -> Void = {}
    var lastEditorClosed: @MainActor () -> Void = {}
    private(set) var visibleEditorCount = 0

    /// Shared presentations keep an empty composer alive until its last editor leaves.
    func editorAppeared() {
        visibleEditorCount += 1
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
            conversation: { [weak self] conversationID in self?.conversationNoticeArrived(conversationID) },
            steering: { [weak self] runID in self?.steeringNoticeArrived(runID) },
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

    /// An immutable action-admission request retained until the core acknowledges its run identity.
    private struct PendingAgentAction {
        let runID: String
        let conversationID: String
        let expectedMessageVersion: Int64
        let triggerMessageID: String
        let intent: AgentActionIntent
        let refinementProposalID: String?
        let model: InlineChatDefaults
    }

    var hasUnsavedInput: Bool {
        title != saved.title || body != saved.body || composerPreferences != savedComposerPreferences
    }
    var hasPendingAgentAction: Bool { pendingAgentAction != nil || pendingComposerReceipt != nil }
    var canRetirePendingAgentAction: Bool {
        pendingAgentAction != nil && mayDiscardPendingAgentAction && !isAdmittingAgentAction
    }
    var selectedComment: Message? { actionableComment?.message }
    var selectableComments: [Message] {
        var comments = messages.filter { $0.actor == "local-human" }
        if let selectedComment, !comments.contains(where: { $0.id == selectedComment.id }) {
            comments.append(selectedComment)
        }
        return comments.sorted { $0.ordinal < $1.ordinal }
    }
    var usesSingleWorker: Bool { editingActivity.snapshot?.effectiveMode == .singleWorker }
    private var queuesEditingSession: Bool {
        (pendingComposerMode ?? composerMode) == .proposeChanges
            && editingActivity.snapshot.map { $0.effectiveMode != .parallelSessions } == true
    }
    private var blocksNewEditingSubmission: Bool {
        editingActivity.snapshot?.modeChangePending == true
            && editingActivity.queuedJob(conversationID: saved.conversationId) == nil
    }
    var hasPendingMessageSubmission: Bool { pendingSubmission != nil }
    var isWorkerSubmission: Bool {
        pendingComposerMode != nil ? pendingComposerUsesWorker : usesSingleWorker && composerMode == .proposeChanges
    }
    var composerModeLabel: String { composerModeLabel(for: composerMode) }
    func composerModeLabel(for mode: ComposerMode) -> String {
        mode == .proposeChanges && editingActivity.snapshot?.selectedMode == .singleWorker ? "Submit work" : mode.label
    }
    private var composerIntent: AgentActionIntent {
        composerMode == .discuss ? .answer : .requestEdit
    }
    var hasComposerActiveRun: Bool {
        agent.hasActiveRun && !queuesEditingSession
            && !(composerMode == .proposeChanges && editingActivity.snapshot?.selectedMode == .singleWorker)
    }
    var canSteerAgent: Bool {
        selectedComment != nil && !isClosing && steeringTask == nil
            && steeringRequestID == nil && agent.activeRun?.status == .running
    }

    /// Selection is local presentation state; choosing or posting a comment never invokes Codex.
    func selectComment(messageID: String) {
        guard !isClosing, let message = selectableComments.first(where: { $0.id == messageID }),
              let conversation else { return }
        actionableComment = ActionableComment(conversationID: conversation.id, message: message)
    }

    /// Validates the exact displayed row before freezing its action input.
    func canAct(on message: Message) -> Bool {
        !isClosing && message.actor == "local-human"
            && messages.contains { $0.id == message.id && $0.version == message.version }
    }

    func canStartAgentAction(for message: Message) -> Bool {
        canAct(on: message) && canBeginAgentAction
    }

    private var canBeginAgentAction: Bool {
        !isClosing && pendingAgentAction == nil && !isAdmittingAgentAction
            && (!agent.hasActiveRun || queuesEditingSession) && !agent.isStarting
    }

    func canSteerAgent(with message: Message) -> Bool {
        canAct(on: message) && steeringTask == nil && steeringRequestID == nil
            && agent.activeRun?.status == .running
    }

    func steerAgent() {
        guard let message = selectedComment else { return }
        steerAgent(message: message)
    }

    /// Sends the clicked row's exact version to the observed live turn, before any suspension.
    func steerAgent(message: Message) {
        guard canSteerAgent(with: message), let run = agent.activeRun else { return }
        deliverSteering(message: message, runID: run.runId)
    }

    /// Delivers to the turn observed at Send, even if that turn ends while the comment is saved.
    /// The receipt then follows `SteeringChanged` notices for that run until it is delivered or rejected.
    private func deliverSteering(message: Message, runID: String) {
        let requestID = UUID().uuidString
        steeringRequestID = requestID
        steeringRunID = runID
        steeringComment = message
        steeringFailure = nil
        steering = nil
        steeringTask = Task {
            defer { steeringTask = nil }
            do {
                steering = try await workbench.steerAgent(runId: runID, requestId: requestID,
                    messageId: message.id, expectedMessageVersion: message.version)
                // Notices for this run were ignored while the request was being admitted.
                steeringRefresh.request()
            } catch {
                steeringFailure = "Steering delivery was not confirmed: \(WorkbenchErrorPresentation.describe(error))"
            }
        }
    }

    /// Checks the retained request without sending the comment again or starting a new turn.
    func reconcileSteering() {
        guard steeringRequestID != nil, steeringTask == nil, !isClosing else { return }
        steeringRefresh.request()
    }

    private func steeringNoticeArrived(_ runID: String) {
        guard runID == steeringRunID, steeringTask == nil, !isClosing else { return }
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
    }

    private func reconcileConversation() async {
        guard visibleEditorCount > 0, !isClosing, !isDeleted, !isPosting,
              let conversationID = saved.conversationId else { return }
        do {
            let current = try await workbench.readConversation(conversationId: conversationID)
            guard !isDeleted, !isPosting, let shown = conversation, shown != current else { return }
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

    /// Notices were missed, so the receipt and the discussion may both have changed.
    private func resynchronize() {
        steeringRefresh.request()
        conversationRefresh.request()
    }

    var hasActionableComment: Bool { actionableComment != nil }
    var canRequestDeletion: Bool { !isClosing && !agent.hasActiveRun }
    var actionableCommentID: String? { actionableComment?.messageID }
    var canSend: Bool {
        !isPosting && !isClosing
            && !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    var showsResumeAction: Bool {
        composerMode != .note && actionableComment != nil && !isWorkerSubmission
            && !(composerMode == .proposeChanges && editingActivity.snapshot?.selectedMode == .singleWorker)
            && body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    var canResumeAgentAction: Bool {
        guard showsResumeAction, let target = actionableComment,
              conversation?.id == target.conversationID,
              pendingComposerReceipt == nil, pendingComposerMode == nil,
              steeringTask == nil, steeringRequestID == nil else { return false }
        if composerMode == .proposeChanges, blocksNewEditingSubmission {
            return false
        }
        // This target was read independently of the visible transcript page. Row actions
        // still require visible exact versions; paging must not disable the composer target.
        return canBeginAgentAction && target.message.actor == "local-human"
            && agentSettings.canAsk(selection: currentModelSelection)
    }
    var canSubmitComposerMessage: Bool {
        canSubmitComposerMessage(mode: pendingComposerMode ?? composerMode, selection: currentModelSelection)
    }
    private func canSubmitComposerMessage(mode: ComposerMode, selection: InlineChatDefaults) -> Bool {
        guard canSend, pendingComposerReceipt == nil else { return false }
        if pendingSubmission != nil { return !isAdmittingAgentAction && !agent.isStarting }
        if mode == .note { return true }
        if mode == .proposeChanges && editingActivity.snapshot == nil { return false }
        if mode == .proposeChanges,
           blocksNewEditingSubmission { return false }
        guard pendingAgentAction == nil, !isAdmittingAgentAction, !agent.isStarting,
              steeringTask == nil, steeringRequestID == nil else { return false }
        if pendingComposerRunID != nil { return true }
        if hasComposerActiveRun { return agent.activeRun?.status == .running }
        return agentSettings.canAsk(selection: selection)
    }

    /// Required decisions stay visible beside a nonempty draft or an explicitly selected posted input.
    var composerSendUnavailableReason: String? {
        guard composerMode != .note, !hasComposerActiveRun, canSend || showsResumeAction,
              !isPosting, !isClosing, !hasPendingAgentAction else { return nil }
        if composerMode == .proposeChanges {
            guard let snapshot = editingActivity.snapshot else {
                return editingActivity.failure ?? "Loading editing settings…"
            }
            if blocksNewEditingSubmission {
                return "Switching to \(snapshot.selectedMode.label). Finish or resolve existing requests in Activity before sending edits. Ask remains available."
            }
        }
        return agentSettings.sendUnavailableReason(selection: currentModelSelection)
    }

    var composerSendHelp: String {
        if let reason = composerSendUnavailableReason { return reason }
        if composerMode == .proposeChanges, blocksNewEditingSubmission {
            return "New edits are paused until existing work finishes or is resolved. Ask remains available."
        }
        if composerMode == .proposeChanges, let mode = editingActivity.snapshot?.effectiveMode, mode != .parallelSessions {
            return editingActivity.queuedJob(conversationID: saved.conversationId) != nil
                ? "Update this queued chat without changing its position"
                : mode == .singleWorker ? "Queue this chat for the specification's worker" : "Queue this chat for editing"
        }
        if showsResumeAction {
            return composerMode == .discuss
                ? "Ask Codex about the selected comment"
                : "Ask Codex to propose changes from the selected comment"
        }
        if composerMode != .note, agent.hasActiveRun {
            return "Post and steer the current Codex turn; its discussion or proposal mode stays unchanged"
        }
        return composerMode.sendHelp
    }
    /// Returns the persisted author label without inferring authorship from message content or timing.
    static func actorLabel(_ actor: String) -> String {
        if actor == "local-human" { return "You" }
        if actor.hasPrefix("codex:") { return "Codex \(actor.dropFirst("codex:".count))" }
        return actor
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
              agentSettings.canAsk(selection: model) else { return false }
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
        steeringTask?.cancel()
        agent.beginClosingQuestions()
        review.beginClosing()
        await review.prepareToClose()
        await submissionTask?.value
        await correctionTask?.value
        await resolutionTask?.value
        _ = await reattachmentTask?.value
        await saveTask?.value
        await persistInput()
        let questionsSaved = await agent.flushQuestionDrafts()
        await agentActionTask?.value
        return questionsSaved && !hasUnsavedInput && pendingSubmission == nil && !hasPendingAgentAction
            && (editingMessage == nil || editingMessage?.body == correctionText)
    }

    /// Cancels the running skill-mention validation; it settles as cancelled and the closing session ignores it.
    private func cancelSkillValidation() {
        guard let operationID = skillValidationOperationID else { return }
        workbench.requestCancellation(of: operationID) { [weak self] error in
            self?.failure = "Skill selection validation could not be cancelled: \(WorkbenchErrorPresentation.describe(error))"
        }
    }

    func beginClosing() { isClosing = true; draftRefinement.cancel(); cancelSkillValidation(); steeringTask?.cancel(); agent.beginClosingQuestions(); review.beginClosing() }
    func cancelClose() {
        guard !isDeleted else { return }
        isClosing = false
        agent.cancelClosingQuestions()
        review.cancelClose()
    }

    /// Permanently retires this editor after a confirmed deletion; late view callbacks cannot autosave it.
    func completeDeletion() {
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

    /// Submission keeps its retry identity after an uncertain error and leaves
    /// visible input unchanged until Rust confirms the committed captured version.
    func postComment() {
        guard canSend, pendingComposerMode == nil || pendingComposerMode == .note else { return }
        pendingComposerUsesWorker = false
        pendingComposerMode = .note
        postComposerMessage(mode: .note)
    }

    /// Freezes the selected behavior before saving or configuring a provider. An uncertain
    /// submission retains that behavior and its receipt, even if the picker changes later.
    func submitComposerMessage() {
        guard canSubmitComposerMessage else { return }
        let mode = pendingComposerMode ?? composerMode
        if pendingComposerMode == nil {
            pendingComposerUsesWorker = usesSingleWorker && mode == .proposeChanges
            pendingComposerMode = mode
            pendingComposerIntent = composerIntent
            pendingComposerModel = currentModelSelection
            pendingComposerRunID = mode == .note || queuesEditingSession ? nil : agent.activeRun?.runId
            pendingComposerRefinementID = pendingComposerIntent == .requestEdit ? refinementProposal?.proposalId : nil
        }
        postComposerMessage(mode: mode)
    }

    /// An empty Ask or Agent composer acts on the selected posted comment without adding a message.
    func activateComposerAction() {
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

    /// A rewrite stays in this session and cannot post or change its normal agent/model choices.
    func refineDraft() {
        guard canSend else { return }
        draftRefinement.start(draft: body) { [weak self] refined in
            guard let self, !isClosing, !isPosting else { return }
            body = refined
        }
    }

    private func postComposerMessage(mode: ComposerMode) {
        draftRefinement.cancel()
        isPosting = true
        submissionTask = Task {
            defer {
                isPosting = false
                submissionTask = nil
                skillValidationOperationID = nil
                // Before submission there is no retained message identity to retry. A failed save
                // must not freeze an invisible Agent choice when the user next chooses Ask.
                if pendingSubmission == nil, pendingComposerReceipt == nil, pendingAgentAction == nil {
                    pendingComposerMode = nil
                    pendingComposerIntent = nil
                    pendingComposerModel = nil
                    pendingComposerRunID = nil
                    pendingComposerRefinementID = nil
                    pendingComposerUsesWorker = false
                }
                scheduleSave()
            }
            await saveTask?.value
            if body.contains("#peer-skill=") {
                let operationID = UUID().uuidString
                skillValidationOperationID = operationID
                let specificationID = saved.specificationId
                let mentionedBody = body
                do {
                    try await workbench.perform(operationID: operationID) { id in
                        try await workbench.validateSkillMentions(
                            operationId: id, specificationId: specificationID, body: mentionedBody
                        )
                    }
                } catch {
                    failure = "Skill selection could not be validated: \(WorkbenchErrorPresentation.describe(error)). Your draft is retained; select the skill again."
                    pendingComposerMode = nil
                    pendingComposerIntent = nil
                    pendingComposerModel = nil
                    pendingComposerRunID = nil
                    pendingComposerRefinementID = nil
                    return
                }
            }
            guard !isClosing else { return }
            await persistInput()
            guard !hasUnsavedInput else { return }
            guard let receipt = await submitHumanMessage() else { return }
            if mode == .note {
                pendingComposerMode = nil
                pendingComposerIntent = nil
                pendingComposerModel = nil
                pendingComposerRefinementID = nil
                await captureActionableComment(from: receipt)
            } else {
                pendingComposerReceipt = receipt
                await admitPostedComposerMessage(mode: mode, receipt: receipt)
            }
        }
    }

    /// Uses the committed receipt rather than a selected or latest transcript row.
    /// A failed state read retains the receipt so retry cannot create another comment.
    private func admitPostedComposerMessage(mode: ComposerMode, receipt: Submission) async {
        do {
            if let runID = pendingComposerRunID {
                guard let message = try await submittedMessage(receipt) else {
                    failure = "Comment was saved, but its steering message is unavailable. Retry the retained action."
                    return
                }
                pendingComposerReceipt = nil
                pendingComposerMode = nil
                pendingComposerIntent = nil
                pendingComposerModel = nil
                pendingComposerRefinementID = nil
                pendingComposerRunID = nil
                deliverSteering(message: message, runID: runID)
                return
            }
            guard let model = pendingComposerModel else {
                failure = "Comment was saved, but its captured model choice is unavailable."
                return
            }
            let current = try await workbench.readConversation(conversationId: receipt.conversationId)
            let request = PendingAgentAction(
                runID: UUID().uuidString,
                conversationID: receipt.conversationId,
                expectedMessageVersion: current.messageVersion,
                triggerMessageID: receipt.messageId,
                intent: pendingComposerIntent ?? (mode == .discuss ? .answer : .requestEdit),
                refinementProposalID: pendingComposerRefinementID,
                model: model
            )
            pendingAgentAction = request
            pendingComposerReceipt = nil
            pendingComposerMode = nil
            pendingComposerIntent = nil
            pendingComposerModel = nil
            pendingComposerRefinementID = nil
            mayDiscardPendingAgentAction = false
            hasEnteredCoreAdmission = false
            admitAgentAction(request)
        } catch {
            failure = "Comment was saved, but its agent action could not be prepared: \(WorkbenchErrorPresentation.describe(error)). Retry the retained action."
        }
    }

    /// Locates the receipt's exact message without assuming it is still the newest or on the visible page.
    private func submittedMessage(_ receipt: Submission) async throws -> Message? {
        var after: Int64 = 0
        while true {
            let page = try await workbench.listMessages(conversationId: receipt.conversationId, after: after)
            if let message = page.first(where: { $0.id == receipt.messageId }) { return message }
            guard page.count == 50, let last = page.last else { return nil }
            after = last.ordinal
        }
    }

    /// Retries only the retained action identity. It cannot create another human message or recapture its target.
    func retryAgentAction() {
        if let receipt = pendingComposerReceipt, let mode = pendingComposerMode {
            guard !isPosting, !isClosing else { return }
            isPosting = true
            submissionTask = Task {
                defer { isPosting = false; submissionTask = nil }
                await admitPostedComposerMessage(mode: mode, receipt: receipt)
            }
            return
        }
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
            refinementProposalID: refinementProposalID,
            model: currentModelSelection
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
                await saveTask?.value
                await persistInput()
                guard !hasUnsavedInput else {
                    mayDiscardPendingAgentAction = true
                    return
                }
                guard await agentSettings.configure(selection: request.model) else {
                    if pendingAgentAction?.runID == request.runID {
                        mayDiscardPendingAgentAction = true
                    }
                    failure = agentSettings.failure ?? "Codex setup was not confirmed. Retry the retained action after fixing it."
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
                if let refinementProposalID = request.refinementProposalID,
                   refinementProposal?.proposalId == refinementProposalID {
                    refinementProposal = nil
                }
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
        guard let conversationID = saved.conversationId else { return }
        do {
            if let latest = try await workbench.latestHumanMessage(conversationId: conversationID),
               latest.id == messageID {
                await loadMessages(after: latest.ordinal - 1)
            } else {
                await loadMessages(after: pageAfter)
            }
        } catch {
            failure = "Answer was posted, but the discussion could not refresh: \(WorkbenchErrorPresentation.describe(error))"
        }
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

    func loadMessages(after: Int64) async {
        guard !isDeleted else { return }
        await loadAnchor()
        guard !isDeleted, let conversationID = saved.conversationId else { return }
        loadGeneration &+= 1
        let generation = loadGeneration
        do {
            async let current = workbench.readConversation(conversationId: conversationID)
            async let page = workbench.listMessages(conversationId: conversationID, after: after)
            async let newestHuman = workbench.latestHumanMessage(conversationId: conversationID)
            let (displayedConversation, displayedPage, latestHuman) = try await (current, page, newestHuman)
            guard loadGeneration == generation else { return }
            let selected = actionableComment
            var refreshedSelection: Message?
            if let selected {
                refreshedSelection = displayedPage.first(where: { $0.id == selected.messageID })
                    ?? (latestHuman?.id == selected.messageID ? latestHuman : nil)
                if refreshedSelection == nil {
                    let selectedPage = try await workbench.listMessages(
                        conversationId: conversationID, after: selected.message.ordinal - 1)
                    refreshedSelection = selectedPage.first(where: { $0.id == selected.messageID })
                }
            }
            guard loadGeneration == generation else { return }
            applyConversation(displayedConversation)
            if pageAfter != after { visibleTranscriptMessageID = displayedPage.first?.id }
            messages = displayedPage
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
            pageAfter = after
            hasNextPage = displayedPage.count == 50
            loadedMessageConversationID = conversationID
            loadedMessageVersion = displayedConversation.messageVersion
            loadedMessagePage = after
            await agent.load(conversationID: conversationID)
            await review.load(conversationID: conversationID)
        } catch {
            guard loadGeneration == generation else { return }
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Find reads posted pages without changing the visible transcript, composer or agent state.
    func messagesForFind(after: Int64) async throws -> [Message] {
        guard !isDeleted, let conversationID = saved.conversationId else { return [] }
        return try await workbench.listMessages(conversationId: conversationID, after: after)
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

    private func submitHumanMessage() async -> Submission? {
        let request = pendingSubmission ?? (UUID().uuidString, saved.revision)
        pendingSubmission = request
        do {
            let receipt = try await workbench.submitMessage(
                draftId: id, draftRevision: request.revision, submissionId: request.id
            )
            let current = try await workbench.readDraft(draftId: id)
            saved = current
            title = current.title
            body = current.body
            pendingSubmission = nil
            failure = nil
            await loadMessages(after: 0)
            return receipt
        } catch {
            failure = "Message not confirmed: \(WorkbenchErrorPresentation.describe(error))"
            return nil
        }
    }

    /// Makes one acknowledged human message eligible for an explicit later action. The receipt remains the
    /// trigger authority even if the retained transcript page does not contain this newest message yet.
    /// The later action captures the displayed conversation version at its click.
    private func captureActionableComment(from receipt: Submission) async {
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

    /// Offers a direct correction only for the latest visible comment before agent admission.
    var editableMessage: Message? {
        guard !isClosing, !isPosting, !agent.isStarting, !agent.hasActiveRun,
              !hasNextPage, let conversation, let message = messages.last,
              message.actor == "local-human",
              !agent.runs.contains(where: { $0.capturedMessageVersion >= conversation.messageVersion }) else { return nil }
        return message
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
