import SwiftUI

extension AgentRunStatus {
    var isActive: Bool {
        switch self {
        case .preparing, .running, .waitingForAnswers: true
        case .completed, .stopped, .failed, .interrupted: false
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
        }
    }
}

/// Observes the shared run independently of the session, keeping live changes visible in every presentation.
struct AgentComposer: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var settings: AgentSettings
    @ObservedObject var agent: AgentRunPresentation
    var compact = false

    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 6 : 8) {
            if let failure = settings.failure, failure != session.failure {
                Text(failure).foregroundStyle(.red).textSelection(.enabled)
            }
            if let run = agent.latestRun {
                if run.status != .completed {
                    HStack {
                        if run.status.isActive { ProgressView().controlSize(.small) }
                        Text(run.status.label).font(.caption)
                        Spacer()
                    }
                    .help("\(run.effectiveModel ?? run.requestedModel) · \(run.effectiveReasoningEffort ?? run.requestedReasoningEffort)")
                }
                if !run.provisionalText.isEmpty && run.status != .completed {
                    ScrollView { Text(run.provisionalText).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading) }
                        .frame(maxHeight: 150)
                        .accessibilityLabel("Codex provisional response")
                }
                if let error = run.error { Text(error).foregroundStyle(.red).textSelection(.enabled) }
                if let outcome = agent.outcome(for: run), outcome.action.intent == .requestEdit,
                   outcome.proposal == nil {
                    Label("No changes were suggested", systemImage: "text.badge.xmark")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                if run.status.isActive {
                    ForEach(agent.visibleQuestionSessions.filter { $0.saved.runId == run.runId },
                            id: \.saved.request.requestId) { question in
                        AgentQuestionDiscussionForm(question: question, conversation: session, stop: { agent.stop() })
                            .disabled(session.isClosing)
                    }
                }
            }
            if session.hasPendingAgentAction {
                HStack {
                    Text(agent.failure ?? "Agent action pending")
                        .foregroundStyle(agent.failure == nil ? Color.secondary : Color.red)
                        .textSelection(.enabled)
                    Button { session.retryAgentAction() } label: {
                        Label("Retry agent action", systemImage: "arrow.clockwise").labelStyle(.iconOnly)
                    }
                    .help("Retry the retained agent action without posting another comment")
                    .disabled(session.isAdmittingAgentAction || agent.isStarting || session.isClosing)
                    if session.canRetirePendingAgentAction {
                        Button { session.retirePendingAgentAction() } label: {
                            Label("Retire agent action", systemImage: "xmark").labelStyle(.iconOnly)
                        }
                        .help("Discard this retained action and capture a newer one explicitly")
                        .disabled(session.isClosing)
                    }
                }
            } else if let failure = agent.failure {
                Text(failure).foregroundStyle(.red).textSelection(.enabled)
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
                Text(failure).foregroundStyle(.red).textSelection(.enabled)
            }
            if session.steeringRequestID != nil {
                Button("Check steering delivery") { session.reconcileSteering() }
                    .disabled(session.isClosing)
                    .help("Check the same request; never resend uncertain input")
            }
            DraftRefinementFailure(refinement: session.draftRefinement)
            SkillMessageInput(text: Binding(
                get: { session.body },
                set: { if !session.isClosing && !session.isPosting { session.body = $0 } }
            ), isEnabled: !session.isPosting && !session.isClosing, focusRequest: session.composerFocus,
                send: { session.activateComposerAction() }, discoverSkills: session.discoverSkills)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityLabel("Comment")
            HStack(spacing: 8) {
                DraftRefinementControls(session: session, refinement: session.draftRefinement)
                    .disabled(session.isClosing || session.isPosting)
                Spacer(minLength: 0)
                if session.composerMode != .note || agent.hasActiveRun {
                    AgentControls(session: session, settings: settings, presentation: agent)
                        .disabled(session.isClosing || session.isAdmittingAgentAction)
                }
                Menu {
                    Picker("Message mode", selection: $session.composerMode) {
                        ForEach(ComposerMode.allCases) { mode in
                            Text(mode.label).tag(mode)
                        }
                    }.pickerStyle(.inline)
                } label: {
                    Text(session.composerMode.label)
                }
                .controlSize(.small)
                .fixedSize()
                .layoutPriority(1)
                .help(session.composerSendHelp)
                .accessibilityLabel("Message mode")
                .accessibilityValue(session.composerMode.label)
                .accessibilityIdentifier("composer-mode")
                .disabled(session.isClosing)
                Button {
                    if agent.hasActiveRun {
                        agent.stop()
                    } else {
                        session.activateComposerAction()
                    }
                } label: {
                    Label(agent.hasActiveRun ? "Stop Codex" : session.showsResumeAction ? "Continue conversation" : session.composerMode.label,
                          systemImage: agent.hasActiveRun ? "stop.fill" : session.showsResumeAction ? "play.fill" : "arrow.up")
                        .labelStyle(.iconOnly)
                }
                .buttonStyle(.borderedProminent)
                .disabled(agent.hasActiveRun ? session.isClosing : session.showsResumeAction ? !session.canResumeAgentAction : !session.canSubmitComposerMessage)
                .help(agent.hasActiveRun ? "Stop the active Codex turn" : "\(session.composerSendHelp) (Enter); Shift–Enter adds a line")
                .accessibilityIdentifier(agent.hasActiveRun ? "stop-codex" : "post-comment")
            }
            .controlSize(.small)
        }
        .layoutPriority(agent.visibleQuestionSessions.contains(where: \.showsQuestionForm) ? 1 : 0)
        .onChange(of: agent.latestRun?.status) { _, status in
            guard let status, !status.isActive else { return }
            Task { await session.loadMessages(after: session.pageAfter) }
        }
        .task(id: agent.latestRun.map { "\($0.runId)/\($0.questionRequest?.requestId ?? "")/\($0.status)" }) {
            if let run = agent.latestRun { await agent.loadQuestion(for: run) }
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
