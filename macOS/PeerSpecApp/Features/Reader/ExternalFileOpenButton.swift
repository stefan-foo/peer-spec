import AppKit
import SwiftUI

/// Opens inventory files through macOS. Unsupported previews use one-shot app choices;
/// ordinary reader controls retain the user's preferred editor.
/// Main-actor isolation keeps application discovery, panels and launch feedback in the native UI.
@MainActor
struct ExternalFileOpenButton: View {
    let fileURL: URL
    @ObservedObject var model: WorkbenchViewModel
    var useDefaultApplication = false
    var label = "Open"
    private var applicationPath: String { model.externalApplicationPath }
    @State private var failure: String?

    private var preferredApplication: URL? {
        useDefaultApplication || applicationPath.isEmpty ? nil : URL(fileURLWithPath: applicationPath)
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
            + ((try? ExternalEditor.application(for: fileURL, applicationPath: "")).map { [$0] } ?? [])
        return Array(Set(candidates)).filter {
            $0 != Bundle.main.bundleURL && FileManager.default.fileExists(atPath: $0.path)
        }.sorted { applicationName($0).localizedStandardCompare(applicationName($1)) == .orderedAscending }
    }

    var body: some View {
        Menu {
            Button(ExternalEditor.isHTML(fileURL) ? "Open in browser" : "Open in default application") {
                open(using: nil)
            }
            if !useDefaultApplication {
                Button("Use default application") { model.savePreferences(externalApplicationPath: "") }
            }
            Divider()
            ForEach(applications, id: \.self) { application in
                Button { selectApplication(application) } label: {
                    Label {
                        Text(applicationName(application))
                    } icon: {
                        Image(nsImage: NSWorkspace.shared.icon(forFile: application.path))
                    }
                }
            }
            Button("Other application…") { chooseApplication() }
            Divider()
            if let finder = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.finder") {
                Button("Reveal in Finder", systemImage: "folder") { open(using: finder) }
            }
        } label: {
            Label {
                Text(label)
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
        .disabled(!model.preferencesLoaded || model.isSavingPreferences)
        .help(preferredApplication.map { "Open in \(applicationName($0))" }
              ?? (ExternalEditor.isHTML(fileURL) ? "Open in the default browser" : "Open in the default application"))
        .accessibilityIdentifier("open-file-externally")
        .alert("Unable to open file", isPresented: Binding(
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

    private func selectApplication(_ application: URL) {
        if useDefaultApplication {
            open(using: application)
        } else {
            model.savePreferences(externalApplicationPath: application.path)
        }
    }

    /// Launches only after an explicit action and reports macOS launch failures in this control.
    private func open(using application: URL?) {
        Task { @MainActor in
            do {
                try await ExternalEditor.open(fileURL: fileURL, applicationPath: application?.path ?? "")
            } catch {
                failure = "\(fileURL.lastPathComponent): \(WorkbenchErrorPresentation.describe(error))"
            }
        }
    }

    private func chooseApplication() {
        let panel = NSOpenPanel()
        panel.title = "Choose an application"
        panel.prompt = "Choose"
        panel.directoryURL = URL(fileURLWithPath: "/Applications", isDirectory: true)
        panel.allowedContentTypes = [.applicationBundle]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, let application = panel.url else { return }
        selectApplication(application)
    }
}
