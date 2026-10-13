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
    private var isBusy: Bool { settings.isDiscovering || settings.isConfiguring || session.hasComposerActiveRun }
    var body: some View {
        HStack(spacing: 6) {
            if session.composerMode == .proposeChanges {
                Menu {
                    Picker("Agent edit approval", selection: Binding(
                        get: { session.effectiveAutomaticEditApproval },
                        set: { session.selectEditApproval($0) }
                    )) {
                        Text("Review changes").tag(false)
                        Text("Auto-approve changes").tag(true)
                    }.pickerStyle(.inline)
                } label: {
                    Label("Agent edit approval", systemImage: session.effectiveAutomaticEditApproval
                        ? "checkmark.circle" : "hand.raised")
                        .labelStyle(.iconOnly)
                }
                .fixedSize()
                .help("Agent edit approval for this session: \(session.effectiveAutomaticEditApproval ? "Auto-approve changes" : "Review changes")")
                .accessibilityLabel("Agent edit approval")
                .accessibilityValue(session.effectiveAutomaticEditApproval ? "Auto-approve changes" : "Review changes")
                .accessibilityIdentifier("session-agent-edit-approval")
                .disabled(!session.canChangeEditApproval)
            }

            if settings.setup == nil {
                Button { settings.discover() } label: {
                    Label(settings.isDiscovering ? "Loading models…" : modelName, systemImage: "cpu")
                }
                .help("Load available agent models")
                .accessibilityIdentifier("codex-model-picker")
                .disabled(isBusy)
            } else {
                Menu {
                    Picker("Model", selection: Binding(get: { session.modelSelectionID }, set: { session.selectModel($0) })) {
                        ForEach(settings.models, id: \.selectionID) { model in
                            Text(model.displayName).tag(model.selectionID)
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
                .help("Choose a model for this message")
                .accessibilityLabel("Agent model")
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
        }.controlSize(.small)
    }
}
