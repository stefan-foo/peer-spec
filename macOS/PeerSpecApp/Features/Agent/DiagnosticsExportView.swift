import AppKit
import SwiftUI

/// Owns one Settings export receipt. The core writes and validates every bundle;
/// native presentation never reads source or builds its own diagnostic payload.
@MainActor
final class DiagnosticsExportSettings: ObservableObject {
    @Published private(set) var exported: DiagnosticsExport?
    @Published private(set) var isExporting = false
    @Published private(set) var failure: String?
    private let workbench: Workbench

    init(workbench: Workbench) { self.workbench = workbench }

    /// Writes a local redacted bundle only on explicit activation, without a provider call.
    func export() async {
        guard !isExporting else { return }
        isExporting = true
        failure = nil
        defer { isExporting = false }
        do {
            exported = try await workbench.exportDiagnostics(host: HostDiagnosticFacts(
                applicationVersion: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "Development",
                interface: "native-macos", webEngine: "WebKit",
                rendererSandbox: "System WebKit process sandbox"))
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
            recordApplicationEvent(level: .error, component: "native-diagnostics", message: "diagnostics_export_failed")
        }
    }

    /// Revalidates the receipt with the core before invoking Finder. No arbitrary path is accepted.
    func reveal() async {
        guard let exported else { return }
        do {
            let path = try await workbench.diagnosticsExportPath(path: exported.path)
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
    }
}

/// Provider-independent local diagnostic export with optional explanation and visible failures.
struct DiagnosticsExportView: View {
    @StateObject private var settings: DiagnosticsExportSettings

    init(workbench: Workbench) {
        _settings = StateObject(wrappedValue: DiagnosticsExportSettings(workbench: workbench))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Button(settings.isExporting ? "Exporting…" : "Export diagnostics…") {
                    Task { await settings.export() }
                }
                .disabled(settings.isExporting)
                .accessibilityIdentifier("export-diagnostics")
                InfoHelp("Diagnostics export help", details: "Saves a local redacted bundle of versions, settings and application logs. Specification, discussion, draft and prompt text and provider credentials are excluded. Nothing is uploaded.")
            }
            if let exported = settings.exported {
                Text(exported.fileName).font(.caption).textSelection(.enabled)
                    .accessibilityIdentifier("diagnostics-export-file")
                Button("Reveal in Finder") { Task { await settings.reveal() } }
                    .accessibilityIdentifier("reveal-diagnostics")
            }
            if let failure = settings.failure { InlineNotice(message: failure) }
        }
    }
}
