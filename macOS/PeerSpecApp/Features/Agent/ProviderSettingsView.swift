import SwiftUI

/// Hosts app preferences in the native Settings scene using the workbench's shared state.
struct AppSettingsView: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        VStack(spacing: 0) {
            WorkbenchFailureBanner(model: model)
            Group {
                if let settings = model.conversations?.agentSettings {
                    ProviderSettingsView(settings: settings, model: model)
                } else {
                    VStack(spacing: 20) {
                        AppearanceSettingsView(preference: Binding(
                            get: { model.appearancePreference },
                            set: { model.savePreferences(appearance: $0) }
                        ))
                        .disabled(!model.preferencesLoaded || model.isSavingPreferences)
                        if let workbench = model.workbench {
                            Divider()
                            Text("Collaboration").font(.title3.weight(.semibold))
                            CollaborationSettingsView(workbench: workbench, changes: model.changes)
                        }
                        if let failure = model.catalogFailure {
                            InlineNotice(message: failure)
                        } else {
                            Text("Agent settings are loading…").foregroundStyle(.secondary)
                        }
                    }
                    .padding()
                    .frame(width: 720, height: 480)
                }
            }
        }
        .textSelection(.enabled)
    }
}

/// Groups persistent agent preferences into native navigation sections and retains drafts until saved.
struct ProviderSettingsView: View {
    @ObservedObject var settings: AgentSettings
    @ObservedObject var model: WorkbenchViewModel
    @State private var showsPromptSettings = false
    @State private var showsRefinementSettings = false
    @State private var section: Section = .appearance
    @State private var isSaving = false
    @State private var showsSavedConfirmation = false
    @State private var editingOptionsDraft: EditingOptions?

    /// Identifies the independently browsable groups in provider settings.
    private enum Section: String, CaseIterable {
        case appearance = "Appearance"
        case providers = "Providers"
        case inlineChat = "Inline chat"
        case capabilities = "Capabilities"
        case prompts = "Prompts"
        case refinement = "Prompt refiner"
        case diagramRepair = "Diagram repair"
        case diagnostics = "Diagnostics"
        case agentEdits = "Agent edits"
        case collaboration = "Collaboration"
        case storage = "Storage"

        var icon: String {
            switch self {
            case .appearance: "paintpalette"
            case .providers: "cpu"
            case .inlineChat: "bubble.left.and.bubble.right"
            case .capabilities: "puzzlepiece.extension"
            case .prompts: "text.alignleft"
            case .refinement: "wand.and.stars"
            case .diagramRepair: "wrench.and.screwdriver"
            case .diagnostics: "ladybug"
            case .agentEdits: "pencil.and.outline"
            case .collaboration: "person.2"
            case .storage: "internaldrive"
            }
        }
    }

