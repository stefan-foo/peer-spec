import SwiftUI

/// Distinguishes a confirmed run from a definitive refusal and an admission whose durable outcome is unknown.
enum AgentActionAdmission {
    case admitted
    case refused(String)
    case uncertain(String)
}

/// Read-only result attribution for one completed explicit agent action.
struct AgentActionOutcome {
    let action: AgentAction
    let proposal: ProposalSummary?
}

/// Holds startup-discovered provider choices and persists the configuration selected for an explicit action.
@MainActor
final class AgentSettings: ObservableObject {
    private let workbench: Workbench
    @Published private(set) var setup: AgentSetup?
    @Published private(set) var isDiscovering = false
    @Published private(set) var isConfiguring = false
    @Published var executablePath = ""
    @Published var modelID = ""
    @Published var reasoningEffort = ""
    @Published var failure: String?

    init(workbench: Workbench) { self.workbench = workbench }

    /// Restores local selections before startup discovery contacts Codex for model metadata.
    func loadConfiguration() async {
        do {
            let configuration = try await workbench.agentConfiguration()
            guard setup == nil, !isDiscovering, modelID.isEmpty, let configuration else { return }
            executablePath = configuration.executablePath
            modelID = configuration.model
            reasoningEffort = configuration.reasoningEffort
        } catch {
            failure = error.localizedDescription
        }
    }

    var selectedModel: AgentModel? { setup?.models.first { $0.id == modelID } }
    var supportedEfforts: [String] { selectedModel?.reasoningEfforts ?? [] }
    var canAsk: Bool {
        setup?.available == true && selectedModel != nil && supportedEfforts.contains(reasoningEffort) && !isConfiguring && !isDiscovering
    }

    /// Startup and the native refresh action discover metadata without starting a provider turn.
    func discover() {
        guard !isDiscovering else { return }
        isDiscovering = true
        Task {
            defer { isDiscovering = false }
            do {
                let result = try await workbench.discoverAgent()
                setup = result
                executablePath = result.configuration?.executablePath ?? result.executablePath
                modelID = result.configuration?.model ?? ""
                reasoningEffort = result.configuration?.reasoningEffort ?? ""
                failure = result.diagnostic
            } catch {
                failure = error.localizedDescription
            }
        }
    }

    func selectModel(_ id: String) {
        modelID = id
        if !supportedEfforts.contains(reasoningEffort) {
            reasoningEffort = selectedModel?.defaultReasoningEffort ?? ""
        }
    }

    /// Stores the exact advertised model and effort. It never replaces an unavailable choice.
    func configure() async -> Bool {
        guard canAsk, !isConfiguring else { return false }
        isConfiguring = true
        defer { isConfiguring = false }
        do {
            try await workbench.configureAgent(configuration: AgentConfiguration(
                executablePath: executablePath,
                model: modelID,
                reasoningEffort: reasoningEffort
            ))
            failure = nil
            return true
        } catch {
            failure = error.localizedDescription
            return false
        }
    }
}

/// Owns one conversation's run snapshots and bounded polling task independently of navigation.
@MainActor
final class AgentRunPresentation: ObservableObject {
    private let workbench: Workbench
    @Published private(set) var runs: [AgentRun] = []
    @Published private(set) var isStarting = false
    @Published private(set) var questionSession: AgentQuestionSession?
    @Published private(set) var actionOutcomes: [String: AgentActionOutcome] = [:]
    @Published var failure: String?
    var didComplete: (@MainActor (AgentRun, AgentActionOutcome) -> Void)?
    private var observedRunIDs: Set<String> = []
    private var pollTask: Task<Void, Never>?
    private var questionSessions: [String: AgentQuestionSession] = [:]

    init(workbench: Workbench) { self.workbench = workbench }

    deinit { pollTask?.cancel() }

    var activeRun: AgentRun? { runs.first { $0.status.isActive } }
    var latestRun: AgentRun? { runs.first }
    var hasActiveRun: Bool { activeRun != nil }

    func outcome(for run: AgentRun) -> AgentActionOutcome? { actionOutcomes[run.runId] }
    func clearFailure() { failure = nil }

    func load(conversationID: String) async {
        do {
            runs = try await workbench.listAgentRuns(conversationId: conversationID)
            observedRunIDs.formUnion(runs.filter { $0.status.isActive }.map(\.runId))
            failure = nil
            ensurePolling()
            if let latestRun, latestRun.status == .completed {
                await loadActionOutcome(for: latestRun)
            }
        } catch {
            failure = error.localizedDescription
        }
    }

