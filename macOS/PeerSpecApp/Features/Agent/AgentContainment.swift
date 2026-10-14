import SwiftUI

extension Enforcement {
    /// Describes recorded evidence without promoting an unverified property to a guarantee.
    var label: String {
        switch self {
        case .osEnforced: "OS enforced"
        case .providerEnforced: "Provider enforced"
        case .partial: "Partial"
        case .unverified: "Unverified"
        case .notSandboxed: "Not sandboxed"
        }
    }
}

extension ToolClass {
    var label: String {
        switch self {
        case .shellCommands: "Shell commands"
        case .fileTools: "File tools"
        case .integrations: "Integrations"
        }
    }
}

extension ContainmentProperty {
    var label: String {
        switch self {
        case .deniedReads: "Denied reads"
        case .scratchOnlyWrites: "Scratch-only writes"
        case .workspaceOnlyWrites: "Workspace-only writes"
        case .noNetwork: "No network"
        case .disabledIntegrations: "Disabled integrations"
        }
    }
}

extension Integration {
    var label: String {
        switch self {
        case .mcpServers: "MCP servers"
        case .plugins: "Plugins"
        case .apps: "Apps"
        case .webSearch: "Web search"
        case .imageGeneration: "Image generation"
        }
    }
}

extension IntegrationState {
    var label: String {
        switch self {
        case .enabled: "Enabled"
        case .disabled: "Disabled"
        case .notReported: "Not reported"
        }
    }
}

extension OperatingSystem {
    var label: String {
        switch self {
        case .macos: "macOS"
        case .linux: "Linux"
        case .windows: "Windows"
        }
    }
}

/// Presents the immutable provider/tool-class evidence for one context, or the expected settings matrix.
struct AgentContainmentMatrix: View {
    let containment: RunContainment

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Codex · \(containment.operatingSystem.label) · Policy \(containment.policyVersion) · Probe \(containment.probeVersion)")
                .font(.caption).foregroundStyle(.secondary)
            ForEach(Array(containment.properties.enumerated()), id: \.offset) { _, row in
                VStack(alignment: .leading, spacing: 2) {
                    Text("\(row.toolClass.label) · \(row.property.label): \(row.enforcement.label)")
                    Text(row.probed ? "Checked by the enforcement probe" : "Not checked by the enforcement probe")
                        .foregroundStyle(.secondary)
                    if row.residualRisk == .loopbackReachable {
                        Text("Residual risk: loopback network connections remain reachable.")
                            .foregroundStyle(.secondary)
                    }
                }.font(.caption)
            }
            if !containment.integrations.isEmpty {
                Divider()
                ForEach(Array(containment.integrations.enumerated()), id: \.offset) { _, integration in
                    Text("\(integration.integration.label): \(integration.state.label) · \(integration.enforcement.label)")
                        .font(.caption)
                }
            }
        }.textSelection(.enabled)
    }
}

/// Reads retained run evidence only; absence means this run has not opened a provider context.
struct AgentRunDetails: View {
    let workbench: Workbench
    let run: AgentRun
    @State private var containment: RunContainment?
    @State private var failure: String?

    var body: some View {
        DisclosureGroup {
            VStack(alignment: .leading, spacing: 8) {
                Text("\(run.status.label) · \((run.effectiveModel ?? run.requestedModel).modelId) · \(run.effectiveReasoningEffort ?? run.requestedReasoningEffort)")
                    .font(.caption).textSelection(.enabled)
                if let containment {
                    AgentContainmentMatrix(containment: containment)
                } else if let failure {
                    InlineNotice(message: failure)
                } else {
                    Text("Containment evidence is unavailable until the provider context opens.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
        } label: {
            Text(containment?.weakestLabel.map { "Run details · Containment: \($0.label)" } ?? "Run details")
                .font(.caption)
        }
        .accessibilityIdentifier("agent-run-details")
        .task(id: "\(run.runId)/\(run.status)") {
            do {
                let record = try await workbench.agentRunContainment(runId: run.runId)
                guard !Task.isCancelled else { return }
                containment = record
                failure = nil
            } catch {
                guard !Task.isCancelled else { return }
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }
}

/// Reads provider setup metadata for Settings; this does not start a turn or run an enforcement probe.
struct AgentContainmentSettings: View {
    let workbench: Workbench
    let revision: Int
    @State private var status: ContainmentStatus?
    @State private var failure: String?

    var body: some View {
        DisclosureGroup("Agent containment") {
            VStack(alignment: .leading, spacing: 8) {
                Text("Expected protection for new contexts. No enforcement probe has run.")
                    .font(.caption).foregroundStyle(.secondary)
                if let status {
                    AgentContainmentMatrix(containment: status.expected)
                    if case let .unavailable(reason) = status.provider {
                        InlineNotice(message: reason, severity: .warning)
                    }
                }
                if let failure { InlineNotice(message: failure) }
                if status == nil && failure == nil { ProgressView().controlSize(.small) }
            }
        }
        .accessibilityIdentifier("settings-agent-containment")
        .task(id: revision) {
            do {
                let current = try await workbench.perform { id in try await workbench.containmentStatus(operationId: id) }
                guard !Task.isCancelled else { return }
                status = current
                failure = nil
            } catch {
                guard !Task.isCancelled else { return }
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }
}
