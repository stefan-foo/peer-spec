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

    private var canAskAgent: Bool { session.canStartAgentAction && settings.canAsk }
    private var canRequestEdit: Bool { canAskAgent }

    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 6 : 8) {
            if let failure = settings.failure { Text(failure).foregroundStyle(.red).textSelection(.enabled) }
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
                if let question = agent.questionSession, question.saved.runId == run.runId {
                    AgentQuestionForm(session: question, stop: { agent.stop() })
                        .disabled(session.isClosing)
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
            HumanMessageComposer(text: Binding(
                get: { session.body },
                set: { if !session.isClosing && !session.isPosting { session.body = $0 } }
            ), isEnabled: !session.isPosting && !session.isClosing, focusRequest: session.composerFocus) { session.postComment() }
                .fixedSize(horizontal: false, vertical: true)
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .stroke(Color(nsColor: .separatorColor).opacity(0.75))
                }
                .accessibilityLabel("Comment")
            HStack(spacing: 6) {
                if session.hasActionableComment {
                    Button("Ask agent") { session.requestAnswer() }
                        .buttonStyle(.bordered)
                        .disabled(!canAskAgent)
                        .help("Uses the posted discussion; unsent draft is excluded")
                        .accessibilityIdentifier("ask-agent")
                    Button("Request edit") { session.requestEdit() }
                        .buttonStyle(.bordered)
                        .disabled(!canRequestEdit)
                        .help("Uses the posted discussion; unsent draft is excluded")
                        .accessibilityIdentifier("request-edit")
                }
                AgentControls(settings: settings, presentation: agent)
                    .disabled(session.isClosing || session.isAdmittingAgentAction)
                Spacer(minLength: 0)
                Button { session.postComment() } label: {
                    Label("Post comment", systemImage: "arrow.up").labelStyle(.iconOnly)
                }
                .buttonStyle(.borderedProminent).disabled(!session.canSend)
                .help("Post comment (Enter); Shift–Enter adds a line")
                .accessibilityIdentifier("post-comment")
            }
            .controlSize(.small)
        }
        .onChange(of: agent.latestRun?.status) { _, status in
            guard let status, !status.isActive else { return }
            Task { await session.loadMessages(after: session.pageAfter) }
        }
        .task(id: agent.latestRun.map { "\($0.runId)/\($0.questionRequest?.requestId ?? "")/\($0.status)" }) {
            if let run = agent.latestRun { await agent.loadQuestion(for: run) }
        }
    }

}