    /// Admits one immutable action captured by the conversation UI. The caller owns the captured message
    /// and displayed version, so this method never rereads or substitutes a newer discussion state.
    func beginAction(
        conversationID: String,
        runID: String,
        expectedMessageVersion: Int64,
        triggerMessageID: String,
        intent: AgentActionIntent,
        refinementProposalID: String?
    ) async -> AgentActionAdmission {
        guard !isStarting else { return .uncertain("Another agent action is still being admitted.") }
        isStarting = true
        defer { isStarting = false }
        do {
            let run = try await workbench.beginAgentAction(
                conversationId: conversationID,
                runId: runID,
                expectedMessageVersion: expectedMessageVersion,
                triggerMessageId: triggerMessageID,
                intent: intent,
                refinementProposalId: refinementProposalID
            )
            observedRunIDs.insert(run.runId)
            merge(run)
            failure = nil
            ensurePolling()
            if run.status == .completed { await loadActionOutcome(for: run) }
            return .admitted
        } catch {
            let message = error.localizedDescription
            do {
                if try await workbench.findAgentRun(runId: runID) != nil {
                    // A persisted identity may be the exact admission; retrying the same request is the only
                    // operation that validates every captured field, including its refinement predecessor.
                    failure = message
                    return .uncertain(message)
                }
                failure = message
                return .refused(message)
            } catch {
                // No authoritative absence means the original identity remains retry-only.
                failure = message
                return .uncertain(message)
            }
        }
    }

    func stop() {
        guard let run = activeRun else { return }
        Task {
            do {
                merge(try await workbench.stopAgent(runId: run.runId))
                failure = nil
            } catch {
                failure = error.localizedDescription
            }
        }
    }

    func resetContext(conversationID: String) {
        guard !hasActiveRun else { return }
        Task {
            do {
                try await workbench.resetAgentContext(conversationId: conversationID)
                failure = nil
            } catch {
                failure = error.localizedDescription
            }
        }
    }

    /// Reading a retained question never restarts its provider or submits its saved input.
    func loadQuestion(for run: AgentRun) async {
        do {
            let draft = try await workbench.latestAgentQuestionDraft(runId: run.runId)
            guard let latest = latestRun, latest.runId == run.runId else { return }
            guard let draft else { questionSession = nil; return }
            let key = "\(draft.runId)/\(draft.request.requestId)"
            let session = questionSessions[key] ?? AgentQuestionSession(workbench: workbench, draft: draft, run: latest)
            session.update(run: latest)
            questionSessions[key] = session
            questionSession = session
        } catch { failure = error.localizedDescription }
    }

    func beginClosingQuestions() { questionSessions.values.forEach { $0.beginClosing() } }
    func cancelClosingQuestions() { questionSessions.values.forEach { $0.cancelClose() } }

    func flushQuestionDrafts() async -> Bool {
        var savedAll = true
        for session in questionSessions.values {
            if !(await session.prepareToClose()) { savedAll = false }
        }
        return savedAll
    }

    func stopAll() async {
        guard hasActiveRun else { return }
        do {
            try await workbench.stopAllAgents()
            for index in runs.indices where runs[index].status.isActive {
                runs[index] = try await workbench.agentRun(runId: runs[index].runId)
            }
        } catch {
            failure = error.localizedDescription
        }
    }

    private func ensurePolling() {
        guard activeRun != nil, pollTask == nil else { return }
        pollTask = Task { [weak self] in
            defer { self?.pollTask = nil }
            while !Task.isCancelled {
                guard let self, let run = self.activeRun else { return }
                do {
                    try await Task.sleep(for: .milliseconds(300))
                    let refreshed = try await self.workbench.agentRun(runId: run.runId)
                    self.merge(refreshed)
                    if !refreshed.status.isActive {
                        await self.loadActionOutcome(for: refreshed)
                        return
                    }
                } catch is CancellationError {
                    return
                } catch {
                    self.failure = error.localizedDescription
                    return
                }
            }
        }
    }

    private func merge(_ run: AgentRun) {
        if let index = runs.firstIndex(where: { $0.runId == run.runId }) {
            runs[index] = run
        } else {
            runs.insert(run, at: 0)
        }
        for session in questionSessions.values where session.saved.runId == run.runId {
            session.update(run: run)
        }
    }

    /// Reads only the result published by this completed run; it never substitutes the conversation's latest proposal.
    private func loadActionOutcome(for run: AgentRun) async {
        guard run.status == .completed else { return }
        do {
            guard let action = try await workbench.agentAction(runId: run.runId) else { return }
            let proposal = action.intent == .requestEdit
                ? try await workbench.agentRunProposal(runId: run.runId)
                : nil
            let outcome = AgentActionOutcome(action: action, proposal: proposal)
            actionOutcomes[run.runId] = outcome
            if observedRunIDs.remove(run.runId) != nil { didComplete?(run, outcome) }
        } catch {
            failure = error.localizedDescription
        }
    }
}
