import Foundation
import SwiftUI

/// Main-actor composer identity shared by docked and detached views. Rust owns
/// persistence; this object retains unsaved input and serializes save acknowledgements.
@MainActor
final class ConversationSession: ObservableObject, Identifiable {
    let id: String
    private let workbench: Workbench
    let agent: AgentRunPresentation
    let agentSettings: AgentSettings
    let review: ProposalReviewSession
    @Published private(set) var saved: Draft
    @Published var title: String { didSet { scheduleSave() } }
    @Published var body: String { didSet { scheduleSave() } }
    @Published private(set) var messages: [Message] = []
    @Published private(set) var conversation: Conversation?
    @Published private(set) var anchor: DiscussionAnchor?
    @Published private(set) var isSaving = false
    @Published private(set) var isPosting = false
    @Published private(set) var isClosing = false
    @Published var failure: String?
    @Published var position = CGPoint.zero
    @Published var showSource = false
    @Published var editingMessage: Message?
    @Published var correctionText = ""
    @Published var history: [Message] = []
    @Published var historyMessageID: String?
    @Published var isCorrecting = false
    @Published private(set) var isReattaching = false
    @Published private(set) var pageAfter: Int64 = 0
    @Published private(set) var hasNextPage = false
    @Published private(set) var refinementProposal: ProposalSummary?
    @Published private(set) var composerFocus: UUID?
    @Published private(set) var isAdmittingAgentAction = false
    @Published private(set) var mayDiscardPendingAgentAction = false
    private var saveTask: Task<Void, Never>?
    private var submissionTask: Task<Void, Never>?
    private var correctionTask: Task<Void, Never>?
    private var reattachmentTask: Task<Bool, Never>?
    private var resolutionTask: Task<Void, Never>?
    private var pendingSubmission: (id: String, revision: Int64)?
    private var pendingAgentAction: PendingAgentAction?
    private var hasEnteredCoreAdmission = false
    private var actionableComment: ActionableComment?
    private var agentActionTask: Task<Void, Never>?
    private var pendingReattachment: (id: String, anchorVersion: Int64)?
    private var loadGeneration: UInt64 = 0
    @Published private(set) var transcriptGeneration: UInt64 = 0
    /// The workspace owns deletion coordination so inline, docked and detached views share one request path.
    var deletionRequested: @MainActor () -> Void = {}
    var lastEditorClosed: @MainActor () -> Void = {}
    private(set) var visibleEditorCount = 0

