import AppKit
import SwiftUI

/// Opens a selected inventory file through macOS; remembers the user's chosen application.
/// Main-actor isolation keeps application discovery, panels and launch feedback in the native UI.
@MainActor
struct ExternalFileOpenButton: View {
    let fileURL: URL
    @AppStorage("externalFileApplicationPath") private var applicationPath = ""
    @State private var failure: String?

    private var preferredApplication: URL? {
        applicationPath.isEmpty ? nil : URL(fileURLWithPath: applicationPath)
    }

    private var applications: [URL] {
        let workspace = NSWorkspace.shared
        let editorIDs = [
            "com.jetbrains.intellij", "com.jetbrains.intellij.ce",
            "com.microsoft.VSCode", "com.microsoft.VSCodeInsiders",
            "com.todesktop.230313mzl4w4u92", "com.sublimetext.4", "com.apple.TextEdit"
        ]
        let candidates = editorIDs.compactMap { workspace.urlForApplication(withBundleIdentifier: $0) }
            + workspace.urlsForApplications(toOpen: fileURL)
            + (preferredApplication.map { [$0] } ?? [])
        return Array(Set(candidates)).filter {
            $0 != Bundle.main.bundleURL && FileManager.default.fileExists(atPath: $0.path)
        }.sorted { applicationName($0).localizedStandardCompare(applicationName($1)) == .orderedAscending }
    }

    var body: some View {
        Menu {
            Button("Default Application") { applicationPath = "" }
            Divider()
            ForEach(applications, id: \.self) { application in
                Button { applicationPath = application.path } label: {
                    Label {
                        Text(applicationName(application))
                    } icon: {
                        Image(nsImage: NSWorkspace.shared.icon(forFile: application.path))
                    }
                }
            }
            Button("Other Application…") { chooseApplication() }
            Divider()
            if let finder = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.finder") {
                Button("Finder", systemImage: "folder") { applicationPath = finder.path }
            }
        } label: {
            Label {
                Text("Open")
            } icon: {
                if let application = preferredApplication {
                    Image(nsImage: NSWorkspace.shared.icon(forFile: application.path))
                        .resizable().frame(width: 16, height: 16)
                } else {
                    Image(systemName: "arrow.up.forward.app")
                }
            }
        } primaryAction: {
            open(using: preferredApplication)
        }
        .fixedSize()
        .help(preferredApplication.map { "Open in \(applicationName($0))" } ?? "Open in the default application")
        .accessibilityIdentifier("open-file-externally")
        .alert("Unable to Open File", isPresented: Binding(
            get: { failure != nil }, set: { if !$0 { failure = nil } }
        )) {
            Button("OK", role: .cancel) { failure = nil }
        } message: {
            Text(failure ?? "")
        }
    }

    private func applicationName(_ url: URL) -> String {
        FileManager.default.displayName(atPath: url.path)
    }

    /// Opens the captured file only on the primary action; destination selection is persisted separately.
    private func open(using application: URL?) {
        if let application, Bundle(url: application)?.bundleIdentifier == "com.apple.finder" {
            NSWorkspace.shared.activateFileViewerSelecting([fileURL])
            return
        }
        let configuration = NSWorkspace.OpenConfiguration()
        Task { @MainActor in
            do {
                if let application {
                    _ = try await NSWorkspace.shared.open(
                        [fileURL], withApplicationAt: application, configuration: configuration
                    )
                } else {
                    _ = try await NSWorkspace.shared.open(fileURL, configuration: configuration)
                }
            } catch {
                failure = "\(fileURL.lastPathComponent): \(error.localizedDescription)"
            }
        }
    }

    private func chooseApplication() {
        let panel = NSOpenPanel()
        panel.title = "Choose an Application"
        panel.prompt = "Choose"
        panel.directoryURL = URL(fileURLWithPath: "/Applications", isDirectory: true)
        panel.allowedContentTypes = [.applicationBundle]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, let application = panel.url else { return }
        applicationPath = application.path
    }
}
