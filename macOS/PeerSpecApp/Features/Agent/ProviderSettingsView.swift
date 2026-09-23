import SwiftUI

/// Hosts app preferences in the native Settings scene using the workbench's shared state.
struct AppSettingsView: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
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
                    Text(model.catalogFailure ?? "Agent settings are loading…")
                        .foregroundStyle(.secondary)
                }
                .padding()
                .frame(width: 720, height: 480)
            }
        }
        .alert(item: $model.alert) { alert in
            Alert(title: Text(alert.title), message: Text(alert.message),
                  dismissButton: .default(Text(alert.dismissTitle)))
        }
    }
}

/// Groups persistent Codex preferences into native navigation sections and retains drafts until saved.
struct ProviderSettingsView: View {
    @ObservedObject var settings: AgentSettings
    @ObservedObject var model: WorkbenchViewModel
    @State private var showsPromptSettings = false
    @State private var showsRefinementSettings = false
    @State private var section: Section = .appearance

    /// Identifies the independently browsable groups in provider settings.
    private enum Section: String, CaseIterable {
        case appearance = "Appearance"
        case inlineChat = "Inline chat"
        case capabilities = "Capabilities"
        case prompts = "Prompts"
        case refinement = "Prompt refiner"
        case diagnostics = "Diagnostics"

        var icon: String {
            switch self {
            case .appearance: "paintpalette"
            case .inlineChat: "bubble.left.and.bubble.right"
            case .capabilities: "puzzlepiece.extension"
            case .prompts: "text.alignleft"
            case .refinement: "wand.and.stars"
            case .diagnostics: "ladybug"
            }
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
                        if let failure = settings.failure {
                            Label(failure, systemImage: "exclamationmark.triangle.fill")
                                .foregroundStyle(.red).textSelection(.enabled)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(24)
                }
            }
            if section == .inlineChat || section == .capabilities || section == .diagnostics {
                Divider()
                HStack {
                    Spacer()
                    Button("Save") {
                        Task { _ = await settings.saveProviderSettings() }
                    }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!settings.canSaveProviderSettings)
                    .accessibilityIdentifier("save-provider-settings")
                }
                .padding(16)
            }
        }
        .frame(width: 720, height: 480)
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
            if let models = settings.setup?.models, !models.isEmpty {
                Picker("Default model", selection: Binding(
                    get: { settings.defaultModelID }, set: { settings.selectDefaultModel($0) }
                )) {
                    ForEach(models, id: \.id) { model in
                        Text(model.displayName).tag(model.id)
                    }
                }
                .accessibilityIdentifier("default-codex-model")
                Picker("Default reasoning", selection: $settings.defaultReasoningEffort) {
                    ForEach(settings.defaultSupportedEfforts, id: \.self) { effort in
                        Text(effort.capitalized).tag(effort)
                    }
                }
                .disabled(settings.defaultSupportedEfforts.isEmpty)
                .accessibilityIdentifier("default-codex-reasoning")
            } else {
                Text("Load available Codex models to choose a default.")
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
                             systemImage: "server.rack", isOn: $settings.mcpServersEnabled)
            Divider()
            capabilityToggle("Plugins", description: "Use installed plugins and their capabilities.",
                             systemImage: "puzzlepiece.extension", isOn: $settings.pluginsEnabled)
            Divider()
            capabilityToggle("Skills", description: "Include the Codex skills catalog for this session.",
                             systemImage: "wand.and.stars", isOn: $settings.skillsEnabled)
            Text("Changes apply to new agent contexts. Running contexts keep their existing capabilities.")
                .font(.caption).foregroundStyle(.secondary)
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
        case .diagnostics:
            capabilityToggle("Debug diagnostics",
                             description: "Save startup logs and prompt copies for new runs. Off by default; existing diagnostic files are retained.",
                             systemImage: "ladybug", isOn: $settings.debugDiagnostics)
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
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
