import AppKit
import SwiftUI

/// Exercises project drag admission, insertion and persistence in the mounted production workbench.
@main
struct ProjectOrderingDriver {
    @MainActor
    static func main() async throws {
        _ = NSApplication.shared
        let fixture = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent(".build/project-ordering-\(UUID())")
        let state = fixture.appendingPathComponent("state")
        // One workbench may hold a data directory, so seed it in a scope that ends before the model opens it.
        var ids: [String] = []
        do {
            let setup = try await Workbench(dataDirectory: state.path, interface: "ProjectOrderingDriver setup")
            for label in ["Alpha", "Beta", "Gamma"] {
                let project = fixture.appendingPathComponent(label)
                let spec = project.appendingPathComponent(".specs/example")
                try FileManager.default.createDirectory(at: spec, withIntermediateDirectories: true)
                try Data("# \(label) specification\n\nRetained reader content.\n".utf8)
                    .write(to: spec.appendingPathComponent("README.md"))
                ids.append(try await setup.addProject(operationId: UUID().uuidString, path: project.path, label: label).projectId)
            }
            let standalone = fixture.appendingPathComponent("Standalone")
            try FileManager.default.createDirectory(at: standalone, withIntermediateDirectories: true)
            try Data("# Standalone\n".utf8).write(to: standalone.appendingPathComponent("README.md"))
            _ = try await setup.openSpecification(path: standalone.path)
        }
        if CommandLine.arguments.contains("--setup-only") {
            print("PROJECT_ORDERING_GUI_STATE=\(state.path)")
            return
        }
        defer { try? FileManager.default.removeItem(at: fixture) }
        let model = WorkbenchViewModel(arguments: ["ProjectOrderingDriver", "--data-directory", state.path])
        await model.start()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1100, height: 760),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        defer { window.close() }
        window.contentViewController = NSHostingController(rootView: WorkbenchView(model: model))
        window.makeKeyAndOrderFront(nil)
        try await wait("mounted catalog") { findOutline(in: window.contentView) != nil }
        guard let outline = findOutline(in: window.contentView),
              let coordinator = outline.dataSource as? CatalogTreeView.Coordinator,
              let alpha = outline.child(0, ofItem: nil),
              let gamma = outline.child(2, ofItem: nil),
              let section = outline.child(3, ofItem: nil),
              let spec = outline.child(0, ofItem: alpha) else { fatalError("Missing ordering fixture") }
        let drag = ProjectDragInfo(outline: outline, id: ids[2])
        require(coordinator.outlineView(outline, pasteboardWriterForItem: gamma) != nil, "project can start a drag")
        require(coordinator.outlineView(outline, pasteboardWriterForItem: spec) == nil, "spec cannot start a project drag")
        drag.draggingLocation = outline.convert(NSPoint(x: 90, y: outline.rect(ofRow: outline.row(forItem: alpha)).minY + 5), to: nil)
        require(coordinator.outlineView(outline, validateDrop: drag, proposedItem: alpha, proposedChildIndex: NSOutlineViewDropOnItemIndex) == .move,
                "dropping over a project must show an insertion destination")
        require(coordinator.outlineView(outline, acceptDrop: drag, item: alpha, childIndex: NSOutlineViewDropOnItemIndex), "move upward over header")
        require(coordinator.outlineView(outline, validateDrop: drag, proposedItem: nil, proposedChildIndex: 0).isEmpty,
                "drop disabled during preference save")
        try await wait("upward order") { !model.isSavingPreferences && model.visibleCatalog?.projects.map(\.id) == [ids[2], ids[0], ids[1]] }
        require(coordinator.outlineView(outline, validateDrop: drag, proposedItem: spec, proposedChildIndex: NSOutlineViewDropOnItemIndex) == .move,
                "expanded descendants must map to a project gap")
        require(coordinator.outlineView(outline, acceptDrop: drag, item: spec, childIndex: NSOutlineViewDropOnItemIndex), "move below expanded project")
        try await wait("descendant target order") { !model.isSavingPreferences && model.visibleCatalog?.projects.map(\.id) == [ids[0], ids[2], ids[1]] }
        require(coordinator.outlineView(outline, acceptDrop: drag, item: nil, childIndex: 3), "move to end before standalone specs")
        try await wait("downward order") { !model.isSavingPreferences && model.visibleCatalog?.projects.map(\.id) == ids }
        require(coordinator.outlineView(outline, validateDrop: drag, proposedItem: section, proposedChildIndex: NSOutlineViewDropOnItemIndex).isEmpty,
                "standalone section cannot receive a project")
        require(coordinator.outlineView(outline, validateDrop: drag, proposedItem: nil, proposedChildIndex: 4).isEmpty,
                "projects cannot move below standalone specs")
        drag.draggingPasteboard.clearContents()
        drag.draggingPasteboard.setString("unknown-project", forType: CatalogTreeView.Coordinator.projectDragType)
        require(coordinator.outlineView(outline, validateDrop: drag, proposedItem: nil, proposedChildIndex: 0).isEmpty,
                "unknown project cannot be accepted")
        drag.draggingPasteboard.setString(ids[2], forType: CatalogTreeView.Coordinator.projectDragType)
        model.setSearchQuery("Alpha")
        require(coordinator.outlineView(outline, pasteboardWriterForItem: gamma) == nil, "filtered drag disabled")
        require(coordinator.outlineView(outline, validateDrop: drag, proposedItem: nil, proposedChildIndex: 0).isEmpty, "filtered drop disabled")
        model.setSearchQuery("")
        model.savePreferences(projectSort: .lastUpdate)
        try await wait("automatic order") { !model.isSavingPreferences }
        require(coordinator.outlineView(outline, pasteboardWriterForItem: gamma) == nil, "automatic drag disabled")
        require(coordinator.outlineView(outline, validateDrop: drag, proposedItem: nil, proposedChildIndex: 0).isEmpty, "automatic drop disabled")
        model.savePreferences(projectSort: .manual)
        try await wait("manual order restored") { !model.isSavingPreferences }
        require(coordinator.outlineView(outline, acceptDrop: drag, item: nil, childIndex: 1), "final saved move")
        try await wait("final order") { !model.isSavingPreferences && model.visibleCatalog?.projects.map(\.id) == [ids[0], ids[2], ids[1]] }
        // The core admits one workbench per data directory, so the first model releases it before the restart;
        // retry briefly while SwiftUI drops its last references to that workbench.
        model.closeWorkbench()
        let restarted = WorkbenchViewModel(arguments: ["ProjectOrderingDriver", "--data-directory", state.path])
        for _ in 0..<100 {
            await restarted.start()
            guard case .inUse? = restarted.storeRefusal else { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        require(restarted.workbench != nil, "restart must open the data directory: \(String(describing: restarted.storeRefusal))")
        require(restarted.projectSort == .manual && restarted.visibleCatalog?.projects.map(\.id) == [ids[0], ids[2], ids[1]],
                "manual order survives restart")
        require(model.alert == nil, "no preference failure")
        print("NATIVE_PROJECT_DRAG_TARGETS=PASS UP_DOWN_ORDER=PASS FILTER_SORT_GUARDS=PASS RESTART_ORDER=PASS")
    }

    @MainActor private static func wait(_ stage: String, _ predicate: () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(10))
        while !predicate() {
            require(ContinuousClock.now < deadline, "Timed out: \(stage)")
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    @MainActor private static func findOutline(in view: NSView?) -> NSOutlineView? {
        guard let view else { return nil }
        if let outline = view as? NSOutlineView { return outline }
        return view.subviews.lazy.compactMap { findOutline(in: $0) }.first
    }

    private static func require(_ condition: Bool, _ message: String) {
        guard condition else { fatalError(message) }
    }
}

/// Supplies a local project pasteboard and window coordinates to the native drop delegate.
@MainActor private final class ProjectDragInfo: NSObject, NSDraggingInfo {
    let outline: NSOutlineView
    let draggingPasteboard = NSPasteboard.withUniqueName()
    var draggingLocation = NSPoint.zero
    var draggingDestinationWindow: NSWindow? { outline.window }
    var draggingSourceOperationMask: NSDragOperation { .move }
    var draggingSource: Any? { outline }
    var draggingSequenceNumber: Int { 1 }
    var draggedImageLocation: NSPoint { draggingLocation }
    nonisolated var draggedImage: NSImage? { nil }
    var draggingFormation: NSDraggingFormation = .none
    var animatesToDestination = false
    var numberOfValidItemsForDrop = 1
    var springLoadingHighlight: NSSpringLoadingHighlight { .none }

    init(outline: NSOutlineView, id: String) {
        self.outline = outline
        super.init()
        draggingPasteboard.setString(id, forType: CatalogTreeView.Coordinator.projectDragType)
    }

    func slideDraggedImage(to screenPoint: NSPoint) {}
    func resetSpringLoading() {}
    func enumerateDraggingItems(options enumOpts: NSDraggingItemEnumerationOptions, for view: NSView?,
                                classes classArray: [AnyClass], searchOptions: [NSPasteboard.ReadingOptionKey: Any],
                                using block: (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void) {}
}
