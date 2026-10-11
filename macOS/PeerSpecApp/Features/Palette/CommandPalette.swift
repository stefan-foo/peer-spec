import AppKit
import SwiftUI

/// Owns a transient native child panel for one workbench window. Opening snapshots only loaded state;
/// dismissal restores the prior responder before executing the selected command or navigation.
@MainActor
final class CommandPalette: NSObject, ObservableObject, NSWindowDelegate {
    @Published var query = "" { didSet { rankResults() } }
    @Published private(set) var sections: [PaletteSection] = []
    @Published private(set) var selectedID: String?
    private var entries: [PaletteEntry] = []
    private weak var model: WorkbenchViewModel?
    private weak var ownerWindow: NSWindow?
    private weak var previousResponder: NSResponder?
    private(set) var panel: NSPanel?
    private var eventMonitor: Any?
    var results: [PaletteEntry] { sections.flatMap(\.entries) }

    /// Displays existing commands, catalog rows and the shown specification's loaded discussion summaries.
    func show(model: WorkbenchViewModel) {
        guard panel == nil, let owner = NSApp.keyWindow, owner.attachedSheet == nil else { return }
        self.model = model
        ownerWindow = owner
        previousResponder = owner.firstResponder
        entries = makeEntries(model: model)
        query = ""
        let width = min(580.0, max(360.0, owner.frame.width - 80))
        let height = min(510.0, max(300.0, owner.contentLayoutRect.height - 100))
        let child = PalettePanel(contentRect: NSRect(x: 0, y: 0, width: width, height: height),
                                 styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: false)
        child.title = "Command palette"
        child.titleVisibility = .hidden
        child.titlebarAppearsTransparent = true
        child.isReleasedWhenClosed = false
        child.delegate = self
        child.level = .floating
        child.isMovable = false
        child.contentViewController = NSHostingController(rootView: CommandPaletteView(palette: self)
            .frame(width: width, height: height))
        child.setContentSize(NSSize(width: width, height: height))
        child.contentView?.layoutSubtreeIfNeeded()
        child.setFrameOrigin(NSPoint(x: owner.frame.midX - width / 2, y: owner.frame.maxY - height - 64))
        panel = child
        owner.addChildWindow(child, ordered: .above)
        eventMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .rightMouseDown]) { [weak self] event in
            let consumed = MainActor.assumeIsolated { self?.handle(event) ?? false }
            return consumed ? nil : event
        }
        child.makeKeyAndOrderFront(nil)
        if let search = findSearchField(in: child.contentView) { child.makeFirstResponder(search) }
    }

    /// Cancels without an action. The previous control regains its responder role without stealing app focus.
    func dismiss() {
        guard let child = panel else { return }
        panel = nil
        child.delegate = nil
        if let eventMonitor { NSEvent.removeMonitor(eventMonitor); self.eventMonitor = nil }
        ownerWindow?.removeChildWindow(child)
        child.close()
        if let ownerWindow, let previousResponder { ownerWindow.makeFirstResponder(previousResponder) }
        model = nil
    }

    func windowDidResignKey(_ notification: Notification) { dismiss() }

    func windowDidBecomeKey(_ notification: Notification) {
        if let panel, let search = findSearchField(in: panel.contentView) {
            panel.initialFirstResponder = search
            panel.makeFirstResponder(search)
        }
    }

    /// Arrow keys wrap over the same flattened order displayed by the grouped results.
    func moveSelection(offset: Int) {
        let flattened = results
        guard !flattened.isEmpty else { selectedID = nil; return }
        let current = flattened.firstIndex { $0.id == selectedID } ?? 0
        let index = (current + offset % flattened.count + flattened.count) % flattened.count
        selectedID = flattened[index].id
    }

    /// Runs only after the child panel is gone and the owner's responder has been restored.
    func runSelected() {
        guard let entry = results.first(where: { $0.id == selectedID }) else { return }
        choose(entry)
    }

    func choose(_ entry: PaletteEntry) {
        guard let model else { dismiss(); return }
        dismiss()
        Task { @MainActor in
            await Task.yield()
            switch entry.action {
            case let .command(command): command.perform(model: model)
            case let .specification(id): model.select(.specification(id))
            case let .discussion(id):
                do { try await model.conversations?.showEditingOrigin(conversationID: id) }
                catch { model.alert = WorkbenchAlert(title: "Discussion unavailable", error: error) }
            }
        }
    }

    private func handle(_ event: NSEvent) -> Bool {
        guard let panel else { return false }
        if event.type == .leftMouseDown || event.type == .rightMouseDown {
            if event.window !== panel { dismiss() }
            return false
        }
        guard event.window === panel else { return false }
        switch event.keyCode {
        case 125: moveSelection(offset: 1); return true
        case 126: moveSelection(offset: -1); return true
        case 36, 76: runSelected(); return true
        case 53: dismiss(); return true
        default: return false
        }
    }

    private func rankResults() {
        sections = PaletteResults.sections(entries: entries, query: query)
        selectedID = results.first?.id
        if let panel {
            NSAccessibility.post(element: panel, notification: .announcementRequested,
                userInfo: [.announcement: "\(results.count) results", .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        }
    }

    private func makeEntries(model: WorkbenchViewModel) -> [PaletteEntry] {
        var result = PaletteCommand.allCases.filter { $0.isAvailable(model: model) }.map { $0.entry(model: model) }
        if let catalog = model.catalog {
            for project in catalog.projects {
                for specification in project.specifications {
                    result.append(specificationEntry(specification, project: project.label))
                }
            }
            for specification in catalog.standaloneSpecs {
                result.append(specificationEntry(specification, project: "Opened specification"))
            }
        }
        if let specificationID = model.selectedSpecification?.id, let workspace = model.conversations {
            let discussions = workspace.discussionSummaries.values.filter { $0.specificationId == specificationID }.sorted {
                if $0.latestMessageOrdinal != $1.latestMessageOrdinal { return ($0.latestMessageOrdinal ?? 0) > ($1.latestMessageOrdinal ?? 0) }
                return $0.ordinal > $1.ordinal
            }
            result += discussions.map {
                PaletteEntry(id: "discussion:\($0.id)", group: .discussions,
                    label: $0.title.isEmpty ? "Untitled discussion" : $0.title,
                    detail: $0.resolved ? "Resolved" : nil, action: .discussion($0.id))
            }
        }
        return result
    }

    private func specificationEntry(_ specification: SpecificationRow, project: String) -> PaletteEntry {
        PaletteEntry(id: "specification:\(specification.id)", group: .specifications, label: specification.title,
            detail: specification.available ? project : "\(project) · Unavailable", action: .specification(specification.id))
    }

    private func findSearchField(in view: NSView?) -> NSSearchField? {
        guard let view else { return nil }
        if let search = view as? NSSearchField { return search }
        return view.subviews.lazy.compactMap { self.findSearchField(in: $0) }.first
    }
}

/// Allows the transient panel to receive native search-field keyboard input.
private final class PalettePanel: NSPanel {
    override var canBecomeKey: Bool { true }
}

extension WorkbenchViewModel {
    /// Opens the palette only after an explicit View-menu or keyboard command.
    func showCommandPalette() { commandPalette.show(model: self) }
}
