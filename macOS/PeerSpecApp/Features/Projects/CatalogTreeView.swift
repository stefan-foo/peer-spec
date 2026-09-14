import SwiftUI

/// Presents the catalog through AppKit's native outline so row menus remain interactive.
/// Selection, expansion and source loading remain owned by the main-actor workbench model.
struct CatalogTreeView: NSViewRepresentable {
    @ObservedObject var model: WorkbenchViewModel

    func makeCoordinator() -> Coordinator { Coordinator(model: model) }

    func makeNSView(context: Context) -> NSScrollView {
        let outline = CatalogOutlineView()
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("catalog"))
        outline.addTableColumn(column)
        outline.outlineTableColumn = column
        outline.headerView = nil
        outline.style = .sourceList
        outline.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        outline.autoresizesOutlineColumn = true
        outline.allowsEmptySelection = true
        outline.allowsMultipleSelection = false
        outline.delegate = context.coordinator
        outline.dataSource = context.coordinator
        outline.setAccessibilityIdentifier("catalog-tree")
        outline.setAccessibilityLabel("Projects and specifications")
        outline.activateSelection = { [weak coordinator = context.coordinator, weak outline] in
            guard let outline else { return }
            coordinator?.activateSelection(in: outline)
        }
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.documentView = outline
        context.coordinator.update(model: model, outline: outline)
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        guard let outline = scroll.documentView as? CatalogOutlineView else { return }
        context.coordinator.update(model: model, outline: outline)
    }

    /// Adapts a value projection to stable AppKit item objects and suppresses update feedback.
    @MainActor final class Coordinator: NSObject, NSOutlineViewDataSource, NSOutlineViewDelegate {
        private var model: WorkbenchViewModel
        private var snapshot: [CatalogTreeEntry] = []
        private var roots: [CatalogTreeNode] = []
        private var nodes: [String: CatalogTreeNode] = [:]
        private var isApplying = false

        init(model: WorkbenchViewModel) { self.model = model }

        func update(model: WorkbenchViewModel, outline: NSOutlineView) {
            self.model = model
            isApplying = true
            defer { isApplying = false }
            let next = CatalogTreeEntry.projecting(model)
            if next != snapshot {
                snapshot = next
                var retained: [String: CatalogTreeNode] = [:]
                func node(for entry: CatalogTreeEntry) -> CatalogTreeNode {
                    let item = nodes[entry.row.id] ?? CatalogTreeNode(row: entry.row)
                    item.row = entry.row
                    item.children = entry.children.map { node(for: $0) }
                    retained[entry.row.id] = item
                    return item
                }
                roots = next.map { node(for: $0) }
                nodes = retained
                outline.reloadData()
            }
            for root in roots { restoreExpansion(root, in: outline) }
            if let selected = nodes.values.first(where: { $0.row.selection == model.selection && model.selection != nil }),
               outline.row(forItem: selected) >= 0 {
                outline.selectRowIndexes(IndexSet(integer: outline.row(forItem: selected)), byExtendingSelection: false)
            } else {
                outline.deselectAll(nil)
            }
        }

        private func restoreExpansion(_ node: CatalogTreeNode, in outline: NSOutlineView) {
            let expanded: Bool
            switch node.row {
            case .section: expanded = true
            case let .project(project):
                expanded = !model.query.isEmpty || model.expandedProjectIDs.contains(project.id)
            case let .specification(specification):
                expanded = model.expandedSpecificationIDs.contains(specification.id)
            default: return
            }
            if expanded {
                outline.expandItem(node)
                for child in node.children { restoreExpansion(child, in: outline) }
            } else {
                outline.collapseItem(node)
            }
        }

        func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
            (item as? CatalogTreeNode)?.children.count ?? roots.count
        }

        func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
            ((item as? CatalogTreeNode)?.children ?? roots)[index]
        }

        func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool {
            guard let node = item as? CatalogTreeNode else { return false }
            switch node.row {
            case .section, .project, .specification: return true
            default: return false
            }
        }

        func outlineView(_ outlineView: NSOutlineView, isGroupItem item: Any) -> Bool {
            guard let node = item as? CatalogTreeNode else { return false }
            if case .section = node.row { return true }
            return false
        }

        func outlineView(_ outlineView: NSOutlineView, shouldSelectItem item: Any) -> Bool {
            (item as? CatalogTreeNode)?.row.selection != nil
        }

        func outlineView(_ outlineView: NSOutlineView, shouldCollapseItem item: Any) -> Bool {
            guard let node = item as? CatalogTreeNode else { return false }
            if case .section = node.row { return false }
            if case .project = node.row { return model.query.isEmpty }
            return true
        }

        func outlineView(_ outlineView: NSOutlineView, heightOfRowByItem item: Any) -> CGFloat {
            guard let node = item as? CatalogTreeNode else { return 28 }
            switch node.row {
            case let .specification(specification): return specification.relativePath.isEmpty ? 28 : 40
            case let .document(_, document): return document.title == document.relativePath ? 28 : 40
            default: return 28
            }
        }

        func outlineView(_ outlineView: NSOutlineView, viewFor tableColumn: NSTableColumn?, item: Any) -> NSView? {
            guard let node = item as? CatalogTreeNode else { return nil }
            return NSHostingView(rootView: CatalogTreeRow(model: model, row: node.row))
        }

        func outlineViewSelectionDidChange(_ notification: Notification) {
            guard !isApplying, let outline = notification.object as? NSOutlineView else { return }
            activateSelection(in: outline)
        }

        func activateSelection(in outline: NSOutlineView) {
            guard let node = outline.item(atRow: outline.selectedRow) as? CatalogTreeNode,
                  let selection = node.row.selection else { return }
            model.select(selection)
        }

        func outlineViewItemDidExpand(_ notification: Notification) { recordExpansion(notification, expanded: true) }
        func outlineViewItemDidCollapse(_ notification: Notification) { recordExpansion(notification, expanded: false) }

        private func recordExpansion(_ notification: Notification, expanded: Bool) {
            guard !isApplying, let node = notification.userInfo?["NSObject"] as? CatalogTreeNode else { return }
            switch node.row {
            case let .project(project):
                guard model.query.isEmpty else { return }
                if expanded { model.expandedProjectIDs.insert(project.id) }
                else { model.expandedProjectIDs.remove(project.id) }
            case let .specification(specification): model.setSpecificationExpanded(specification.id, expanded: expanded)
            default: break
            }
        }
    }
}

