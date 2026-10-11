import AppKit

/// Commands already handled by the native window's menus and visible controls. Quit is excluded.
enum PaletteCommand: CaseIterable {
    case addSpecification, searchProjects, toggleDiscussions, findDocument, read, source
    case nextFile, previousFile, addProject, refreshProject, renameProject, closeProject
    case zoomIn, zoomOut, zoomActual, toggleOutline

    @MainActor func entry(model: WorkbenchViewModel) -> PaletteEntry {
        let label: String
        let shortcut: String?
        switch self {
        case .addSpecification: label = "Add specification…"; shortcut = "⌘N"
        case .searchProjects: label = "Search projects and specifications"; shortcut = "⌥⌘F"
        case .toggleDiscussions: label = model.isChatVisible ? "Hide discussions" : "Show discussions"; shortcut = "⇧⌘D"
        case .findDocument: label = "Find in document…"; shortcut = "⌘F"
        case .read: label = "Read"; shortcut = "⌘1"
        case .source: label = "Source"; shortcut = "⌘2"
        case .nextFile: label = "Next file"; shortcut = "⌃⇥"
        case .previousFile: label = "Previous file"; shortcut = "⌃⇧⇥"
        case .addProject: label = "Open folder…"; shortcut = "⇧⌘O"
        case .refreshProject: label = "Refresh project"; shortcut = "⌘R"
        case .renameProject: label = "Rename project…"; shortcut = "⇧⌘R"
        case .closeProject: label = "Close project"; shortcut = "⇧⌘⌫"
        case .zoomIn: label = "Zoom in"; shortcut = "⌘+"
        case .zoomOut: label = "Zoom out"; shortcut = "⌘−"
        case .zoomActual: label = "Actual size"; shortcut = "⌘0"
        case .toggleOutline: label = model.isOutlineVisible ? "Hide outline" : "Show outline"; shortcut = "⌥⌘L"
        }
        return PaletteEntry(id: "command:\(self)", group: .commands, label: label,
                            shortcut: shortcut, action: .command(self))
    }

    @MainActor func isAvailable(model: WorkbenchViewModel) -> Bool {
        guard model.workbench != nil else { return false }
        switch self {
        case .addSpecification: return model.canStartCreation
        case .searchProjects, .addProject: return true
        case .toggleDiscussions: return model.selectedSpecification != nil
        case .findDocument: return model.documentSnapshot != nil
        case .read, .source, .zoomIn, .zoomOut, .zoomActual: return model.selectedDocumentPath != nil
        case .nextFile, .previousFile: return model.documents.count > 1
        case .refreshProject: return model.selectedProject != nil || model.selectedSpecification?.projectId != nil
        case .renameProject, .closeProject: return model.selectedProject != nil
        case .toggleOutline: return model.documentSnapshot?.outline.isEmpty == false
        }
    }

    /// Rechecks availability after the panel closes, so a stale command cannot act on a changed window.
    @MainActor func perform(model: WorkbenchViewModel) {
        guard isAvailable(model: model) else { return }
        switch self {
        case .addSpecification: model.showCreation()
        case .searchProjects: model.activateCatalogSearch()
        case .toggleDiscussions: model.isChatVisible.toggle()
        case .findDocument: WorkbenchFind.perform(.showFindInterface, model: model)
        case .read: model.setReaderMode(.read)
        case .source: model.setReaderMode(.source)
        case .nextFile: model.selectAdjacentDocument(offset: 1)
        case .previousFile: model.selectAdjacentDocument(offset: -1)
        case .addProject: model.showAddProject()
        case .refreshProject: model.refreshSelectedProject()
        case .renameProject:
            if let project = model.selectedProject { model.showRenameProject(project) }
        case .closeProject:
            if let project = model.selectedProject { Task { await model.removeProject(project) } }
        case .zoomIn: model.setReaderZoom(model.readerZoom * 1.2)
        case .zoomOut: model.setReaderZoom(model.readerZoom / 1.2)
        case .zoomActual: model.setReaderZoom(1)
        case .toggleOutline: model.isOutlineVisible.toggle()
        }
    }
}
