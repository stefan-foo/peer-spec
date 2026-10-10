import AppKit
import SwiftUI

/// Exercises Tab through a production sheet and bridge, with the unified workbench toolbar mounted.
@MainActor enum LocationCompletionChecks {
    static func run() async throws {
        let root = FileManager.default.temporaryDirectory.resolvingSymlinksInPath()
            .appendingPathComponent("peer-spec-location-ui-\(UUID().uuidString)")
        let retainFixture = CommandLine.arguments.contains("--retain-location-fixture")
        defer { if !retainFixture { try? FileManager.default.removeItem(at: root) } }
        let projectURL = root.appendingPathComponent("project")
        for path in [".specs/example", "docs/team one", "docs/team two", "docs/日本語"] {
            try FileManager.default.createDirectory(at: projectURL.appendingPathComponent(path), withIntermediateDirectories: true)
        }
        try Data("# Completion\n".utf8).write(to: projectURL.appendingPathComponent(".specs/example/README.md"))
        let storage = root.appendingPathComponent("state").path
        // One workbench may hold a data directory, so seed it in a scope that ends before the model opens it.
        let added = try await { () async throws -> AddProjectResult in
            let setup = try await Workbench(dataDirectory: storage, interface: "LocationCompletionChecks setup")
            return try await setup.addProject(operationId: UUID().uuidString, path: projectURL.path, label: "Location completion", trust: .trusted)
        }()
        let model = WorkbenchViewModel(arguments: ["LocationCompletionChecks", "--data-directory", storage])
        await model.start()
        guard let core = model.workbench else { fatalError("model did not open the data directory") }
        guard let project = model.catalog?.projects.first(where: { $0.id == added.projectId }) else { fatalError("Missing project") }
        model.select(.document(specificationID: project.specifications[0].id, relativePath: "README.md"))
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
            styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        defer { window.close() }
        window.contentViewController = NSHostingController(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        NSApp.setActivationPolicy(.regular)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        try await wait("mounted workbench") { window.toolbar != nil }
        try await Task.sleep(for: .milliseconds(350))
        model.showRootSettings(for: project)
        try await wait("root sheet") { window.attachedSheet != nil }
        guard let sheet = window.attachedSheet else { fatalError("Missing root sheet") }
        try await wait("location field") { field("discovery-root-0", in: sheet.contentView) != nil }
        guard let location = field("discovery-root-0", in: sheet.contentView) else { fatalError("Missing native input") }
        sheet.makeFirstResponder(location)
        guard let editor = location.currentEditor() as? NSTextView else { fatalError("Missing field editor") }
        replace(editor, with: ".sp")
        editor.doCommand(by: #selector(NSResponder.insertTab(_:)))
        try await wait("hidden root completion") { model.rootSettingsDraft?.roots[0] == ".specs/" }
        require(sheet.firstResponder === editor, "Completion must keep input focus")
        editor.doCommand(by: #selector(NSResponder.insertTab(_:)))
        try await wait("nested completion") { model.rootSettingsDraft?.roots[0] == ".specs/example/" }
        editor.undoManager?.undo()
        require(editor.string == ".specs/", "Native undo must restore the preceding path")
        replace(editor, with: "docs/tea")
        editor.doCommand(by: #selector(NSResponder.insertTab(_:)))
        try await wait("common prefix") { model.rootSettingsDraft?.roots[0] == "docs/team " }
        // The real AppKit menu remains available for the separate keyboard walkthrough.
        replace(editor, with: "docs/日")
        editor.doCommand(by: #selector(NSResponder.insertTab(_:)))
        try await wait("Unicode completion") { model.rootSettingsDraft?.roots[0] == "docs/日本語/" }
        replace(editor, with: "../")
        editor.doCommand(by: #selector(NSResponder.insertTab(_:)))
        try await wait("invalid path diagnostic") { model.rootSettingsFailure != nil }
        require(editor.string == "../", "Invalid input must remain editable")
        replace(editor, with: ".sp")
        editor.doCommand(by: #selector(NSResponder.insertTab(_:)))
        editor.insertText("x", replacementRange: editor.selectedRange())
        try await Task.sleep(for: .milliseconds(200))
        require(editor.string == ".spx", "Editing must reject a late completion")
        editor.doCommand(by: #selector(NSResponder.insertBacktab(_:)))
        require(location.currentEditor() == nil, "Shift-Tab must retain native focus navigation")
        sheet.makeFirstResponder(location)
        replace(editor, with: ".sp")
        editor.doCommand(by: #selector(NSResponder.insertTab(_:)))
        try await wait("final completion") { model.rootSettingsDraft?.roots[0] == ".specs/" }
        let beforeSave = try await core.listCatalog()
        require(beforeSave.projects[0].roots == project.roots, "Completion must not save settings")
        let output = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/location-ui-validation")
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        for (name, size, appearance) in [
            ("regular-light", NSSize(width: 1280, height: 820), NSAppearance.Name.aqua),
            ("compact-dark", NSSize(width: 900, height: 600), NSAppearance.Name.darkAqua)
        ] {
            window.appearance = NSAppearance(named: appearance)
            sheet.appearance = window.appearance
            window.setContentSize(size)
            try await Task.sleep(for: .milliseconds(250))
            window.layoutIfNeeded()
            require(window.frame.contains(sheet.frame), "Location sheet must stay inside the app window")
            require(location.bounds.width > 350 && location.bounds.height < 35, "Input must fit beside Remove")
            try capture(window, to: output.appendingPathComponent(name + ".png"))
            try capture(sheet, to: output.appendingPathComponent(name + "-locations.png"))
        }
        await model.saveRootSettings()
        require(model.rootSettingsDraft == nil && model.rootSettingsFailure == nil, "Completed roots must save")
        let reopened = try await core.listCatalog()
        require(reopened.projects[0].roots[0] == ".specs/", "Saved completion must survive reopening")
        print("LOCATION_TAB_NESTED_COMMON_PREFIX_UNICODE_UNDO_AND_CANCELLATION=PASS")
        print("LOCATION_SAVE_AND_PRODUCTION_SHEET_LAYOUT=PASS")
        print("LOCATION_UI_EVIDENCE=\(output.path)")
        if retainFixture { print("LOCATION_UI_FIXTURE=\(root.path)") }
    }

    private static func require(_ condition: Bool, _ message: String) {
        if !condition { fatalError(message) }
    }

    private static func replace(_ editor: NSTextView, with value: String) {
        editor.insertText(value, replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
    }

    private static func field(_ identifier: String, in view: NSView?) -> NSTextField? {
        guard let view else { return nil }
        if let field = view as? NSTextField, field.accessibilityIdentifier() == identifier { return field }
        return view.subviews.lazy.compactMap { field(identifier, in: $0) }.first
    }

    private static func wait(_ label: String, until condition: () -> Bool) async throws {
        for _ in 0..<120 {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(25))
        }
        fatalError("Timed out: \(label)")
    }

    private static func capture(_ window: NSWindow, to path: URL) throws {
        guard let view = window.contentView?.superview,
              let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { fatalError("Missing window capture") }
        view.cacheDisplay(in: view.bounds, to: bitmap)
        guard let png = bitmap.representation(using: .png, properties: [:]) else { fatalError("Missing PNG") }
        try png.write(to: path)
    }
}