/// Retains native item identity across catalog refreshes; it owns no domain or persistence state.
@MainActor private final class CatalogTreeNode {
    var row: CatalogRow
    var children: [CatalogTreeNode] = []
    init(row: CatalogRow) { self.row = row }
}

/// Preserves native arrow-key navigation and gives Return the same action as row selection.
@MainActor private final class CatalogOutlineView: NSOutlineView {
    var activateSelection: (() -> Void)?
    override func keyDown(with event: NSEvent) {
        if (event.keyCode == 36 || event.keyCode == 76), event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty {
            activateSelection?()
        } else {
            super.keyDown(with: event)
        }
    }
}

/// A finite presentation row, identified independently from its displayed label.
enum CatalogRow: Equatable {
    case section(String)
    case project(ProjectRow)
    case specification(SpecificationRow)
    case document(String, DocumentEntry)
    case notice(String, String)

    var selection: CatalogSelection? {
        switch self {
        case let .project(project): .project(project.id)
        case let .specification(specification): .specification(specification.id)
        case let .document(specificationID, document): .document(specificationID: specificationID, relativePath: document.relativePath)
        default: nil
        }
    }

    var id: String {
        switch self {
        case let .section(title): "section:\(title)"
        case let .project(project): "project:\(project.id)"
        case let .specification(specification): "specification:\(specification.id)"
        case let .document(specificationID, document): "document:\(specificationID):\(document.relativePath)"
        case let .notice(id, _): "notice:\(id)"
        }
    }
}

/// Projects already-loaded catalog and inventory values into rows without starting background work.
private struct CatalogTreeEntry: Equatable {
    let row: CatalogRow
    var children: [CatalogTreeEntry] = []

    @MainActor static func projecting(_ model: WorkbenchViewModel) -> [Self] {
        guard let catalog = model.visibleCatalog else { return [] }
        func specificationEntry(_ specification: SpecificationRow) -> Self {
            var entry = Self(row: .specification(specification))
            guard model.selectedSpecification?.id == specification.id else { return entry }
            if model.documents.isEmpty {
                let text = model.isLoadingDocuments ? "Loading files…" : model.documentFailure ?? "No supported files"
                entry.children = [Self(row: .notice(specification.id, text))]
            } else {
                entry.children = model.documents.map { Self(row: .document(specification.id, $0)) }
            }
            return entry
        }
        var entries = [Self(row: .section("Projects"), children: catalog.projects.map { project in
            Self(row: .project(project), children: project.specifications.map(specificationEntry) + project.warnings.enumerated().map {
                Self(row: .notice("\(project.id):\($0.offset)", $0.element))
            })
        })]
        if !catalog.standaloneSpecs.isEmpty {
            entries.append(Self(row: .section("Opened Specifications"), children: catalog.standaloneSpecs.map(specificationEntry)))
        }
        return entries
    }
}
