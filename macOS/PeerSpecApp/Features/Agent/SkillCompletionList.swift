import AppKit
import SwiftUI

/// Bridges the popup's value updates; AppKit owns scrolling and reuses only the visible rows.
struct SkillCompletionOptions: NSViewRepresentable {
    @ObservedObject var controller: SkillCompletionController

    func makeNSView(context: Context) -> SkillCompletionListView { SkillCompletionListView() }

    func updateNSView(_ view: SkillCompletionListView, context: Context) {
        view.update(controller: controller)
    }
}

/// A same-window completion surface. Scrolling neither publishes composer state nor takes editor focus.
@MainActor
final class SkillCompletionListView: NSVisualEffectView, NSTableViewDataSource, NSTableViewDelegate {
    private let scrollView = NSScrollView()
    private let table = SkillCompletionTableView()
    private let status = NSTextField(labelWithString: "")
    private let diagnostic = NSTextField(wrappingLabelWithString: "")
    private weak var controller: SkillCompletionController?
    private var skills: [AgentSkill] = []
    private var resultsRevision: UInt64?
    private var needsSelectionReveal = false

    init() {
        super.init(frame: .zero)
        identifier = NSUserInterfaceItemIdentifier("skill-completion-options")
        material = .popover
        blendingMode = .withinWindow
        state = .active
        wantsLayer = true
        layer?.cornerRadius = 6
        layer?.borderWidth = 1
        layer?.masksToBounds = true
        table.addTableColumn(NSTableColumn(identifier: NSUserInterfaceItemIdentifier("skill")))
        table.headerView = nil
        table.style = .plain
        table.backgroundColor = .clear
        table.rowHeight = 46
        table.intercellSpacing = NSSize(width: 0, height: 2)
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.allowsMultipleSelection = false
        table.delegate = self
        table.dataSource = self
        table.chooseRow = { [weak self] row in
            guard let self, self.skills.indices.contains(row) else { return }
            self.controller?.select(self.skills[row])
        }
        table.setAccessibilityLabel("Skills")
        scrollView.documentView = table
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        status.textColor = .secondaryLabelColor
        diagnostic.font = .preferredFont(forTextStyle: .caption1)
        diagnostic.textColor = .secondaryLabelColor
        diagnostic.maximumNumberOfLines = 3
        diagnostic.lineBreakMode = .byTruncatingTail
        addSubview(scrollView)
        addSubview(status)
        addSubview(diagnostic)
    }

    required init?(coder: NSCoder) { nil }
    override var acceptsFirstResponder: Bool { false }

    func update(controller: SkillCompletionController) {
        self.controller = controller
        let resultsChanged = resultsRevision != controller.resultsRevision
        resultsRevision = controller.resultsRevision
        if skills != controller.matches {
            skills = controller.matches
            table.reloadData()
        }
        if skills.indices.contains(controller.selectedIndex),
           resultsChanged || table.selectedRow != controller.selectedIndex {
            table.selectRowIndexes(IndexSet(integer: controller.selectedIndex), byExtendingSelection: false)
            needsSelectionReveal = true
        }
        scrollView.isHidden = skills.isEmpty
        status.isHidden = !skills.isEmpty
        status.stringValue = controller.isLoading ? "Loading skills…" : "No matching skills"
        diagnostic.stringValue = controller.diagnostic ?? ""
        diagnostic.toolTip = controller.diagnostic
        diagnostic.isHidden = controller.diagnostic == nil
        needsLayout = true
    }

    override func layout() {
        super.layout()
        layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.6).cgColor
        let diagnosticHeight: CGFloat = diagnostic.isHidden ? 0 : min(44, bounds.height / 2)
        diagnostic.frame = NSRect(x: 10, y: 4, width: max(0, bounds.width - 20), height: diagnosticHeight)
        scrollView.frame = NSRect(x: 0, y: 4 + diagnosticHeight, width: bounds.width,
                                  height: max(0, bounds.height - 8 - diagnosticHeight))
        status.frame = scrollView.frame.insetBy(dx: 10, dy: 10)
        if needsSelectionReveal, table.selectedRow >= 0 {
            scrollView.layoutSubtreeIfNeeded()
            table.scrollRowToVisible(table.selectedRow)
            needsSelectionReveal = false
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsLayout = true
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        var ancestor = superview
        while let view = ancestor {
            if let overlay = view as? ReaderDiscussionOverlay {
                overlay.skillCompletionView = self
                break
            }
            ancestor = view.superview
        }
    }

    /// The popup also consumes wheels over diagnostics, so they cannot reach the discussion underneath.
    func scrollTarget(at point: NSPoint, from coordinateSpace: NSView?) -> NSView? {
        guard window != nil, !isHiddenOrHasHiddenAncestor,
              visibleRect.contains(convert(point, from: coordinateSpace)) else { return nil }
        if !scrollView.isHidden, scrollView.bounds.contains(scrollView.convert(point, from: coordinateSpace)) {
            return scrollView
        }
        return self
    }

    override func scrollWheel(with event: NSEvent) {}

    func numberOfRows(in tableView: NSTableView) -> Int { skills.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard skills.indices.contains(row) else { return nil }
        let identifier = NSUserInterfaceItemIdentifier("skill-option")
        let cell = tableView.makeView(withIdentifier: identifier, owner: self) as? SkillCompletionCell
            ?? SkillCompletionCell()
        cell.identifier = identifier
        let skill = skills[row]
        cell.update(skill: skill)
        cell.choose = { [weak controller] in controller?.select(skill) }
        return cell
    }
}

/// Mouse and accessibility activation select a skill without moving the composer's first responder.
@MainActor
private final class SkillCompletionTableView: NSTableView {
    var chooseRow: ((Int) -> Void)?
    override var acceptsFirstResponder: Bool { false }

    override func mouseDown(with event: NSEvent) {
        let index = row(at: convert(event.locationInWindow, from: nil))
        if index >= 0 { chooseRow?(index) }
    }
}

/// Reusable native labels keep row measurement fixed and expose the exact origin to accessibility.
@MainActor
private final class SkillCompletionCell: NSTableCellView {
    private let name = NSTextField(labelWithString: "")
    private let origin = NSTextField(labelWithString: "")
    private let detail = NSTextField(labelWithString: "")
    var choose: (() -> Void)?

    init() {
        super.init(frame: .zero)
        name.font = .systemFont(ofSize: NSFont.systemFontSize, weight: .medium)
        for label in [name, origin, detail] {
            label.usesSingleLineMode = true
            label.lineBreakMode = .byTruncatingTail
            addSubview(label)
        }
        origin.font = .preferredFont(forTextStyle: .caption1)
        origin.textColor = .secondaryLabelColor
        detail.font = origin.font
        detail.textColor = .secondaryLabelColor
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
    }

    required init?(coder: NSCoder) { nil }

    func update(skill: AgentSkill) {
        name.stringValue = skill.name
        origin.stringValue = skill.origin
        detail.stringValue = skill.description
        toolTip = skill.path
        setAccessibilityLabel("\(skill.name), \(skill.origin). \(skill.description)")
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let width = max(0, bounds.width - 20)
        let originWidth = min(width * 0.45, ceil(origin.intrinsicContentSize.width) + 8)
        name.frame = NSRect(x: 10, y: 25, width: max(0, width - originWidth - 8), height: 17)
        origin.frame = NSRect(x: bounds.width - 10 - originWidth, y: 25, width: originWidth, height: 16)
        detail.frame = NSRect(x: 10, y: 7, width: width, height: 15)
    }

    override func accessibilityPerformPress() -> Bool {
        guard let choose else { return false }
        choose()
        return true
    }
}
