import AppKit
import SwiftUI

/// Edits one core-owned provider section; paths remain a draft until the explicit save completes.
struct ProviderInstallationView: View {
    @ObservedObject var settings: AgentSettings
    let provider: ProviderKind
    @State private var path = ""
    @State private var hasPathDraft = false

    private var enabled: Bool? {
        switch provider {
        case .codex: settings.codexSettings?.enabled
        case .claudeCode: settings.claudeSettings?.enabled
        }
    }
    private var savedPath: String {
        switch provider {
        case .codex: settings.codexSettings?.executablePath ?? ""
        case .claudeCode: settings.claudeSettings?.executablePath ?? ""
        }
    }
    private var status: ProviderStatus? { settings.setup?.providers.first { $0.provider == provider } }
    private var stateLabel: String {
        guard let enabled else { return "Loading settings…" }
        guard enabled else { return "Off" }
        guard let status, status.enabled else { return "Not checked" }
        switch status.state {
        case .disabled: return "Off"
        case .ready: return "Ready"
        case .notInstalled: return "Native executable not found"
        case .notSignedIn: return "Sign in through Claude Code"
        case let .tooOld(minimum): return "Update to \(minimum) or newer"
        case let .unavailable(reason): return reason
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(provider.displayName).font(.headline)
                InfoHelp("\(provider.displayName) help", details: provider == .claudeCode
                    ? "Use the native Claude Code executable. Sign in through Claude Code itself. Peer Spec checks the version and sign-in state without reading account details. Steering, skills, prompt refinement and compaction are not supported by this provider yet."
                    : "Use the native Codex executable. An empty path asks the core to find it automatically. A turned-off provider starts no discovery or turns; saved model selections remain unchanged.")
                Spacer()
                Toggle("Enable \(provider.displayName)", isOn: Binding(get: { enabled ?? false }, set: { value in
                    Task { _ = await settings.saveProviderInstallation(provider, enabled: value, path: savedPath) }
                })).labelsHidden().toggleStyle(.switch)
                    .accessibilityIdentifier("provider-\(provider.selectionID)-enabled")
            }
            Text(stateLabel).font(.callout).foregroundStyle(.secondary)
                .accessibilityIdentifier("provider-\(provider.selectionID)-status")
            if let version = status?.version, enabled == true { Text("Version \(version)").font(.caption) }
            HStack {
                TextField("Find automatically", text: $path)
                    .accessibilityLabel("\(provider.displayName) executable path")
                    .accessibilityIdentifier("provider-\(provider.selectionID)-path")
                    .onChange(of: path) { _, _ in hasPathDraft = path != savedPath }
                Button("Choose…") { chooseExecutable() }
                    .accessibilityIdentifier("provider-\(provider.selectionID)-choose")
            }
            HStack {
                Button("Save path") {
                    Task {
                        if await settings.saveProviderInstallation(provider, enabled: enabled == true, path: path) {
                            hasPathDraft = false
                        }
                    }
                }.disabled(!hasPathDraft)
                Button(settings.isDiscovering ? "Checking…" : "Check providers") { settings.discover() }
                    .disabled(hasPathDraft || settings.isDiscovering)
                if let executable = status?.executablePath, enabled == true {
                    Text(executable).font(.caption).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.middle).help(executable)
                }
            }
        }
        .disabled(enabled == nil || settings.isConfiguring || settings.isDiscovering)
        .onAppear { path = savedPath }
        .onChange(of: savedPath) { _, value in if !hasPathDraft { path = value } }
    }

    /// Uses the platform file panel; the core validates the chosen path and executable on check or execution.
    private func chooseExecutable() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.title = "Choose \(provider.displayName) executable"
        panel.prompt = "Choose"
        if panel.runModal() == .OK, let selected = panel.url { path = selected.path }
    }
}