    private var canSaveSection: Bool {
        switch section {
        case .agentEdits: editingOptionsDraft != nil && !settings.isSavingEditPreferences
        case .diagramRepair: settings.canSaveDiagramRepairSettings
        case .inlineChat: settings.canSaveProviderSettings
        default: false
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Section.allCases, id: \.self) { item in
                        Button { section = item } label: {
                            Label(item.rawValue, systemImage: item.icon)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.horizontal, 10).padding(.vertical, 9)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .background(section == item ? Color.accentColor.opacity(0.14) : .clear,
                                    in: RoundedRectangle(cornerRadius: 7))
                        .accessibilityAddTraits(section == item ? [.isSelected] : [])
                    }
                    Spacer()
                }
                .padding(12)
                .frame(width: 175)
                .background(Color.secondary.opacity(0.05))
                Divider()
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        Text(section.rawValue).font(.title3.weight(.semibold))
                        sectionContent
                        if section != .collaboration, let failure = settings.failure {
                            InlineNotice(message: failure)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(24)
                }
            }
            .disabled(isSaving)
            if section == .inlineChat || section == .diagramRepair || section == .agentEdits {
                Divider()
                HStack {
                    Spacer()
                    if isSaving {
                        ProgressView().controlSize(.small)
                        Text("Saving…").foregroundStyle(.secondary)
                    } else if showsSavedConfirmation {
                        Label("Settings saved", systemImage: "checkmark.circle.fill")
                            .foregroundStyle(.secondary)
                            .accessibilityIdentifier("settings-saved-confirmation")
                    }
                    Button("Save") {
                        isSaving = true
                        showsSavedConfirmation = false
                        Task {
                            if section == .diagramRepair {
                                showsSavedConfirmation = await settings.saveDiagramRepairSettings()
                            } else if section == .agentEdits, let editingOptionsDraft {
                                showsSavedConfirmation = await settings.saveEditingOptions(editingOptionsDraft)
                            } else {
                                showsSavedConfirmation = await settings.saveProviderSettings()
                            }
                            isSaving = false
                        }
                    }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(isSaving || !canSaveSection)
                    .accessibilityIdentifier("save-provider-settings")
                }
                .padding(16)
            }
        }
        .frame(width: 720, height: 480)
        .onAppear { if editingOptionsDraft == nil { editingOptionsDraft = settings.editingOptions } }
        .onChange(of: settings.editingOptions) { previous, current in
            if editingOptionsDraft == nil || editingOptionsDraft == previous { editingOptionsDraft = current }
        }
        .onChange(of: editingOptionsDraft) { _, _ in showsSavedConfirmation = false }
        .onChange(of: section) { _, _ in showsSavedConfirmation = false }
        .onChange(of: [settings.defaultModelID, settings.defaultReasoningEffort,
                       settings.diagramRepairModelID, settings.diagramRepairReasoningEffort,
                       settings.executablePath]) { _, _ in showsSavedConfirmation = false }
        .onChange(of: [settings.mcpServersEnabled, settings.pluginsEnabled,
                       settings.skillsEnabled, settings.debugDiagnostics]) { _, _ in showsSavedConfirmation = false }
        .sheet(isPresented: $showsPromptSettings) {
            PromptSettingsView(settings: settings.makePromptSettings())
        }
        .sheet(isPresented: $showsRefinementSettings) {
            RefinementSettingsView(settings: settings.makeRefinementSettings(specificationID: model.selectedSpecification?.id),
                                   agentSettings: settings)
        }
    }

    @ViewBuilder
    private var sectionContent: some View {
        switch section {
        case .providers:
            ProviderInstallationView(settings: settings, provider: .codex)
            Divider()
            ProviderInstallationView(settings: settings, provider: .claudeCode)
        case .collaboration:
            if let workbench = model.workbench {
                CollaborationSettingsView(workbench: workbench, changes: model.changes)
            }
        case .storage:
            if let workbench = model.workbench {
                StorageSettingsView(workbench: workbench)
            }
        case .agentEdits:
            if let specification = model.selectedSpecification {
                SpecificationAgentModeSettings(activity: settings.editingActivity(for: specification.id),
                                               optionsDraft: $editingOptionsDraft, models: settings.models,
                                               isSavingDefaults: settings.isSavingEditPreferences)
                Divider()
            } else if let options = editingOptionsDraft {
                Text("Select a specification to choose its agent mode.").font(.callout).foregroundStyle(.secondary)
                EditingOptionsForm(options: options, models: settings.models, isAppSettings: true,
                                   selectedMode: .parallelSessions) { value in
                    if let value { editingOptionsDraft = value }
                }
                .disabled(settings.isSavingEditPreferences)
                Divider()
            }
            HStack(spacing: 8) {
                Toggle("Auto-approve agent changes", isOn: Binding(
                    get: { settings.automaticallyApplyEdits },
                    set: { enabled in Task { await settings.saveAutomaticEditApproval(enabled) } }
                ))
                .toggleStyle(.switch)
                .disabled(!settings.editPreferencesLoaded || settings.isSavingEditPreferences)
                .accessibilityIdentifier("automatic-agent-edits")
                InfoHelp("Automatic agent edits help", details: "Agent requests apply completed edits to existing specification files without an Accept step. This toggle saves immediately as the default for new requests. Each session can choose its own approval beside the model selector. Ask stays read-only. Changed target files require review unless the request separately opted into clean merging or bounded reconciliation; source history and recovery evidence are retained.")
            }
            if let failure = settings.editPreferencesFailure {
                InlineNotice(message: failure)
            }
        case .appearance:
            AppearanceSettingsView(preference: Binding(
                get: { model.appearancePreference },
                set: { model.savePreferences(appearance: $0) }
            ))
            .disabled(!model.preferencesLoaded || model.isSavingPreferences)
        case .inlineChat:
            Text("Choose the default model and reasoning for new discussions.")
                .foregroundStyle(.secondary)
            HStack(spacing: 8) {
                Text("Discussion tabs").font(.headline)
                InfoHelp("Discussion tab layout help", details: "When several discussions share a document block, keep their tabs on one row with arrow buttons, or wrap them into rows. This choice is saved immediately.")
            }
            Picker("When tabs overflow", selection: Binding(
                get: { model.inlineDiscussionTabLayout },
                set: { model.savePreferences(inlineDiscussionTabLayout: $0) }
            )) {
                ForEach(InlineDiscussionTabLayout.allCases) { layout in
                    Text(layout.title).tag(layout)
                }
            }
            .pickerStyle(.segmented)
            .disabled(!model.preferencesLoaded || model.isSavingPreferences)
            .accessibilityIdentifier("inline-discussion-tab-layout")
            Divider()
            if !settings.models.isEmpty {
                SettingsPicker("Default model", selection: Binding(
                    get: { settings.defaultModelReference.selectionID }, set: { settings.selectDefaultModel($0) }
                )) {
                    ForEach(settings.models, id: \.selectionID) { model in
                        Text(model.displayName).tag(model.selectionID)
                    }
                }
                .accessibilityIdentifier("default-codex-model")
                SettingsPicker("Default reasoning", selection: $settings.defaultReasoningEffort) {
                    ForEach(settings.defaultSupportedEfforts, id: \.self) { effort in
                        Text(effort.capitalized).tag(effort)
                    }
                }
                .disabled(settings.defaultSupportedEfforts.isEmpty)
                .accessibilityIdentifier("default-codex-reasoning")
            } else {
                Text("Load available agent models to choose a default.")
                    .font(.callout).foregroundStyle(.secondary)
            }
            Button(settings.isDiscovering ? "Loading models…" : "Refresh models") {
                settings.discover()
            }
            .disabled(settings.isDiscovering || settings.isConfiguring)
            Text("Each discussion retains its own model, reasoning and Comment/Ask/Agent mode. Changes made in a chat do not overwrite these defaults.")
                .font(.caption).foregroundStyle(.secondary)
        case .capabilities:
            capabilityToggle("MCP servers", description: "Use servers configured directly in Codex.",
                             systemImage: "server.rack", isOn: Binding(get: { settings.mcpServersEnabled }, set: { value in
                                 Task { await settings.saveProviderPreference(mcpServers: value) }
                             }))
            Divider()
            capabilityToggle("Plugins", description: "Use installed plugins and their capabilities.",
                             systemImage: "puzzlepiece.extension", isOn: Binding(get: { settings.pluginsEnabled }, set: { value in
                                 Task { await settings.saveProviderPreference(plugins: value) }
                             }))
            Divider()
            capabilityToggle("Skills", description: "Include the Codex skills catalog for this session.",
                             systemImage: "wand.and.stars", isOn: Binding(get: { settings.skillsEnabled }, set: { value in
                                 Task { await settings.saveProviderPreference(skills: value) }
                             }))
            Text("Toggles save immediately and apply to new agent contexts. Running contexts keep their existing capabilities.")
                .font(.caption).foregroundStyle(.secondary)
            if let workbench = model.workbench {
                AgentContainmentSettings(workbench: workbench, revision: settings.providerRevision)
            }
        case .prompts:
            Text("Customize the instructions sent with comments for discussion, proposed changes, and steering.")
                .foregroundStyle(.secondary)
            Button("Edit comment prompts…") { showsPromptSettings = true }
                .accessibilityIdentifier("edit-comment-prompts")
            Text("Preview templates and their variables before saving. Prompts are stored in a local configuration file and can be edited while Codex is offline.")
                .font(.caption).foregroundStyle(.secondary)
        case .refinement:
            HStack(spacing: 8) {
                Button("Configure prompt refiner…") { showsRefinementSettings = true }
                    .accessibilityIdentifier("edit-refinement-settings")
                InfoHelp("Prompt refiner help", details: "Set the prompt, skills, model and reasoning for Refine in every discussion. Refinement runs in the background and replaces the unsent draft. Review before sending, or use Undo refinement.")
            }
        case .diagramRepair:
            HStack(spacing: 8) {
                Text("Fix failed Mermaid diagrams").font(.headline)
                InfoHelp("Diagram repair help", details: "The Fix diagram button creates a diagram discussion and asks the selected agent to propose a correction for review. It includes the rendering error and uses this model and reasoning choice. The source changes only after you accept a proposal.")
            }
            SettingsPicker("Model", selection: Binding(
                get: { settings.diagramRepairModelID.isEmpty ? "" : settings.diagramRepairModelReference.selectionID },
                set: { settings.selectDiagramRepairModel($0) }
            )) {
                Text("Choose a model").tag("")
                if !settings.diagramRepairModelID.isEmpty &&
                    !(settings.models.contains { $0.reference == settings.diagramRepairModelReference }) {
                    Text("\(settings.diagramRepairModelID) (saved)").tag(settings.diagramRepairModelReference.selectionID)
                }
                ForEach(settings.models, id: \.selectionID) { model in
                    Text(model.displayName).tag(model.selectionID)
                }
            }
            .accessibilityIdentifier("diagram-repair-model")
            SettingsPicker("Reasoning", selection: $settings.diagramRepairReasoningEffort) {
                Text("Choose reasoning").tag("")
                if !settings.diagramRepairReasoningEffort.isEmpty &&
                    !settings.diagramRepairEfforts.contains(settings.diagramRepairReasoningEffort) {
                    Text("\(settings.diagramRepairReasoningEffort.capitalized) (saved)")
                        .tag(settings.diagramRepairReasoningEffort)
                }
                ForEach(settings.diagramRepairEfforts, id: \.self) { effort in
                    Text(effort.capitalized).tag(effort)
                }
            }
            .disabled(settings.diagramRepairModelID.isEmpty)
            .accessibilityIdentifier("diagram-repair-reasoning")
            Button(settings.isDiscovering ? "Loading models…" : "Refresh models") { settings.discover() }
                .disabled(settings.isDiscovering || settings.isConfiguring)
        case .diagnostics:
            if let workbench = model.workbench { DiagnosticsExportView(workbench: workbench) }
            Divider()
            capabilityToggle("Debug diagnostics",
                             description: "Save startup logs and prompt copies for new runs. Off by default; existing diagnostic files are retained.",
                             systemImage: "ladybug", isOn: Binding(get: { settings.debugDiagnostics }, set: { value in
                                 Task { await settings.saveProviderPreference(diagnostics: value) }
                             }))
                .accessibilityIdentifier("debug-diagnostics")
        }
    }

    private func capabilityToggle(
        _ title: String, description: String, systemImage: String, isOn: Binding<Bool>
    ) -> some View {
        HStack(spacing: 12) {
            Label {
                VStack(alignment: .leading, spacing: 3) {
                    Text(title)
                    Text(description).font(.caption).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } icon: {
                Image(systemName: systemImage).frame(width: 20)
            }
            Spacer(minLength: 12)
            Toggle(title, isOn: isOn).labelsHidden().toggleStyle(.switch).help(description)
                .disabled(settings.isConfiguring || settings.isDiscovering)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Presents one mode choice for the open specification and shared defaults for future submissions.
private struct SpecificationAgentModeSettings: View {
    @ObservedObject var activity: EditingActivityPresentation
    @Binding var optionsDraft: EditingOptions?
    let models: [AgentModel]
    let isSavingDefaults: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let view = activity.snapshot {
                SettingsPicker("Agent mode", selection: Binding(get: { view.selectedMode }, set: { activity.selectMode($0) }),
                               helpTitle: "Agent mode help", helpDetails: "Applies to the open specification. Parallel lets sessions run independently; Sequential orders their edits; Single worker receives drafts explicitly sent with Submit work. Existing work keeps its submitted choices.") {
                    Text("Parallel").tag(EditingMode.parallelSessions)
                    Text("Sequential").tag(EditingMode.sequentialSessions)
                    Text("Single worker").tag(EditingMode.singleWorker)
                }
                .disabled(activity.isSaving)
                .accessibilityIdentifier("spec-editing-mode")
                if view.selectedMode != view.effectiveMode {
                    Text("Current: \(view.effectiveMode.label). Existing work will finish before switching.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                if let failure = activity.failure { InlineNotice(message: failure) }
                if let options = optionsDraft {
                    Divider()
                    EditingOptionsForm(options: options, models: models, isAppSettings: true,
                                       selectedMode: view.selectedMode) { value in
                        if let value { optionsDraft = value }
                    }
                    .disabled(isSavingDefaults)
                }
            } else {
                ProgressView()
            }
        }
        .task { await activity.refresh() }
    }
}