    /// Shared presentations keep an empty composer alive until its last editor leaves.
    func editorAppeared() { visibleEditorCount += 1 }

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
        agent = AgentRunPresentation(workbench: workbench)
        review = ProposalReviewSession(workbench: workbench, sourceDidChange: sourceDidChange)
        self.id = draft.id
        self.saved = draft
        self.title = draft.title
        self.body = draft.body
    }

    /// One acknowledged human comment that may explicitly trigger the next agent action.
    private struct ActionableComment {
        let conversationID: String
        let messageID: String
    }

    /// An immutable action-admission request retained until the core acknowledges its run identity.
    private struct PendingAgentAction {
        let runID: String
        let conversationID: String
        let expectedMessageVersion: Int64
        let triggerMessageID: String
        let intent: AgentActionIntent
        let refinementProposalID: String?
    }

    var hasUnsavedInput: Bool { title != saved.title || body != saved.body }
    /// Compatibility for views outside the conversation feature; posting is the only sending state.
    var isSending: Bool { isPosting }
    var hasPendingAgentAction: Bool { pendingAgentAction != nil }
    var canRetirePendingAgentAction: Bool {
        pendingAgentAction != nil && mayDiscardPendingAgentAction && !isAdmittingAgentAction
    }
    var hasActionableComment: Bool { actionableComment != nil }
    var canRequestDeletion: Bool { !isClosing && !agent.hasActiveRun }
    var actionableCommentID: String? { actionableComment?.messageID }
    var canStartAgentAction: Bool {
        actionableComment != nil && pendingAgentAction == nil && !isAdmittingAgentAction
            && !isClosing && !agent.hasActiveRun && !agent.isStarting
    }
    var canSend: Bool {
        !isPosting && !isClosing && !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    var transcriptHTML: String {
        let replies = messages.map { message in
            let author = message.actor.hasPrefix("codex:") ? "Codex" : Self.actorLabel(message.actor)
            let initial = message.actor == "local-human" ? "Y" : "C"
            let timestamp = Self.messageTimestamp(message.recordedAt)
            return "<article class=\"discussion-message\"><header title=\"\(Self.escapeHTML(message.actor)) · version \(message.version) · \(Self.escapeHTML(timestamp.detail))\"><span class=\"discussion-avatar\" aria-hidden=\"true\">\(initial)</span><strong>\(Self.escapeHTML(author))</strong><time class=\"discussion-message-time\" datetime=\"\(Self.escapeHTML(message.recordedAt))\" title=\"\(Self.escapeHTML(timestamp.detail))\">\(Self.escapeHTML(timestamp.display))</time></header><div class=\"discussion-message-body\">\(message.html)</div></article>"
        }.joined()
        return "<section class=\"discussion-transcript\">\(replies)</section>"
    }
    var transcriptRevision: String {
        messages.map { "\($0.id):\($0.version)" }.joined(separator: ",")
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
        composerFocus = UUID()
    }

    /// Requests native input focus without changing draft contents or submitting.
    func focusComposer() {
        guard !isClosing else { return }
        composerFocus = UUID()
    }

    func cancelRefinement() {
        guard !isClosing else { return }
        refinementProposal = nil
    }

    /// The application awaits this before termination; no pending debounce or
    /// submission acknowledgement is abandoned while the window is closing.
    func prepareToClose() async -> Bool {
        isClosing = true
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
        return questionsSaved && !hasUnsavedInput && pendingSubmission == nil && pendingAgentAction == nil
            && (editingMessage == nil || editingMessage?.body == correctionText)
    }

    func beginClosing() { isClosing = true; agent.beginClosingQuestions(); review.beginClosing() }
    func cancelClose() { isClosing = false; agent.cancelClosingQuestions(); review.cancelClose() }

    /// Starts the shared workspace-owned deletion flow after preventing new local mutations.
    func requestDeletion() {
        guard canRequestDeletion else { return }
        deletionRequested()
    }

    private func scheduleSave() {
        guard saveTask == nil, hasUnsavedInput, !isPosting else { return }
        isSaving = true
        saveTask = Task {
            try? await Task.sleep(for: .milliseconds(200))
            await persistInput()
            isSaving = false
            saveTask = nil
        }
    }

    private func persistInput() async {
        while hasUnsavedInput {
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
                let saveFailure = error.localizedDescription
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
                    failure = "Draft save could not be reconciled: \(error.localizedDescription). Your input is retained."
                }
                return
            }
        }
    }

    /// Submission keeps its retry identity after an uncertain error and leaves
    /// visible input unchanged until Rust confirms the committed captured version.
    func postComment() {
        guard canSend else { return }
        isPosting = true
        submissionTask = Task {
            defer {
                isPosting = false
                submissionTask = nil
            }
            await saveTask?.value
            await persistInput()
            guard !hasUnsavedInput else { return }
            guard let receipt = await submitHumanMessage() else { return }
            captureActionableComment(from: receipt)
        }
    }

    /// Preserves the prior programmatic entry point while native controls use comment-first terminology.
    func send() { postComment() }

    /// Captures an Answer action from the displayed comment and conversation version without refreshing either.
    func requestAnswer() { requestAgentAction(intent: .answer) }

    /// Captures a Request edit action against the selected proposal without changing the user's comment draft.
    func requestEdit() { requestAgentAction(intent: .requestEdit) }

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

    private func requestAgentAction(intent: AgentActionIntent) {
        guard canStartAgentAction,
              let target = actionableComment,
              let displayedConversation = conversation,
              displayedConversation.id == target.conversationID else { return }
        let refinementProposalID: String?
        switch intent {
        case .answer:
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
                guard await agentSettings.configure() else {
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

    func loadMessages(after: Int64) async {
        await loadAnchor()
        guard let conversationID = saved.conversationId else { return }
        loadGeneration &+= 1
        let generation = loadGeneration
        do {
            async let current = workbench.readConversation(conversationId: conversationID)
            async let page = workbench.listMessages(conversationId: conversationID, after: after)
            async let newestHuman = workbench.latestHumanMessage(conversationId: conversationID)
            let (displayedConversation, displayedPage, latestHuman) = try await (current, page, newestHuman)
            guard loadGeneration == generation else { return }
            conversation = displayedConversation
            messages = displayedPage
            actionableComment = latestHuman.map {
                ActionableComment(conversationID: displayedConversation.id, messageID: $0.id)
            }
            transcriptGeneration &+= 1
            pageAfter = after
            hasNextPage = displayedPage.count == 50
            await agent.load(conversationID: conversationID)
            await review.load(conversationID: conversationID)
        } catch {
            guard loadGeneration == generation else { return }
            failure = error.localizedDescription
        }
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
            failure = "Message not confirmed: \(error.localizedDescription)"
            return nil
        }
    }

    /// Makes one acknowledged human message eligible for an explicit later action. The receipt remains the
    /// trigger authority even if the retained transcript page does not contain this newest message yet.
    /// The later action captures the displayed conversation version at its click.
    private func captureActionableComment(from receipt: Submission) {
        guard let displayedConversation = conversation,
              displayedConversation.id == receipt.conversationId else {
            failure = "Comment was saved, but its displayed discussion state is unavailable for an agent action."
            return
        }
        actionableComment = ActionableComment(
            conversationID: receipt.conversationId,
            messageID: receipt.messageId
        )
    }

    /// Refreshes retained inline evidence without changing the transcript; false leaves the failure visible.
    @discardableResult
    func loadAnchor() async -> Bool {
        do {
            anchor = try await workbench.readDiscussionAnchor(draftId: id, currentPath: nil)
            return true
        } catch {
            failure = error.localizedDescription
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
                    conversationId: conversationID,
                    requestId: request.id,
                    expectedAnchorVersion: request.anchorVersion,
                    relativePath: snapshot.relativePath,
                    expectedRevision: snapshot.revision,
                    startUtf16: UInt64(range.location),
                    endUtf16: UInt64(NSMaxRange(range)),
                    kind: kind
                )
                self.anchor = updated
                self.pendingReattachment = nil
                self.failure = nil
                return true
            } catch {
                self.failure = "Discussion reattachment not confirmed: \(error.localizedDescription)"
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
            } catch { failure = error.localizedDescription }
        }
    }

    func loadHistory(messageID: String, after: Int64 = 0) {
        historyMessageID = messageID
        history = []
        Task {
            do {
                let page = try await workbench.messageHistory(messageId: messageID, afterVersion: after)
                guard historyMessageID == messageID else { return }
                history = page
            } catch { failure = error.localizedDescription }
        }
    }

    func toggleResolution() {
        guard !isClosing, resolutionTask == nil, let observed = conversation else { return }
        resolutionTask = Task {
            defer { resolutionTask = nil }
            do {
                conversation = try await workbench.setConversationResolved(
                    conversationId: observed.id,
                    messageVersion: observed.messageVersion,
                    resolutionVersion: observed.resolutionVersion,
                    resolved: !observed.resolved
                )
                failure = nil
            } catch {
                failure = error.localizedDescription
                await loadMessages(after: pageAfter)
            }
        }
    }

    private static func escapeHTML(_ value: String) -> String {
        value
            .replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
    }
}
