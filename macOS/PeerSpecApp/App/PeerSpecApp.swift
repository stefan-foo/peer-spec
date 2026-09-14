import SwiftUI

/// Native macOS entry point for the local Peer Spec workbench.
@main
struct PeerSpecApp: App {
    @StateObject private var model = WorkbenchViewModel()
    @NSApplicationDelegateAdaptor(PeerSpecLifecycle.self) private var lifecycle

    var body: some Scene {
        Window("Peer Spec", id: "workbench") {
            WorkbenchWindow(model: model)
                .onAppear { lifecycle.model = model }
        }
        .defaultSize(width: 1280, height: 820)
        .commands { PeerSpecCommands() }
    }
}

/// Presents the application-owned model so pending draft writes survive window teardown.
private struct WorkbenchWindow: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        WorkbenchView(model: model)
            .frame(minWidth: 900, minHeight: 600)
            .focusedSceneObject(model)
            .task {
                await model.start()
                await NativeValidationCapture.captureIfRequested(
                    model: model,
                    arguments: CommandLine.arguments
                )
            }
    }
}

/// Exposes menu commands to the currently focused workbench window.
private struct PeerSpecCommands: Commands {
    @FocusedObject private var model: WorkbenchViewModel?

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("Add Specification…") { model?.showCreation() }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(model?.canStartCreation != true)
            Button("Open Specification…") { model?.chooseAndOpenSpecification() }
                .keyboardShortcut("o", modifiers: .command)
                .disabled(model == nil)
            Divider()
            Button("Add Project…") { model?.showAddProject() }
                .keyboardShortcut("o", modifiers: [.command, .shift])
                .disabled(model == nil)
        }
        CommandGroup(after: .sidebar) {
            Button("Refresh Project") { model?.refreshSelectedProject() }
                .keyboardShortcut("r", modifiers: .command)
                .disabled(model == nil)
            Button(model?.isOutlineVisible == true ? "Hide Outline" : "Show Outline") {
                model?.isOutlineVisible.toggle()
            }
            .keyboardShortcut("l", modifiers: [.command, .option])
            .disabled(model == nil)
        }
        CommandMenu("Reader") {
            Button("Read") { model?.setReaderMode(.read) }
                .keyboardShortcut("1", modifiers: .command)
                .disabled(model?.selectedDocumentPath == nil)
            Button("Source") { model?.setReaderMode(.source) }
                .keyboardShortcut("2", modifiers: .command)
                .disabled(model?.selectedDocumentPath == nil)
        }
        CommandMenu("Project") {
            Button("Rename…") {
                if let project = model?.selectedProject { model?.showRenameProject(project) }
            }
            .keyboardShortcut("r", modifiers: [.command, .shift])
            .disabled(model?.selectedProject == nil)
            Button("Remove from Opened Projects") {
                if let model, let project = model.selectedProject {
                    Task { await model.removeProject(project) }
                }
            }
            .keyboardShortcut(.delete, modifiers: [.command, .shift])
            .disabled(model?.selectedProject == nil)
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
        guard !isTerminating else { return .terminateCancel }
        guard let conversations = model?.conversations else { return .terminateNow }
        isTerminating = true
        Task {
            let saved = await conversations.prepareToClose()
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
