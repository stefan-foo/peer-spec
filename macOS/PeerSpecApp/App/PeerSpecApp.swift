import SwiftUI

/// Native macOS entry point for the local Peer Spec workbench.
@main
struct PeerSpecApp: App {
    @StateObject private var model = WorkbenchViewModel()
    @NSApplicationDelegateAdaptor(PeerSpecLifecycle.self) private var lifecycle
    private var appearance: AppearancePreference { model.appearancePreference }

    var body: some Scene {
        Window("Peer Spec", id: "workbench") {
            WorkbenchWindow(model: model)
                .onAppear {
                    lifecycle.model = model
                    NSApp.appearance = appearance.nsAppearance
                }
                .preferredColorScheme(appearance.colorScheme)
                .onChange(of: model.appearancePreference) { _, _ in NSApp.appearance = appearance.nsAppearance }
        }
        .defaultSize(width: 1280, height: 820)
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands { PeerSpecCommands() }
        Settings {
            AppearanceSettingsView(preference: Binding(get: { appearance }, set: { model.savePreferences(appearance: $0) }))
                .disabled(!model.preferencesLoaded || model.isSavingPreferences)
        }
    }
}

/// Presents the application-owned model so pending draft writes survive window teardown.
private struct WorkbenchWindow: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        WorkbenchView(model: model)
            .frame(minWidth: 900, minHeight: 600)
            .focusedSceneObject(model)
            .touchBar { ReaderZoomControls(model: model) }
            .task {
                await model.start()
                await NativeValidationCapture.captureIfRequested(
                    model: model,
                    arguments: CommandLine.arguments
                )
            }
    }
}

/// Main-actor termination gate awaits durable composer writes before ending the app.
@MainActor
private final class PeerSpecLifecycle: NSObject, NSApplicationDelegate {
    var model: WorkbenchViewModel?
    private var isTerminating = false
    private var didPrepareTermination = false

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if didPrepareTermination { return .terminateNow }
        guard model?.isSavingPreferences != true else { return .terminateCancel }
        guard !isTerminating else { return .terminateCancel }
        guard let conversations = model?.conversations else { return .terminateNow }
        isTerminating = true
        Task {
            do {
                try await model?.workbench?.stopAllAgents()
            } catch {
                let alert = NSAlert()
                alert.messageText = "Codex has not confirmed it stopped."
                alert.informativeText = error.localizedDescription
                alert.addButton(withTitle: "Keep Working")
                alert.runModal()
                isTerminating = false
                return
            }
            let saved = await conversations.prepareToClose()
            // A submission admitted before closing may have finished setup while drafts flushed.
            // Reap that owned turn too before acknowledging application termination.
            do {
                try await model?.workbench?.stopAllAgents()
            } catch {
                conversations.cancelClose()
                isTerminating = false
                model?.alert = WorkbenchAlert(title: "Codex Has Not Stopped", message: error.localizedDescription)
                return
            }
            var shouldQuit = saved
            if !saved {
                let alert = NSAlert()
                alert.messageText = "Some draft text could not be saved."
                alert.informativeText = "Keep Peer Spec open to retry saving. Quitting now discards unsaved changes."
                alert.addButton(withTitle: "Keep Working")
                alert.addButton(withTitle: "Quit Without Saving")
                shouldQuit = alert.runModal() == .alertSecondButtonReturn
            }
            if !shouldQuit { conversations.cancelClose() }
            isTerminating = false
            if shouldQuit {
                didPrepareTermination = true
                DispatchQueue.main.async { sender.terminate(nil) }
            }
        }
        // Return to the normal run loop while Swift tasks flush pending writes.
        // AppKit's terminate-later loop can stall the originating MainActor task.
        return .terminateCancel
    }
}
