import SwiftUI

/// Main-actor presentation of the installation's optional collaboration capability.
/// Reads snapshots through the shared change observer; only an explicit toggle changes the capability.
@MainActor
final class CollaborationSettings: ObservableObject {
    @Published private(set) var state: CollaborationState?
    @Published private(set) var isLoading = false
    @Published private(set) var isSaving = false
    @Published private(set) var failure: String?
    private let workbench: Workbench
    private var refreshPending = false

    init(workbench: Workbench, changes: WorkbenchChanges?) {
        self.workbench = workbench
        changes?.observe(owner: self, ChangeHandlers(resync: { [weak self] in
            Task { await self?.refresh() }
        }))
    }

    var enabled: Bool {
        guard let state else { return false }
        switch state.phase {
        case .enabledIdle, .active: return true
        case .disabled, .shuttingDown, .failed: return false
        }
    }

    var canChange: Bool {
        guard let state, !isLoading, !isSaving else { return false }
        if case .shuttingDown = state.phase { return false }
        return true
    }

    /// Re-reads authoritative state; notices received during a request are coalesced into a fresh read.
    func refresh() async {
        guard !isLoading, !isSaving else { refreshPending = true; return }
        isLoading = true
        defer { isLoading = false; refreshIfPending() }
        do {
            state = try await workbench.collaborationState()
            failure = nil
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Persists the immediate toggle and adopts the core's final phase, including typed failures.
    /// No session, listener or discovery resource is created by enabling this capability.
    func setEnabled(_ enabled: Bool) async {
        guard canChange else { return }
        isSaving = true
        failure = nil
        defer { isSaving = false; refreshIfPending() }
        do {
            state = try await workbench.setCollaborationEnabled(enabled: enabled)
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    private func refreshIfPending() {
        guard refreshPending else { return }
        refreshPending = false
        Task { [weak self] in await self?.refresh() }
    }
}

/// Provider-independent native capability control with visible lifecycle and failure state.
struct CollaborationSettingsView: View {
    @StateObject private var settings: CollaborationSettings

    init(workbench: Workbench, changes: WorkbenchChanges?) {
        _settings = StateObject(wrappedValue: CollaborationSettings(workbench: workbench, changes: changes))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 8) {
                Toggle("Enable collaboration", isOn: Binding(
                    get: { settings.enabled },
                    set: { enabled in Task { await settings.setEnabled(enabled) } }
                ))
                .toggleStyle(.switch)
                .disabled(!settings.canChange)
                .accessibilityIdentifier("enable-collaboration")
                InfoHelp("Collaboration help", details: "Collaboration is optional and independent of Codex. Enabling saves your choice without starting networking or resuming sessions. Turning it off stops collaboration resources and leaves local specifications, discussions and drafts available. Sharing and joining sessions are not yet available in the native app.")
            }
            if let state = settings.state {
                Text(status(state.phase))
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("collaboration-status")
                if case let .failed(reason) = state.phase {
                    InlineNotice(message: failureMessage(reason))
                        .accessibilityIdentifier("collaboration-lifecycle-failure")
                    if reason == .componentShutdown {
                        Button("Retry stopping") { Task { await settings.setEnabled(false) } }
                            .disabled(!settings.canChange)
                            .accessibilityIdentifier("retry-stop-collaboration")
                    }
                }
            } else if settings.isLoading {
                ProgressView("Loading collaboration state…")
            }
            if settings.isSaving { ProgressView("Saving collaboration choice…") }
            if let failure = settings.failure {
                InlineNotice(message: failure)
                    .accessibilityIdentifier("collaboration-request-failure")
            }
            Button("Refresh") { Task { await settings.refresh() } }
                .disabled(settings.isLoading || settings.isSaving)
                .accessibilityIdentifier("refresh-collaboration")
        }
        .task { await settings.refresh() }
    }

    private func status(_ phase: CollaborationPhase) -> String {
        switch phase {
        case .disabled: "Disabled"
        case .enabledIdle: "Enabled · Idle"
        case .active: "Active"
        case .shuttingDown: "Stopping collaboration…"
        case .failed: "Unavailable"
        }
    }

    private func failureMessage(_ reason: CollaborationFailure) -> String {
        switch reason {
        case .missingStoredState: "Collaboration state is missing. Collaboration remains disabled."
        case .invalidStoredState: "Stored collaboration state is invalid. Collaboration remains disabled."
        case .preferenceWrite: "The collaboration preference could not be saved. Collaboration remains disabled."
        case .generationExhausted: "Collaboration cannot safely renew its session generation. Collaboration remains disabled."
        case .componentShutdown: "A collaboration resource could not finish stopping. Retry turning collaboration off."
        }
    }
}
