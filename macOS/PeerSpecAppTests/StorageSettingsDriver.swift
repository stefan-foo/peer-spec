import AppKit
import SwiftUI

/// Checks the production settings surface and async storage bridge with disposable local data.
@main
@MainActor
struct StorageSettingsDriver {
    static func main() {
        let application = NSApplication.shared
        let delegate = StorageTestDelegate()
        application.delegate = delegate
        application.setActivationPolicy(.regular)
        withExtendedLifetime(delegate) { application.run() }
    }

    static func runChecks() async throws {
        guard CommandLine.arguments.count == 2 else { fatalError("Pass a disposable fixture directory") }
        NSApp.accessibilitySetValue(true, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
        let root = URL(fileURLWithPath: CommandLine.arguments[1])
        let state = root.appendingPathComponent("state")
        let source = root.appendingPathComponent("spec")
        try FileManager.default.createDirectory(at: source, withIntermediateDirectories: true)
        try Data("# Retained specification\n".utf8).write(to: source.appendingPathComponent("README.md"))
        let model = WorkbenchViewModel(arguments: ["StorageSettingsDriver", "--data-directory", state.path])
        await model.start()
        guard let workbench = model.workbench else { fatalError("Workbench unavailable") }
        let spec = try await workbench.openSpecification(path: source.path)
        let draft = try await workbench.startChatDraft(specificationId: spec.id, draftId: UUID().uuidString)
        let saved = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision,
                                                   title: "Retained discussion", body: "Keep this discussion")
        let receipt = try await workbench.submitAndAct(request: SubmitRequest(draftId: saved.id, draftRevision: saved.revision,
            submissionId: UUID().uuidString, contentDigest: "fixture", mode: .post, targetRun: nil, choice: nil, refinementId: nil))
        // Match the reported large run inventory through the real async bridge and settings view.
        let orphans = (0..<600).map { _ in
            state.appendingPathComponent("agent-runs/\(UUID().uuidString)/scratch")
        }
        for orphan in orphans {
            try FileManager.default.createDirectory(at: orphan, withIntermediateDirectories: true)
            try Data(repeating: 120, count: 8192).write(to: orphan.appendingPathComponent("diagnostics.jsonl"))
        }
        let presenter = StorageSettings(workbench: workbench)
        await presenter.refresh()
        guard presenter.canClear, presenter.usage?.reclaimableBytes == UInt64(orphans.count) * 8192 else {
            fatalError("Storage sizes are wrong")
        }

        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 720, height: 480),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.title = "Peer Spec Settings"
        window.appearance = NSAppearance(named: .aqua)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: AppSettingsView(model: model))
        window.makeKeyAndOrderFront(nil)
        defer { window.close() }
        try await waitUntil { elements(window).contains { label($0) == "Storage" } }
        press(elements(window).first { label($0) == "Storage" })
        try await waitUntil { element(window, "storage-totals") != nil }
        try snapshot(window, "storage-settings-light")
        let visibleText = labels(window).joined(separator: " ")
        guard visibleText.contains("Agent run files"), visibleText.contains("Discussions and history"),
              visibleText.contains("Git worktrees") else { fatalError("Storage categories are missing") }
        let help = elements(window).first { label($0) == "Storage cleanup help" }
        press(help)
        try await waitUntil {
            NSApp.windows.contains { $0 !== window && $0.isVisible && labels($0).joined().contains("Sizes are summed file lengths") }
        }
        guard let popover = NSApp.windows.first(where: {
            $0 !== window && $0.isVisible && labels($0).joined().contains("Sizes are summed file lengths")
        }) else { fatalError("Storage help has no visible popover window") }
        try snapshot(popover, "storage-settings-help")
        press(help)
        try await waitUntil { !popover.isVisible }
        press(element(window, "clear-temporary-storage"))
        try await waitUntil { NSApp.windows.contains { $0.isVisible && labels($0).contains("Clear temporary files?") } }
        guard let confirmation = NSApp.windows.first(where: { $0 !== window && $0.isVisible && labels($0).contains("Clear temporary files?") }) else {
            fatalError("Missing cleanup confirmation")
        }
        guard labels(confirmation).contains(where: { $0.contains("Specifications, discussions, answers") }) else {
            fatalError("Confirmation must explain retained data")
        }
        press(elements(confirmation).first { label($0) == "Cancel" })
        try await waitUntil { !confirmation.isVisible }
        guard orphans.allSatisfy({ FileManager.default.fileExists(atPath: $0.path) }) else {
            fatalError("Cancel removed files")
        }

        press(element(window, "clear-temporary-storage"))
        try await waitUntil {
            NSApp.windows.contains { $0 !== window && $0.isVisible && labels($0).contains("Clear temporary files?") }
        }
        guard let cleanupConfirmation = NSApp.windows.first(where: {
            $0 !== window && $0.isVisible && labels($0).contains("Clear temporary files?")
        }) else { fatalError("Missing repeated cleanup confirmation") }
        press(elements(cleanupConfirmation).first { label($0) == "Clear temporary files" })
        try await waitUntil { element(window, "storage-cleanup-completion") != nil }
        await presenter.refresh()
        guard presenter.failure == nil, !presenter.canClear,
              orphans.allSatisfy({ !FileManager.default.fileExists(atPath: $0.path) }) else {
            fatalError("Cleanup bridge failed")
        }
        let messages = try await workbench.listMessages(conversationId: receipt.conversationId, after: 0)
        guard messages.first?.body == "Keep this discussion" else { fatalError("Cleanup lost the discussion") }
        press(element(window, "refresh-storage"))
        try await waitUntil {
            labels(window).joined().contains("\(StorageSettings.format(0)) available to clear")
        }
        window.appearance = NSAppearance(named: .darkAqua)
        try await Task.sleep(for: .milliseconds(100))
        try snapshot(window, "storage-settings-dark-cleared")
        window.setContentSize(NSSize(width: 900, height: 600))
        try snapshot(window, "storage-settings-expanded")
        // The core admits one workbench per data directory, so read the persisted discussion through the model's own workbench.
        let retained = try await workbench.listMessages(conversationId: receipt.conversationId, after: 0)
        guard retained.first?.body == "Keep this discussion" else { fatalError("Restart lost discussion") }
        print("NATIVE_STORAGE_SIZES=PASS HELP_POPOVER=PASS CONFIRMATION_CANCEL=PASS CLEANUP_BRIDGE=PASS DISCUSSION_REOPEN=PASS")
    }

    private static func elements(_ window: NSWindow) -> [NSObject] {
        func walk(_ object: NSObject) -> [NSObject] {
            [object] + ((attribute(object, "accessibilityChildren") as? [NSObject]) ?? []).flatMap { walk($0) }
        }
        return walk(window)
    }
    private static func element(_ window: NSWindow, _ identifier: String) -> NSObject? {
        elements(window).first { (attribute($0, "accessibilityIdentifier") as? String) == identifier }
    }
    private static func labels(_ window: NSWindow) -> [String] { elements(window).compactMap { label($0) } }
    private static func label(_ element: NSObject?) -> String? {
        attribute(element, "accessibilityLabel") as? String ?? attribute(element, "accessibilityValue") as? String
    }
    private static func attribute(_ object: NSObject?, _ name: String) -> AnyObject? {
        let selector = NSSelectorFromString(name)
        guard let object, object.responds(to: selector) else { return nil }
        return object.perform(selector)?.takeUnretainedValue()
    }
    private static func press(_ object: NSObject?) {
        if let button = object as? NSButton {
            button.performClick(nil)
            return
        }
        let selector = NSSelectorFromString("accessibilityPerformPress")
        guard let object, object.responds(to: selector) else { fatalError("Missing native action") }
        _ = object.perform(selector)
    }
    private static func snapshot(_ window: NSWindow, _ name: String) throws {
        window.displayIfNeeded()
        guard let view = window.contentView?.superview,
              let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { fatalError("Missing bitmap") }
        view.cacheDisplay(in: view.bounds, to: bitmap)
        guard let data = bitmap.representation(using: .png, properties: [:]) else { fatalError("Missing PNG") }
        try data.write(to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/\(name).png"))
    }
    private static func waitUntil(line: UInt = #line, _ condition: @MainActor () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(15))
        while !condition() {
            if ContinuousClock.now >= deadline {
                for window in NSApp.windows {
                    FileHandle.standardError.write(Data("STORAGE_TIMEOUT: \(labels(window))\n".utf8))
                }
                fatalError("Storage UI condition at line \(line) timed out")
            }
            try await Task.sleep(for: .milliseconds(50))
        }
    }
}

/// Retains the async checks while AppKit services the production settings window.
@MainActor
final class StorageTestDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        Task {
            do {
                try await StorageSettingsDriver.runChecks()
                NSApp.terminate(nil)
            } catch {
                FileHandle.standardError.write(Data("Storage checks failed: \(error)\n".utf8))
                exit(1)
            }
        }
    }
}
