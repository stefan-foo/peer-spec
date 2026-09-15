import SwiftUI

/// Owns an independent main-actor draft; loading and validation never contact Codex.
@MainActor
final class PromptSettings: ObservableObject {
    private let workbench: Workbench
    @Published var ask = ""
    @Published var requestEdit = ""
    @Published var steer = ""
    @Published private(set) var defaults: AgentPromptTemplates?
    @Published private(set) var filePath = ""
    @Published private(set) var isLoaded = false
    @Published private(set) var isBusy = false
    @Published private(set) var preview: String?
    @Published private(set) var failure: String?

    init(workbench: Workbench) { self.workbench = workbench }

    /// Loads once per editor lifetime, preserving unsaved changes when the sheet reappears.
    func load() async {
        guard !isLoaded, !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            let settings = try await workbench.agentPromptSettings()
            assign(settings.templates)
            defaults = settings.defaults
            filePath = settings.filePath
            isLoaded = true
            failure = nil
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
    }

    func restoreDefaults() {
        guard let defaults else { return }
        assign(defaults)
        preview = nil
        failure = nil
    }

    private func assign(_ templates: AgentPromptTemplates) {
        ask = templates.ask
        requestEdit = templates.requestEdit
        steer = templates.steer
    }

    func clearPreview() { preview = nil }

    /// Uses the same Rust validator and renderer used for submitted comments.
    func showPreview(template: String) async {
        guard !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        do {
            preview = try await workbench.previewAgentPrompt(
                template: template, comment: "Explain how this behavior works."
            )
            failure = nil
        } catch {
            preview = nil
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Keeps the draft intact if validation or the atomic configuration write fails.
    func save() async -> Bool {
        guard isLoaded, !isBusy else { return false }
        isBusy = true
        defer { isBusy = false }
        do {
            try await workbench.saveAgentPromptTemplates(templates: AgentPromptTemplates(
                ask: ask, requestEdit: requestEdit, steer: steer
            ))
            failure = nil
            return true
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }
}

/// Native template editing for each explicit action, with core-rendered sample output.
struct PromptSettingsView: View {
    @StateObject var settings: PromptSettings
    @State private var action = PromptAction.ask
    @Environment(\.dismiss) private var dismiss

    /// Selects only the draft editor; it never admits an agent action.
    private enum PromptAction: String, CaseIterable {
        case ask = "Ask"
        case requestEdit = "Request edit"
        case steer = "Steer"
    }

    private var template: Binding<String> {
        switch action {
        case .ask: return $settings.ask
        case .requestEdit: return $settings.requestEdit
        case .steer: return $settings.steer
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Comment Prompts").font(.title2.bold())
            Text("Customize the wording sent with a selected comment. Permissions, supporting context and response rules remain application-owned.")
                .font(.callout).foregroundStyle(.secondary)
            Picker("Action", selection: $action) {
                ForEach(PromptAction.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            TextEditor(text: template)
                .font(.system(.body, design: .monospaced))
                .frame(height: 170)
                .border(Color(nsColor: .separatorColor))
                .accessibilityLabel("\(action.rawValue) prompt template")
                .disabled(!settings.isLoaded || settings.isBusy)
            Text("Include {{comment}} exactly once. Optional: {{repository_path}} and {{specification_path}}. Unknown or incomplete variables are rejected.")
                .font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            HStack {
                Button("Restore All Defaults") { settings.restoreDefaults() }
                Spacer()
                Button("Preview Sample") {
                    let current = template.wrappedValue
                    Task { await settings.showPreview(template: current) }
                }
            }
            .disabled(!settings.isLoaded || settings.isBusy)
            if let preview = settings.preview {
                ScrollView {
                    Text(preview).font(.system(.caption, design: .monospaced))
                        .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                        .padding(8)
                }
                .frame(height: 110).border(Color(nsColor: .separatorColor))
                .accessibilityLabel("Rendered sample prompt")
            }
            if !settings.filePath.isEmpty {
                Text("Configuration: \(settings.filePath)")
                    .font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            }
            if let failure = settings.failure {
                ScrollView {
                    Label(failure, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red).textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }.frame(maxHeight: 65)
            }
            HStack {
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction).disabled(settings.isBusy)
                if !settings.isLoaded {
                    Button("Retry Loading") { Task { await settings.load() } }
                        .disabled(settings.isBusy)
                }
                Spacer()
                if settings.isBusy { ProgressView().controlSize(.small) }
                Button("Save") { Task { if await settings.save() { dismiss() } } }
                    .buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
                    .disabled(!settings.isLoaded || settings.isBusy)
                    .accessibilityIdentifier("save-comment-prompts")
            }
        }
        .padding(24).frame(width: 620)
        .task { await settings.load() }
        .onChange(of: action) { _, _ in settings.clearPreview() }
        .onChange(of: template.wrappedValue) { _, _ in settings.clearPreview() }
    }
}
