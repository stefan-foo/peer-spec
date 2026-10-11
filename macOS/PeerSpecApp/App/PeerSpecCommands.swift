import SwiftUI

/// Exposes menu commands to the currently focused workbench window.
struct PeerSpecCommands: Commands {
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
            Button("Open Folder…") { model?.showAddProject() }
                .keyboardShortcut("o", modifiers: [.command, .shift])
                .disabled(model == nil)
        }
        CommandGroup(after: .sidebar) {
            Button("Command palette…") { model?.showCommandPalette() }
                .keyboardShortcut("k", modifiers: .command)
                .disabled(model?.workbench == nil)
            Button(model?.isChatVisible == true ? "Hide discussions" : "Show discussions") { model?.isChatVisible.toggle() }
                .keyboardShortcut("d", modifiers: [.command, .shift])
                .disabled(model?.selectedSpecification == nil)
            Divider()
            if let model { AppearanceMenu(model: model) }
            Divider()
            Button("Find…") { WorkbenchFind.perform(.showFindInterface, model: model) }
                .keyboardShortcut("f", modifiers: .command)
            Button("Find in discussion…") { WorkbenchFind.performDiscussion() }
                .keyboardShortcut("f", modifiers: .control)
            Button("Find next") { WorkbenchFind.perform(.nextMatch, model: model) }
                .keyboardShortcut("g", modifiers: .command)
            Button("Find previous") { WorkbenchFind.perform(.previousMatch, model: model) }
                .keyboardShortcut("g", modifiers: [.command, .shift])
            Button("Search projects and specifications") { model?.activateCatalogSearch() }
                .keyboardShortcut("f", modifiers: [.command, .option])
                .disabled(model == nil)
            Button("Refresh Project") { model?.refreshSelectedProject() }
                .keyboardShortcut("r", modifiers: .command)
                .disabled(model?.selectedProject == nil && model?.selectedSpecification?.projectId == nil)
            Button(model?.isOutlineVisible == true ? "Hide Outline" : "Show Outline") { model?.isOutlineVisible.toggle() }
                .keyboardShortcut("l", modifiers: [.command, .option])
                .disabled(model == nil)
        }
        CommandMenu("Reader") {
            Button("Next file") { model?.selectAdjacentDocument(offset: 1) }
                .keyboardShortcut(.tab, modifiers: .control)
                .disabled((model?.documents.count ?? 0) < 2)
            Button("Previous file") { model?.selectAdjacentDocument(offset: -1) }
                .keyboardShortcut(.tab, modifiers: [.control, .shift])
                .disabled((model?.documents.count ?? 0) < 2)
            Divider()
            Button("Read") { model?.setReaderMode(.read) }
                .keyboardShortcut("1", modifiers: .command)
                .disabled(model?.selectedDocumentPath == nil)
            Button("Source") { model?.setReaderMode(.source) }
                .keyboardShortcut("2", modifiers: .command)
                .disabled(model?.selectedDocumentPath == nil)
            Divider()
            Button("Zoom In") { if let model { model.setReaderZoom(model.readerZoom * 1.2) } }
                .keyboardShortcut("+", modifiers: .command)
                .disabled(model?.selectedDocumentPath == nil)
            Button("Zoom Out") { if let model { model.setReaderZoom(model.readerZoom / 1.2) } }
                .keyboardShortcut("-", modifiers: .command)
                .disabled(model?.selectedDocumentPath == nil)
            Button("Actual Size") { model?.setReaderZoom(1) }
                .keyboardShortcut("0", modifiers: .command)
                .disabled(model?.selectedDocumentPath == nil)
        }
        CommandMenu("Project") {
            Button("Rename…") {
                if let project = model?.selectedProject { model?.showRenameProject(project) }
            }
                .keyboardShortcut("r", modifiers: [.command, .shift])
                .disabled(model?.selectedProject == nil)
            Button("Close Project") {
                if let model, let project = model.selectedProject {
                    Task { await model.removeProject(project) }
                }
            }
                .keyboardShortcut(.delete, modifiers: [.command, .shift])
                .disabled(model?.selectedProject == nil)
        }
    }
}
