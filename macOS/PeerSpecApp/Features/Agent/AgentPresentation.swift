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
    /// The application's change feed, shared with the activity and run presentations this object creates.
    let changes: WorkbenchChanges
    /// The window's recovery blockers, shared by every specification, project and discussion surface that shows them.
    let recovery: RecoveryBlockers
    private var editingActivities: [String: EditingActivityPresentation] = [:]

    func editingActivity(for specificationID: String) -> EditingActivityPresentation {
        if let saved = editingActivities[specificationID] { return saved }
        let activity = EditingActivityPresentation(workbench: workbench, changes: changes, specificationID: specificationID)
        activity.sourceDidChange = sourceDidChange
        activity.openOrigin = openEditingOrigin
        activity.models = models
        editingActivities[specificationID] = activity
        return activity
    }
    func prepareEditingActivitiesToClose() async -> Bool {
        var saved = true
        for activity in editingActivities.values { if !(await activity.prepareToClose()) { saved = false } }
        return saved
    }
    /// Reconciles displayed queue and mode state after an explicit review decision, without polling history.
    func refreshEditingActivity(for specificationID: String) async {
        await editingActivities[specificationID]?.refresh()
    }
    func cancelEditingActivitiesClosing() { editingActivities.values.forEach { $0.cancelClose() } }
    @Published private(set) var setup: AgentSetup?
    @Published private(set) var isDiscovering = false
    @Published private(set) var isConfiguring = false
    @Published var executablePath = ""
    @Published var defaultModelID = ""
    @Published private(set) var defaultModelProvider: ProviderKind = .codex
    @Published var defaultReasoningEffort = ""
    @Published var diagramRepairModelID = ""
    @Published private(set) var diagramRepairModelProvider: ProviderKind = .codex
    @Published var diagramRepairReasoningEffort = ""
    @Published var modelID = ""
    @Published private(set) var modelProvider: ProviderKind = .codex
    @Published private(set) var codexSettings: CodexSettings?
    @Published private(set) var claudeSettings: ClaudeCodeSettings?
    @Published var reasoningEffort = ""
    @Published var mcpServersEnabled = true
    @Published var pluginsEnabled = true
    @Published var skillsEnabled = true
    @Published var debugDiagnostics = false
    @Published private(set) var editingOptions: EditingOptions?
    @Published private(set) var automaticallyApplyEdits = false
    @Published private(set) var editPreferencesLoaded = false
    @Published private(set) var isSavingEditPreferences = false
    @Published private(set) var editPreferencesFailure: String?
    @Published var failure: String?

    var openEditingOrigin: @MainActor (String) async throws -> Void = { _ in throw WorkbenchError.unavailable("Originating chat is unavailable.") }
    var sourceDidChange: @MainActor (String, Set<String>) -> Void = { _, _ in }
    init(workbench: Workbench, changes: WorkbenchChanges) {
        self.workbench = workbench
        self.changes = changes
        recovery = RecoveryBlockers(workbench: workbench, changes: changes)
        changes.observe(owner: self, ChangeHandlers(
            settings: { [weak self] area in
                if area == .agent { self?.providerSettingsRefresh.request() }
            },
            resync: { [weak self] in self?.providerSettingsRefresh.request() }
        ))
    }

    private lazy var providerSettingsRefresh = CoalescedRefresh { [weak self] in
        await self?.reloadProviderInstallations()
    }

    /// Reads switches without replacing unsaved model choices or starting discovery.
    private func reloadProviderInstallations() async {
        do {
            codexSettings = try await workbench.codexSettings()
            claudeSettings = try await workbench.claudeCodeSettings()
            editingActivities.values.forEach { $0.models = models }
            providerRevision &+= 1
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
    }

    /// Creates an independent settings draft without contacting the provider.
    func makePromptSettings() -> PromptSettings { PromptSettings(workbench: workbench) }

    func makeRefinementSettings(specificationID: String?) -> RefinementSettings {
        RefinementSettings(workbench: workbench, specificationID: specificationID)
    }

    /// Saves only the named provider. Checking the installation is a separate explicit discovery action.
    func saveProviderInstallation(_ provider: ProviderKind, enabled: Bool, path: String) async -> Bool {
        guard !isConfiguring, !isDiscovering else { return false }
        isConfiguring = true
        defer { isConfiguring = false }
        do {
            let executablePath = path.isEmpty ? nil : path
            switch provider {
            case .codex:
                let value = CodexSettings(enabled: enabled, executablePath: executablePath)
                try await workbench.saveCodexSettings(settings: value)
                codexSettings = value
            case .claudeCode:
                let value = ClaudeCodeSettings(enabled: enabled, executablePath: executablePath)
                try await workbench.saveClaudeCodeSettings(settings: value)
                claudeSettings = value
            }
            failure = nil
            providerRevision &+= 1
            return true
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }

    /// Restores local selections before startup discovery contacts Codex for model metadata.
    func loadConfiguration() async {
        do {
            codexSettings = try await workbench.codexSettings()
            claudeSettings = try await workbench.claudeCodeSettings()
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
        do {
            editingOptions = try await workbench.editingOptions()
            automaticallyApplyEdits = try await workbench.agentEditPreferences().automaticallyApply
            editPreferencesLoaded = true
            editPreferencesFailure = nil
        } catch { editPreferencesFailure = WorkbenchErrorPresentation.describe(error) }
        do {
            let defaults = try await workbench.inlineChatDefaults()
            defaultModelID = defaults?.model.modelId ?? ""
            defaultModelProvider = defaults?.model.provider ?? .codex
            defaultReasoningEffort = defaults?.reasoningEffort ?? ""
            do {
                let repair = try await workbench.diagramRepairDefaults()
                diagramRepairModelID = repair?.model.modelId ?? ""
                diagramRepairModelProvider = repair?.model.provider ?? .codex
                diagramRepairReasoningEffort = repair?.reasoningEffort ?? ""
            } catch {
                failure = "Diagram repair settings: \(WorkbenchErrorPresentation.describe(error))"
            }
            let configuration = try await workbench.agentConfiguration()
            guard setup == nil, !isDiscovering, modelID.isEmpty, let configuration else { return }
            executablePath = configuration.executablePath
            modelID = (defaults?.model ?? configuration.model).modelId
            modelProvider = (defaults?.model ?? configuration.model).provider
            reasoningEffort = defaults?.reasoningEffort ?? configuration.reasoningEffort
            mcpServersEnabled = configuration.mcpServersEnabled
            pluginsEnabled = configuration.pluginsEnabled
            skillsEnabled = configuration.skillsEnabled
            debugDiagnostics = configuration.debugDiagnostics
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Publishes approval only after its independent personal settings file has been saved.
    func saveAutomaticEditApproval(_ enabled: Bool) async {
        guard editPreferencesLoaded, !isSavingEditPreferences else { return }
        isSavingEditPreferences = true
        defer { isSavingEditPreferences = false }
        do {
            try await workbench.saveAgentEditPreferences(preferences: AgentEditPreferences(automaticallyApply: enabled))
            automaticallyApplyEdits = enabled
            editPreferencesFailure = nil
        } catch { editPreferencesFailure = WorkbenchErrorPresentation.describe(error) }
    }

    /// Publishes the complete worker draft only after persistence; failure retains the saved options.
    @discardableResult
    func saveEditingOptions(_ value: EditingOptions) async -> Bool {
        guard !isSavingEditPreferences else { return false }
        isSavingEditPreferences = true
        defer { isSavingEditPreferences = false }
        do {
            try await workbench.saveEditingOptions(options: value)
            editingOptions = value
            providerRevision &+= 1
            editPreferencesFailure = nil
            return true
        } catch {
            editPreferencesFailure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }

    /// Saves one independent provider preference without committing unsaved discussion defaults.
    /// Existing model/reasoning selections and other persisted capabilities remain authoritative.
    func saveProviderPreference(mcpServers: Bool? = nil, plugins: Bool? = nil,
                                skills: Bool? = nil, diagnostics: Bool? = nil) async {
        guard !isConfiguring, !isDiscovering else { return }
        isConfiguring = true
        defer { isConfiguring = false }
        do {
            guard var configuration = try await workbench.agentConfiguration() else {
                throw WorkbenchError.invalidInput("Save a default model and reasoning in Inline chat before changing provider preferences.")
            }
            if let mcpServers { configuration.mcpServersEnabled = mcpServers }
            if let plugins { configuration.pluginsEnabled = plugins }
            if let skills { configuration.skillsEnabled = skills }
            if let diagnostics { configuration.debugDiagnostics = diagnostics }
            try await workbench.configureAgent(configuration: configuration)
            mcpServersEnabled = configuration.mcpServersEnabled
            pluginsEnabled = configuration.pluginsEnabled
            skillsEnabled = configuration.skillsEnabled
            debugDiagnostics = configuration.debugDiagnostics
            failure = nil
            providerRevision &+= 1
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
    }

    var models: [AgentModel] { setup?.models.filter { providerEnabled($0.provider) } ?? [] }
    var modelReference: ModelRef { ModelRef(provider: modelProvider, modelId: modelID) }
    var defaultModelReference: ModelRef { ModelRef(provider: defaultModelProvider, modelId: defaultModelID) }
    var diagramRepairModelReference: ModelRef { ModelRef(provider: diagramRepairModelProvider, modelId: diagramRepairModelID) }
    var selectedModel: AgentModel? { models.first { $0.reference == modelReference } }
    func providerEnabled(_ provider: ProviderKind) -> Bool {
        switch provider {
        case .codex: codexSettings?.enabled == true
        case .claudeCode: claudeSettings?.enabled == true
        }
    }
    var supportedEfforts: [String] { selectedModel?.reasoningEfforts ?? [] }
    /// What this object itself is doing that holds a send back. Whether the provider and the chosen model can
    /// take a send is the core's answer (`composer_state`, or the admission itself), never decided here.
    var sendBlockedReason: String? {
        if isDiscovering { return "Loading available agent models…" }
        if isConfiguring { return "Saving agent settings…" }
        return nil
    }

    /// Bumped after every change a composer's send readiness depends on: discovery, saved provider settings and
    /// the saved worker options. Composers re-read the core's `composer_state` when it changes.
    @Published private(set) var providerRevision = 0

    /// Startup and the native refresh action discover metadata without starting a provider turn.
    func discover() {
        guard !isDiscovering else { return }
        isDiscovering = true
        Task {
            defer { isDiscovering = false }
            do {
                let result = try await workbench.perform { id in try await workbench.discoverAgent(operationId: id) }
                setup = result
                editingActivities.values.forEach { $0.models = models }
                executablePath = result.configuration?.executablePath ?? result.executablePath
                if modelID.isEmpty {
                    modelID = defaultModelID.isEmpty ? (result.configuration?.model.modelId ?? "") : defaultModelID
                    modelProvider = defaultModelID.isEmpty ? (result.configuration?.model.provider ?? .codex) : defaultModelProvider
                    reasoningEffort = defaultModelID.isEmpty ? (result.configuration?.reasoningEffort ?? "") : defaultReasoningEffort
                }
                if defaultModelID.isEmpty {
                    defaultModelID = modelID
                    defaultModelProvider = modelProvider
                    defaultReasoningEffort = reasoningEffort
                }
                mcpServersEnabled = result.configuration?.mcpServersEnabled ?? true
                pluginsEnabled = result.configuration?.pluginsEnabled ?? true
                skillsEnabled = result.configuration?.skillsEnabled ?? true
                debugDiagnostics = result.configuration?.debugDiagnostics ?? false
                failure = result.diagnostic
                providerRevision &+= 1
            } catch {
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }

    func selectModel(_ id: String) {
        guard let model = models.model(for: id) else { return }
        modelID = model.id
        modelProvider = model.provider
        if !supportedEfforts.contains(reasoningEffort) {
            reasoningEffort = selectedModel?.defaultReasoningEffort ?? ""
        }
    }

    var defaultSupportedEfforts: [String] {
        models.first { $0.reference == defaultModelReference }?.reasoningEfforts ?? []
    }

    func selectDefaultModel(_ id: String) {
        guard let model = models.model(for: id) else { return }
        defaultModelID = model.id
        defaultModelProvider = model.provider
        if !defaultSupportedEfforts.contains(defaultReasoningEffort) {
            defaultReasoningEffort = model.defaultReasoningEffort
        }
    }

    var diagramRepairEfforts: [String] {
        models.first { $0.reference == diagramRepairModelReference }?.reasoningEfforts ?? []
    }

    func selectDiagramRepairModel(_ id: String) {
        guard let model = models.model(for: id) else { return }
        diagramRepairModelID = model.id
        diagramRepairModelProvider = model.provider
        if !diagramRepairEfforts.contains(diagramRepairReasoningEffort) {
            diagramRepairReasoningEffort = model.defaultReasoningEffort
        }
    }

    var canSaveDiagramRepairSettings: Bool {
        diagramRepairEfforts.contains(diagramRepairReasoningEffort) && !isDiscovering && !isConfiguring
    }

    /// Returns success only after the local write completes; rejected or failed saves retain the draft and report failure.
    func saveDiagramRepairSettings() async -> Bool {
        guard canSaveDiagramRepairSettings else { return false }
        do {
            try await workbench.saveDiagramRepairDefaults(defaults: InlineChatDefaults(
                model: diagramRepairModelReference, reasoningEffort: diagramRepairReasoningEffort
            ))
            failure = nil
            return true
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }

    var canSaveProviderSettings: Bool {
        providerEnabled(defaultModelProvider) && defaultSupportedEfforts.contains(defaultReasoningEffort)
            && !isConfiguring && !isDiscovering
    }

    /// Saves startup defaults separately from temporary selections made in a composer.
    func saveProviderSettings() async -> Bool {
        guard canSaveProviderSettings else { return false }
        let defaults = InlineChatDefaults(model: defaultModelReference, reasoningEffort: defaultReasoningEffort)
        let previousModel = modelID
        let previousProvider = modelProvider
        let previousEffort = reasoningEffort
        modelID = defaults.model.modelId
        modelProvider = defaults.model.provider
        reasoningEffort = defaults.reasoningEffort
        guard await configure() else {
            modelID = previousModel
            modelProvider = previousProvider
            reasoningEffort = previousEffort
            return false
        }
        do {
            try await workbench.saveInlineChatDefaults(defaults: defaults)
            providerRevision &+= 1
            return true
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }

    /// Stores the exact model and effort the caller validated against the discovered models. It never replaces a choice.
    func configure(selection: InlineChatDefaults? = nil) async -> Bool {
        let selection = selection ?? InlineChatDefaults(model: modelReference, reasoningEffort: reasoningEffort)
        guard !isDiscovering, !isConfiguring else { return false }
        isConfiguring = true
        defer { isConfiguring = false }
        do {
            try await workbench.configureAgent(configuration: AgentConfiguration(
                executablePath: executablePath,
                model: selection.model,
                reasoningEffort: selection.reasoningEffort,
                mcpServersEnabled: mcpServersEnabled,
                pluginsEnabled: pluginsEnabled,
                skillsEnabled: skillsEnabled,
                debugDiagnostics: debugDiagnostics
            ))
            failure = nil
            providerRevision &+= 1
            return true
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }
}

/// Owns one conversation's run snapshots independently of navigation. Run changes arrive as core change
/// notices; each re-reads the named run, so no timer drives progress and a failed read never stops updates.
@MainActor
final class AgentRunPresentation: ObservableObject {
    private let workbench: Workbench
    @Published private(set) var runs: [AgentRun] = []
    @Published private(set) var isStarting = false
    @Published private(set) var visibleQuestionSessions: [AgentQuestionSession] = []
    var questionSession: AgentQuestionSession? { visibleQuestionSessions.last }
    @Published private(set) var actionOutcomes: [String: AgentActionOutcome] = [:]
    @Published var failure: String?
    var didComplete: (@MainActor (AgentRun, AgentActionOutcome) -> Void)?
    private var observedRunIDs: Set<String> = []
    private var loadingOutcomeIDs: Set<String> = []
    private var questionSessions: [String: AgentQuestionSession] = [:]
    private var conversationID: String?
    /// Runs a change notice named since the last read, drained one at a time so reads never overtake each other.
    private var staleRunIDs: Set<String> = []
    private lazy var runRefresh = CoalescedRefresh { [weak self] in
        guard let self else { return }
        while let runID = staleRunIDs.popFirst() { await refreshRun(runID) }
    }
    /// Re-reads the conversation's run list when the editing queue shows a run this presentation has not seen.
    private lazy var runListRefresh = CoalescedRefresh { [weak self] in await self?.reloadRuns() }
    /// The runs the specification's Single worker executes, as the core marks them. The discussion's own runs
    /// are the others; only those drive the composer's Stop and steering behavior.
    private var workerRunIDs: Set<String> = []

    init(workbench: Workbench, changes: WorkbenchChanges) {
        self.workbench = workbench
        changes.observe(owner: self, ChangeHandlers(
            run: { [weak self] runID in self?.runDidChange(runID) },
            resync: { [weak self] in self?.resynchronize() }
        ))
    }

    var editingActivity: EditingActivityPresentation?
    /// The discussion's own turn in progress; a worker's run is never it.
    var activeRun: AgentRun? { runs.first { $0.status.isActive && !workerRunIDs.contains($0.runId) } }
    /// The discussion's own newest run of any status.
    var latestRun: AgentRun? { runs.first { !workerRunIDs.contains($0.runId) } }
    var hasActiveRun: Bool { activeRun != nil }

    /// Reads the conversation's runs, newest first, with the core's marking of the worker's runs. Both are
    /// published together so no state shows a worker's run as the discussion's own.
    private func readRuns(conversationID: String) async throws {
        let summaries = try await workbench.listAgentRunSummaries(conversationId: conversationID)
        workerRunIDs = Set(summaries.filter(\.isWorkerRun).map(\.run.runId))
        runs = summaries.map(\.run)
    }

    private func reloadRuns() async {
        guard let conversationID else { return }
        do {
            try await readRuns(conversationID: conversationID)
            failure = nil
            for run in runs where observedRunIDs.contains(run.runId) && !run.status.isActive && run.status != .queued {
                await loadActionOutcome(for: run)
            }
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    func outcome(for run: AgentRun) -> AgentActionOutcome? { actionOutcomes[run.runId] }
    func clearFailure() { failure = nil }

    /// Queue revisions expose admission and settlement transitions; run notices then keep each turn current.
    func observeEditingQueue(conversationID: String?) {
        guard let conversationID, let jobs = editingActivity?.snapshot?.jobs else { return }
        var runsChanged = false
        for job in jobs where job.conversationId == conversationID {
            let retained = runs.first { $0.runId == job.run.runId }
            guard retained?.status != job.run.status || retained == nil else { continue }
            if job.run.status.isActive || job.run.status == .queued { observedRunIDs.insert(job.run.runId) }
            runsChanged = true
        }
        // The core marks which of the conversation's runs a Single worker executes, so the list is re-read
        // rather than merging a run whose ownership is unknown.
        if runsChanged { runListRefresh.request() }
    }

    func load(conversationID: String) async {
        self.conversationID = conversationID
        do {
            await editingActivity?.refresh()
            try await readRuns(conversationID: conversationID)
            observedRunIDs.formUnion(runs.filter { $0.status.isActive }.map(\.runId))
            failure = nil
            // A notice for one of these runs may have been handled before the list was read.
            for run in runs where run.status.isActive || run.status == .queued { scheduleRefresh(of: run.runId) }
            if let latestRun, latestRun.status == .completed || latestRun.status == .failed {
                await loadActionOutcome(for: latestRun)
            }
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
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
            await editingActivity?.refresh()
            failure = nil
            if run.status == .completed { await loadActionOutcome(for: run) }
            return .admitted
        } catch {
            let message = WorkbenchErrorPresentation.describe(error)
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

    /// Shows the turn a committed submission started. The core already admitted it, so this only reads it; a failed
    /// read is shown and the run's own change notices keep the presentation current once it is listed.
    func adopt(runID: String) async {
        do {
            let run = try await workbench.agentRun(runId: runID)
            observedRunIDs.insert(run.runId)
            merge(run)
            failure = nil
            if run.status == .completed { await loadActionOutcome(for: run) }
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
        }
        await editingActivity?.refresh()
    }

    /// Requests the stop and returns at once: the core settles the run on its worker and announces the outcome
    /// as a run change, which updates `runs`.
    func stop() {
        guard let run = activeRun else { return }
        Task {
            do {
                merge(try await workbench.stopAgent(runId: run.runId))
                await editingActivity?.refresh()
                failure = nil
            } catch {
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }

    /// Replaces continuity without starting a turn. Refresh the originating snapshot after acknowledgement:
    /// the core's continuity reset does not publish a discussion change notice.
    func resetContext(conversationID: String, didReset: @escaping @MainActor () async -> Void = {}) {
        guard !hasActiveRun else { return }
        Task {
            do {
                try await workbench.resetAgentContext(conversationId: conversationID)
                failure = nil
                await didReset()
            } catch {
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }

    /// Reading a retained question never restarts its provider or submits its saved input.
    func loadQuestion(for run: AgentRun) async {
        do {
            let drafts = try await workbench.listAgentQuestionDrafts(runId: run.runId)
            guard let latest = latestRun, latest.runId == run.runId else { return }
            visibleQuestionSessions = drafts.map { draft in
                let key = "\(draft.runId)/\(draft.request.requestId)"
                let session = questionSessions[key] ?? AgentQuestionSession(workbench: workbench, draft: draft, run: latest)
                session.refresh(draft: draft, run: latest)
                questionSessions[key] = session
                return session
            }
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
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

    /// A notice names a run only when its snapshot changed; runs this conversation does not show are ignored.
    private func runDidChange(_ runID: String) {
        guard runs.contains(where: { $0.runId == runID }) else { return }
        scheduleRefresh(of: runID)
    }

    /// Notices were missed, so every run of the conversation may have changed.
    private func resynchronize() {
        guard let conversationID else { return }
        Task { await load(conversationID: conversationID) }
    }

    private func scheduleRefresh(of runID: String) {
        staleRunIDs.insert(runID)
        runRefresh.request()
    }

    /// Re-reads one run and its retained questions. A failed read is shown and the next notice reads again.
    private func refreshRun(_ runID: String) async {
        do {
            let refreshed = try await workbench.agentRun(runId: runID)
            merge(refreshed)
            await loadQuestion(for: refreshed)
            guard !refreshed.status.isActive, refreshed.status != .queued else { return }
            await editingActivity?.refresh()
            await loadActionOutcome(for: refreshed)
            try await readRuns(conversationID: refreshed.conversationId)
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    private func merge(_ run: AgentRun) {
        if let index = runs.firstIndex(where: { $0.runId == run.runId }) {
            runs[index] = run
        } else {
            runs.insert(run, at: 0)
            // The notice that announced a newer snapshot may have been handled before this run was shown.
            if run.status.isActive || run.status == .queued { scheduleRefresh(of: run.runId) }
        }
        for session in questionSessions.values where session.saved.runId == run.runId {
            session.update(run: run)
        }
    }

    /// Reads this run's published evidence, including an answer retained after automatic application failed.
    private func loadActionOutcome(for run: AgentRun) async {
        guard run.status == .completed || run.status == .failed,
              loadingOutcomeIDs.insert(run.runId).inserted else { return }
        defer { loadingOutcomeIDs.remove(run.runId) }
        do {
            let action = try await workbench.agentAction(runId: run.runId)
            let proposal = action.intent == .requestEdit
                ? try await workbench.agentRunProposal(runId: run.runId)
                : nil
            let outcome = AgentActionOutcome(action: action, proposal: proposal)
            actionOutcomes[run.runId] = outcome
            if observedRunIDs.remove(run.runId) != nil { didComplete?(run, outcome) }
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }
}
