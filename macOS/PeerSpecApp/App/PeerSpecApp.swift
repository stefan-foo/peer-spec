import SwiftUI

/// Native macOS entry point for the local Peer Spec workbench.
@main
struct PeerSpecApp: App {
    var body: some Scene {
        Window("Peer Spec", id: "workbench") {
            WorkbenchWindow()
        }
        .defaultSize(width: 1280, height: 820)
        .commands { PeerSpecCommands() }
    }
}

/// Gives the main native window sole ownership of its observable state and filesystem watches.
private struct WorkbenchWindow: View {
    @StateObject private var model = WorkbenchViewModel()

    var body: some View {
        WorkbenchView(model: model)
            .frame(minWidth: 900, minHeight: 600)
            .focusedSceneValue(\.workbenchModel, model)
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
    @FocusedValue(\.workbenchModel) private var model

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("New Specification…") { model?.showCreation() }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(model == nil)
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
    }
}

/// Makes the current window model available to app-level menu commands without sharing it across windows.
private struct WorkbenchModelFocusKey: FocusedValueKey {
    typealias Value = WorkbenchViewModel
}

private extension FocusedValues {
    var workbenchModel: WorkbenchViewModel? {
        get { self[WorkbenchModelFocusKey.self] }
        set { self[WorkbenchModelFocusKey.self] = newValue }
    }
}
