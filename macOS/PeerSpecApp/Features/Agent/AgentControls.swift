import SwiftUI

/// Native model and reasoning menus sit beside the actions that use their selected values.
/// Selecting an option autosaves this discussion’s choices without changing provider defaults.
struct AgentControls: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var settings: AgentSettings
    @ObservedObject var presentation: AgentRunPresentation

    private var modelName: String {
        session.selectedModel?.displayName ?? (session.modelID.isEmpty ? "Choose model" : session.modelID)
    }
    private var isBusy: Bool { settings.isDiscovering || settings.isConfiguring || presentation.hasActiveRun }
    var body: some View {
        HStack(spacing: 6) {
            if settings.setup == nil {
                Button { settings.discover() } label: {
                    Label(settings.isDiscovering ? "Loading models…" : modelName, systemImage: "cpu")
                }
                .help("Load available Codex models")
                .accessibilityIdentifier("codex-model-picker")
                .disabled(isBusy)
            } else {
                Menu {
                    Picker("Model", selection: Binding(get: { session.modelID }, set: { session.selectModel($0) })) {
                        ForEach(settings.setup?.models ?? [], id: \.id) { model in
                            Text(model.displayName).tag(model.id)
                        }
                    }.pickerStyle(.inline)
                    Divider()
                    Button { settings.discover() } label: {
                        Label("Refresh models", systemImage: "arrow.clockwise")
                    }
                } label: {
                    Text(modelName).lineLimit(1).truncationMode(.middle)
                }
                .fixedSize()
                .help("Choose model for Ask agent and Request edit")
                .accessibilityLabel("Codex model")
                .accessibilityValue(modelName)
                .accessibilityIdentifier("codex-model-picker")
                .disabled(isBusy)

                if session.selectedModel != nil {
                    Menu {
                        Picker("Reasoning", selection: Binding(get: { session.reasoningEffort }, set: { session.selectReasoningEffort($0) })) {
                            ForEach(session.supportedEfforts, id: \.self) { effort in
                                Text(effort.capitalized).tag(effort)
                            }
                        }.pickerStyle(.inline)
                    } label: {
                        Text(session.reasoningEffort.isEmpty ? "Reasoning" : session.reasoningEffort.capitalized)
                    }
                    .fixedSize()
                    .help("Choose reasoning effort")
                    .accessibilityLabel("Reasoning effort")
                    .accessibilityValue(session.reasoningEffort)
                    .accessibilityIdentifier("codex-reasoning-picker")
                    .disabled(isBusy)
                }
            }

            if presentation.hasActiveRun {
                Button { presentation.stop() } label: {
                    Label("Stop Codex", systemImage: "stop.fill").labelStyle(.iconOnly)
                }
                .buttonStyle(.bordered)
                .help("Stop the active Codex turn")
                .accessibilityIdentifier("stop-codex")
            }
        }.controlSize(.small)
    }
}
