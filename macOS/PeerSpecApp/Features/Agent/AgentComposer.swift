import SwiftUI

extension AgentRunStatus {
    var isActive: Bool {
        switch self {
        case .preparing, .running, .waitingForAnswers, .applying: true
        case .completed, .stopped, .failed, .interrupted, .queued: false
        }
    }

    var label: String {
        switch self {
        case .preparing: "Preparing Codex"
        case .running: "Codex is working"
        case .waitingForAnswers: "Waiting for your answer"
        case .completed: "Completed"
        case .stopped: "Stopped"
        case .failed: "Failed"
        case .interrupted: "Interrupted"
        case .queued: "Queued"
        case .applying: "Applying changes"
        }
    }
}

/// Observes the shared run independently of the session, keeping live changes visible in every presentation.
struct AgentComposer: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var settings: AgentSettings
    @ObservedObject var agent: AgentRunPresentation
    @ObservedObject private var activity: EditingActivityPresentation
    @State private var queueObserver = UUID()
    var compact = false
    init(session: ConversationSession, settings: AgentSettings, agent: AgentRunPresentation, compact: Bool = false) {
        self.session = session; self.settings = settings; self.agent = agent; self.compact = compact; self.activity = session.editingActivity
    }

    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 6 : 8) {
            EditingReceiptView(activity: session.editingActivity, conversationID: session.saved.conversationId)
            if let conversationID = session.saved.conversationId {
                RecoveryBlockerList(recovery: settings.recovery, scope: .discussion(conversationID),
                                    showActivity: { activity.show() }, padding: 0)
            }
            if let failure = settings.failure, failure != session.failure {
                InlineNotice(message: failure)
            }
            if let run = agent.latestRun, !session.usesSingleWorker || run.status.isActive || run.error != nil {
                if run.status.isActive {
                    HStack {
                        if run.status.isActive { ProgressView().controlSize(.small) }
                        Text(run.status.label).font(.caption)
                        Spacer()
                    }
                    .help("\((run.effectiveModel ?? run.requestedModel).modelId) · \(run.effectiveReasoningEffort ?? run.requestedReasoningEffort)")
                }
                if !run.provisionalText.isEmpty && run.status != .completed {
                    ScrollView { Text(run.provisionalText).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading) }
                        .frame(maxHeight: 150)
                        .accessibilityLabel("Codex provisional response")
                }
                if let error = run.error { InlineNotice(message: error) }
                if let outcome = agent.outcome(for: run), outcome.action.intent == .requestEdit,
                   outcome.proposal == nil, run.status == .completed {
                    Label("No changes were suggested", systemImage: "text.badge.xmark")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                AgentRunDetails(workbench: activity.workbench, run: run)
                if run.status.isActive {
                    ForEach(agent.visibleQuestionSessions.filter { $0.saved.runId == run.runId },
                            id: \.saved.request.requestId) { question in
                        AgentQuestionDiscussionForm(question: question, conversation: session, stop: { session.stopComposerRun() })
                            .disabled(session.isClosing)
                    }
                }
            }
            if session.hasPendingAgentAction {
                VStack(alignment: .leading, spacing: 6) {
                    InlineNotice(message: agent.failure ?? "Agent action pending",
                                 severity: agent.failure == nil ? .information : .error)
                    HStack(spacing: 8) {
                        Button { session.retryAgentAction() } label: {
                            Label("Retry agent action", systemImage: "arrow.clockwise")
                        }
                        .help("Retry the retained agent action without posting another comment")
                        .disabled(session.isAdmittingAgentAction || agent.isStarting || session.isClosing)
                        if session.canRetirePendingAgentAction {
                            Button { session.retirePendingAgentAction() } label: {
                                Label("Retire agent action", systemImage: "xmark")
                            }
                            .help("Discard this retained action and capture a newer one explicitly")
                            .disabled(session.isClosing)
                        }
                    }
                    .buttonStyle(.borderless)
                }
            } else if let failure = agent.failure {
                InlineNotice(message: failure)
            }
            if let proposal = session.refinementProposal {
                HStack {
                    Button { session.review.show(proposal) } label: {
                        Label("Refining suggestion", systemImage: "arrow.triangle.branch").font(.caption)
                    }.buttonStyle(.borderless).help("Inspect the suggestion being refined: \(proposal.rationale)")
                    Spacer()
                    Button { session.cancelRefinement() } label: {
                        Label("Cancel refinement", systemImage: "xmark").labelStyle(.iconOnly)
                    }.buttonStyle(.borderless).help("Cancel refinement; keep your draft")
                        .disabled(session.isClosing)
                }
            }
            if let comment = session.steeringComment {
                Text("Steering comment #\(comment.ordinal): \(comment.body.prefix(90))")
                    .font(.caption).lineLimit(2).textSelection(.enabled)
            }
            if let steering = session.steering {
                Text("Steering: \(steering.status.label)").font(.caption)
                if let detail = steering.detail {
                    Text(detail).font(.caption).textSelection(.enabled)
                }
            }
            if let failure = session.steeringFailure {
                InlineNotice(message: failure)
            }
            if session.steeringRequestID != nil {
                Button("Check steering delivery") { session.reconcileSteering() }
                    .disabled(session.isClosing)
                    .help("Check the same request; never resend uncertain input")
            }
            DraftRefinementFailure(refinement: session.draftRefinement)
            if session.stoppedEditingJob != nil {
                InlineNotice(message: "Stopped. Continue within five seconds to keep this job; otherwise the queue skips it.", severity: .information)
                    .accessibilityIdentifier("session-stop-grace")
            }
            if let failure = activity.failure { InlineNotice(message: failure) }
            if let reason = session.composerSendUnavailableReason, reason != settings.failure {
                InlineNotice(message: reason, severity: .information)
                    .accessibilityIdentifier("composer-send-unavailable")
                if session.composerMode == .proposeChanges,
                   activity.snapshot == nil || activity.snapshot?.modeChangePending == true {
                    Button("Show activity") { activity.show() }
                        .buttonStyle(.borderless)
                        .accessibilityIdentifier("composer-send-show-activity")
                }
            }
            ConversationFollowUpList(session: session, followUps: session.followUps)
            SkillMessageInput(text: Binding(
                get: { session.body },
                set: { if !session.isClosing && !session.isPosting && !session.isDequeuingForAsk { session.body = $0 } }
            ), isEnabled: !session.isPosting && !session.isClosing && !session.isDequeuingForAsk, focusRequest: session.composerFocus,
                send: { session.activateComposerAction() },
                steerNow: { session.submitComposerMessage(steerNow: true) },
                emptyUp: { session.editNewestFollowUpFromEmptyComposer() },
                emptyEscape: { session.stopFromEmptyComposer() },
                skills: session.skillCompletion)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityLabel("Comment")
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    refinementControls
                    Spacer(minLength: 0)
                    agentControls
                    messageMode
                    submitButton
                }
                VStack(alignment: .trailing, spacing: 6) {
                    HStack(spacing: 8) {
                        refinementControls
                        Spacer(minLength: 0)
                        messageMode
                        submitButton
                    }
                    agentControls
                }
            }.frame(maxWidth: .infinity, alignment: .trailing).controlSize(.small)
        }
        .layoutPriority(agent.visibleQuestionSessions.contains(where: \.showsQuestionForm) ? 1 : 0)
        .alert("Remove queued job and send Ask?", isPresented: $session.showsAskModeWarning) {
            Button("Cancel", role: .cancel) {}
            if session.canDequeueForAsk {
                Button("Remove job and send", role: .destructive) { session.confirmDequeueAndSendAsk() }
            }
        } message: { Text(session.askModeWarning) }
        .onAppear {
            activity.beginObservingQueue(queueObserver)
            agent.observeEditingQueue(conversationID: session.saved.conversationId)
        }
        .onDisappear { activity.endObservingQueue(queueObserver) }
        .onChange(of: activity.snapshot?.revision) { _, _ in
            agent.observeEditingQueue(conversationID: session.saved.conversationId)
            session.composerInputsDidChange()
        }
        .onChange(of: settings.providerRevision) { _, _ in session.composerInputsDidChange() }
        .onChange(of: agent.latestRun?.status) { _, status in
            guard let status, !status.isActive else { return }
            Task { await session.loadMessages(after: session.pageAfter) }
        }
        .task(id: agent.latestRun.map { "\($0.runId)/\($0.questionRequest?.requestId ?? "")/\($0.status)" }) {
            if let run = agent.latestRun, run.status.isActive { await agent.loadQuestion(for: run) }
        }
    }

    private var refinementControls: some View {
        DraftRefinementControls(session: session, refinement: session.draftRefinement)
            .disabled(session.isClosing || session.isPosting).fixedSize()
    }
    @ViewBuilder private var agentControls: some View {
        if session.composerMode != .note || session.hasComposerActiveRun {
            AgentControls(session: session, settings: settings, presentation: agent)
                .disabled(session.isClosing || session.isAdmittingAgentAction).fixedSize()
        }
    }
    private var messageMode: some View {
        Menu {
            ForEach(ComposerMode.allCases) { mode in
                Button { session.selectComposerMode(mode) } label: {
                    if session.composerMode == mode {
                        Label(session.composerModeLabel(for: mode), systemImage: "checkmark")
                    } else {
                        Text(session.composerModeLabel(for: mode))
                    }
                }
            }
        } label: {
            Text(session.composerModeLabel)
        }
        .controlSize(.small)
        .fixedSize()
        .layoutPriority(1)
        .help(session.composerSendHelp)
        .accessibilityLabel("Message mode")
        .accessibilityValue(session.composerModeLabel)
        .accessibilityIdentifier("composer-mode")
        .disabled(session.isClosing || session.hasPendingMessageSubmission || session.isDequeuingForAsk || activity.isSaving)
    }
    private var submitButton: some View {
        HStack(spacing: 6) {
            if session.sendsFollowUpInsteadOfStop {
                Button("Steer now") { session.submitComposerMessage(steerNow: true) }
                    .buttonStyle(.borderless)
                    .disabled(!session.canSteerComposerMessage)
                    .help("Post this message and steer the current turn (Command–Enter)")
                    .accessibilityIdentifier("steer-composer-now")
            }
            Button {
                if session.hasComposerActiveRun && !session.sendsFollowUpInsteadOfStop {
                    session.stopComposerRun()
                } else {
                    session.activateComposerAction()
                }
            } label: {
                Label(session.sendsFollowUpInsteadOfStop ? "Queue for next turn" : session.hasComposerActiveRun ? "Stop Codex" : session.stoppedEditingJob != nil ? "Continue job" : session.showsResumeAction ? "Continue conversation" : session.composerModeLabel,
                      systemImage: session.hasComposerActiveRun && !session.sendsFollowUpInsteadOfStop ? "stop.fill" : session.stoppedEditingJob != nil || session.showsResumeAction ? "play.fill" : "arrow.up")
                    .labelStyle(.iconOnly)
            }
            .buttonStyle(.borderedProminent)
            .fixedSize()
            .disabled(session.hasComposerActiveRun && !session.sendsFollowUpInsteadOfStop ? session.isClosing || activity.isSaving : session.stoppedEditingJob != nil || session.showsResumeAction ? !session.canResumeAgentAction : !session.canSubmitComposerMessage)
            .help(session.sendsFollowUpInsteadOfStop ? session.composerSendHelp : session.hasComposerActiveRun ? session.composerStopHelp : session.stoppedEditingJob != nil ? "Continue this job before the five-second window ends" : "\(session.composerSendHelp) (Enter); Shift–Enter adds a line")
            .accessibilityIdentifier(session.hasComposerActiveRun && !session.sendsFollowUpInsteadOfStop ? "stop-codex" : "post-comment")
        }
    }

}

/// Human-readable delivery evidence returned by the core; acceptance is distinct from queueing.
extension AgentSteeringStatus {
    var label: String {
        switch self {
        case .queued: "Queued"
        case .sending: "Sending"
        case .delivered: "Delivered to Codex"
        case .rejected: "Rejected"
        case .uncertain: "Delivery uncertain — check before another action"
        }
    }
}

/// Observes answer publication even after the provider turn stops polling.
private struct AgentQuestionDiscussionForm: View {
    @ObservedObject var question: AgentQuestionSession
    @ObservedObject var conversation: ConversationSession
    let stop: () -> Void

    var body: some View {
        Group {
            if question.showsQuestionForm {
                AgentQuestionForm(session: question, stop: stop)
            }
        }
            .onChange(of: question.saved.answerMessageId) { _, messageID in
                guard let messageID else { return }
                Task { await conversation.refreshPostedAnswer(messageID: messageID) }
            }
    }
}
