import SwiftUI

/// Independent native settings draft; core owns persistence and execution uses its saved snapshot.
@MainActor
final class RefinementSettings: ObservableObject {
    private let workbench: Workbench
    let specificationID: String?
    @Published var instructions = ""
    @Published var modelID = ""
    @Published private(set) var modelProvider: ProviderKind = .codex
    var modelReference: ModelRef { ModelRef(provider: modelProvider, modelId: modelID) }
    @Published var effort = ""
    @Published private(set) var isLoaded = false
    @Published private(set) var isBusy = false
    @Published private(set) var failure: String?

    init(workbench: Workbench, specificationID: String?) {
        self.workbench = workbench
        self.specificationID = specificationID
    }

    func load() async {
        guard !isLoaded, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            let value = try await workbench.promptRefinementSettings()
            instructions = value.instructions
            modelID = value.model?.model.modelId ?? ""
            modelProvider = value.model?.model.provider ?? .codex
            effort = value.model?.reasoningEffort ?? ""
            isLoaded = true
            failure = nil
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
    }

    /// Cancelling the calling task cancels the core's discovery operation.
    func discoverSkills() async throws -> SkillCatalog {
        try await workbench.perform { id in
            try await workbench.discoverRefinementSkills(operationId: id, specificationId: specificationID)
        }
    }

    /// Orders discovered skills for a completion query with the core's ranking.
    func rankSkills(_ skills: [AgentSkill], _ query: String) async throws -> [AgentSkill] {
        try await workbench.rankSkills(skills: skills, query: query)
    }

    var skillCompletion: SkillCompletionSource {
        SkillCompletionSource(discover: discoverSkills, rank: rankSkills)
    }

    func selectModel(_ id: String, models: [AgentModel]) {
        guard let model = models.model(for: id) else { return }
        modelID = model.id
        modelProvider = model.provider
        if !model.reasoningEfforts.contains(effort) {
            effort = model.defaultReasoningEffort
        }
    }

    /// Save is local and works offline for an existing model selection; availability is checked at execution.
    func save() async -> Bool {
        guard isLoaded, !isBusy else { return false }
        isBusy = true
        defer { isBusy = false }
        do {
            guard !modelID.isEmpty, !effort.isEmpty else {
                throw WorkbenchError.invalidInput("Choose a model and reasoning effort for refinement.")
            }
            try await workbench.savePromptRefinementSettings(settings: PromptRefinementSettings(
                instructions: instructions, model: InlineChatDefaults(model: modelReference, reasoningEffort: effort)))
            failure = nil
            return true
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }
}

/// Uses the same native skill-aware editor as discussions, with one model choice for every session.
struct RefinementSettingsView: View {
    @StateObject var settings: RefinementSettings
    @ObservedObject var agentSettings: AgentSettings
    @Environment(\.dismiss) private var dismiss

    private var models: [AgentModel] { agentSettings.models.filter { $0.provider == .codex } }
    private var efforts: [String] { models.first { $0.reference == settings.modelReference }?.reasoningEfforts ?? [] }
    private var promptHelp: String {
        "Type $ to select skills. Use {{comment}} to place the draft, or leave it out to append the draft once at the end. Project skills must be available in the discussion being refined. These settings apply to every discussion."
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Prompt refiner").font(.title2.bold())
            HStack(spacing: 6) {
                Text("Prompt").font(.headline)
                InfoHelp("Prompt help", details: promptHelp)
            }
            SkillMessageInput(text: $settings.instructions, isEnabled: settings.isLoaded && !settings.isBusy,
                              submitsOnReturn: false,
                              send: {}, skills: settings.skillCompletion)
                .accessibilityLabel("Prompt refiner instructions")
            SettingsPicker("Model", selection: Binding(get: { settings.modelID.isEmpty ? "" : settings.modelReference.selectionID }, set: { settings.selectModel($0, models: models) })) {
                Text("Choose a model").tag("")
                if !settings.modelID.isEmpty && !models.contains(where: { $0.reference == settings.modelReference }) {
                    Text("\(settings.modelID) (saved)").tag(settings.modelReference.selectionID)
                }
                ForEach(models, id: \.selectionID) { Text($0.displayName).tag($0.selectionID) }
            }.accessibilityIdentifier("refinement-model")
            SettingsPicker("Reasoning", selection: $settings.effort) {
                if settings.effort.isEmpty { Text("Choose reasoning").tag("") }
                if !settings.effort.isEmpty && !efforts.contains(settings.effort) {
                    Text("\(settings.effort.capitalized) (saved)").tag(settings.effort)
                }
                ForEach(efforts, id: \.self) { Text($0.capitalized).tag($0) }
            }.accessibilityIdentifier("refinement-reasoning")
            Button(agentSettings.isDiscovering ? "Loading models…" : "Refresh models") { agentSettings.discover() }
                .disabled(agentSettings.isDiscovering || agentSettings.isConfiguring)
            if let failure = settings.failure ?? agentSettings.failure {
                InlineNotice(message: failure)
            }
            HStack {
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                if !settings.isLoaded {
                    Button("Retry loading") { Task { await settings.load() } }
                }
                Spacer()
                if settings.isBusy { ProgressView().controlSize(.small) }
                Button("Save") { Task { if await settings.save() { dismiss() } } }
                    .keyboardShortcut(.defaultAction).buttonStyle(.borderedProminent)
                    .disabled(!settings.isLoaded || settings.isBusy || settings.modelID.isEmpty || settings.effort.isEmpty)
                    .accessibilityIdentifier("save-refinement-settings")
            }.disabled(settings.isBusy)
        }
        .padding(24).frame(width: 580)
        .task { await settings.load() }
    }
}
