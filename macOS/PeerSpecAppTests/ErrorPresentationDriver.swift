import AppKit
import SwiftUI

/// Exercises nonmodal workbench failures in the production window and representative narrow layouts.
@main
@MainActor
struct ErrorPresentationDriver {
    static func main() {
        let application = NSApplication.shared
        let delegate = ErrorPresentationTestDelegate()
        application.delegate = delegate
        application.setActivationPolicy(.regular)
        withExtendedLifetime(delegate) { application.run() }
    }

    /// Severity and wording come from the core's stable `code`; the message is detail and is never parsed.
    static func checkPresenterByCode() {
        func check(_ condition: Bool, _ name: String) {
            guard condition else { fatalError("Error presenter: \(name)") }
        }
        let busy = WorkbenchErrorPresentation.present(WorkbenchError.NotAdmitted(code: "not_admitted", message: "lane busy"))
        check(busy.severity == .information && busy.summary.contains("Try again") && busy.detail == "lane busy",
              "not_admitted is a calm busy state that keeps the core message as detail")
        check(WorkbenchErrorPresentation.isCancellation(WorkbenchError.Cancelled(code: "cancelled", message: "stopped"))
              && WorkbenchErrorPresentation.isCancellation(CancellationError())
              && !WorkbenchErrorPresentation.isCancellation(WorkbenchError.unavailable("not cancelled")),
              "only cancelled operations are cancellations")
        let network = WorkbenchErrorPresentation.present(
            WorkbenchError.GitFailed(kind: .network, code: "git_network", message: "could not resolve host"))
        check(network.severity == .error && network.summary.contains("network connection")
              && network.detail == "could not resolve host", "git_network asks to check the connection")
        let authentication = WorkbenchErrorPresentation.present(
            WorkbenchError.GitFailed(kind: .authentication, code: "git_authentication", message: "denied"))
        check(authentication.summary.contains("credentials"), "git_authentication asks to check credentials")
        let conflict = WorkbenchErrorPresentation.present(
            WorkbenchError.GitFailed(kind: .conflict, code: "git_conflict", message: "merge conflict"))
        check(conflict.severity == .warning && conflict.summary.contains("conflict"), "git_conflict is a warning")
        let interrupted = WorkbenchErrorPresentation.present(
            WorkbenchError.GitFailed(kind: .interrupted, code: "git_interrupted", message: "killed"))
        check(interrupted.summary.contains("interrupted"), "git_interrupted names the interruption")
        check(WorkbenchErrorPresentation.describe(WorkbenchError.GitFailed(kind: .other, code: "git_failed", message: "fatal: bad ref"))
              == "fatal: bad ref", "git_failed shows the core message")
        check(WorkbenchErrorPresentation.present(code: "git_network", message: "unrelated text").summary
              == network.summary, "the code selects the text, not the message")
        check(WorkbenchErrorPresentation.describe(WorkbenchError.Io(code: "io", message: "network unreachable"))
              == "network unreachable", "message wording never changes the presentation")
        check(WorkbenchErrorPresentation.present(WorkbenchError.StoreRefused(
            refusal: .needsFreshStart(path: "/data"), code: "store_refused", message: "start fresh")).summary == "start fresh",
              "store_refused shows the core message")
        let ended = WorkbenchErrorPresentation.present(
            WorkbenchError.SteeringTargetEnded(code: "steering_target_ended", message: "the turn ended"))
        check(ended.severity == .warning && ended.summary.contains("draft is kept") && ended.detail == "the turn ended",
              "steering_target_ended names the typed reason and keeps the core message as detail")
        let closed = WorkbenchErrorPresentation.present(WorkbenchError.Closed(code: "closed", message: "workbench closed"))
        check(closed.severity == .error && closed.summary.contains("closed") && closed.detail == "workbench closed",
              "closed explains that the data folder was released")
        check(WorkbenchErrorPresentation.mayHaveTakenEffect(WorkbenchError.OutcomeUnknown(code: "outcome_unknown", message: "?"))
              && WorkbenchErrorPresentation.mayHaveTakenEffect(WorkbenchError.Io(code: "io", message: "disk"))
              && WorkbenchErrorPresentation.mayHaveTakenEffect(CancellationError())
              && !WorkbenchErrorPresentation.mayHaveTakenEffect(
                  WorkbenchError.ModeChangePending(code: "mode_change_pending", message: "pending"))
              && !WorkbenchErrorPresentation.mayHaveTakenEffect(
                  WorkbenchError.SteeringTargetEnded(code: "steering_target_ended", message: "ended"))
              && !WorkbenchErrorPresentation.mayHaveTakenEffect(WorkbenchError.Conflict(code: "conflict", message: "changed")),
              "only uncertain failures send the caller to the receipt before a retry")
        let unknown = WorkbenchErrorPresentation.present(WorkbenchError.Unavailable(code: "future_code", message: "from a newer core"))
        check(unknown.severity == .error && unknown.text == "from a newer core", "an unknown code shows the core message as an error")
    }

    static func runChecks() async throws {
        checkPresenterByCode()
        NSApp.accessibilitySetValue(true, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
        let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
        let specURL = root.appendingPathComponent("spec", isDirectory: true)
        try FileManager.default.createDirectory(at: specURL, withIntermediateDirectories: true)
        try Data("# Error fixture\n\nExisting document content.\n".utf8).write(to: specURL.appendingPathComponent("README.md"))

        // One workbench may hold a data directory, so seed it in a scope that ends before the model opens it.
        let (spec, draft) = try await { () async throws -> (SpecificationRow, Draft) in
            let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path,
                                                interface: "ErrorPresentationDriver setup")
            let spec = try await workbench.openSpecification(path: specURL.path)
            let emptyDraft = try await workbench.startChatDraft(specificationId: spec.id, draftId: UUID().uuidString)
            let draft = try await workbench.saveDraft(draftId: emptyDraft.id, expectedRevision: emptyDraft.revision,
                title: "Error fixture", body: "Unsent text survives the application error.")
            return (spec, draft)
        }()
        let model = WorkbenchViewModel(arguments: ["ErrorPresentationDriver", "--data-directory", root.appendingPathComponent("state").path])
        await model.start()
        await model.openSpecification(path: specURL.path)
        model.selectDocument(path: "README.md")
        guard let workspace = model.conversations else { fatalError("Missing production conversation workspace") }
        await workspace.load(specificationID: spec.id)
        guard let session = workspace.sessions[draft.id] else { fatalError("Missing fixture draft session") }
        workspace.selectDiscussion(specificationID: spec.id, draftID: session.id)
        session.body = "Unsent text survives the application error."
        model.isChatVisible = true

        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 700),
            styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        window.toolbarStyle = .unified
        window.appearance = NSAppearance(named: .aqua)
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.contentViewController = NSHostingController(rootView: WorkbenchView(model: model)
            .frame(minWidth: 900, minHeight: 600))
        window.makeKeyAndOrderFront(nil)
        defer { NSApp.windows.forEach { $0.close() } }

        try await waitUntil { element(window, identifier: "workbench-title") != nil && element(window, identifier: "toggle-discussions") != nil }
        try await waitUntil { model.documentSnapshot != nil && !model.isLoadingDocument }
        await model.openSpecification(path: root.appendingPathComponent("missing-spec").path)
        try await waitUntil { element(window, identifier: "workbench-error-banner") != nil }
        guard let alert = model.alert,
              WorkbenchErrorPresentation.describe(WorkbenchError.invalidInput("Typed path failure")) == "Typed path failure",
              alert.message.contains("missing-spec"), model.selectedSpecification?.id == spec.id,
              model.selectedDocument?.relativePath == "README.md", session.body == "Unsent text survives the application error." else {
            fatalError("Application failure lost its core diagnostic, selection, document or draft")
        }
        guard window.attachedSheet == nil,
              !NSApp.windows.contains(where: { $0 != window && $0.isVisible && $0.level == .modalPanel }) else {
            fatalError("Application failure presented a modal window")
        }
        guard let banner = element(window, identifier: "workbench-error-banner"),
              let bannerFrame = frame(banner),
              let projects = elements(window).first(where: {
                  (attribute($0, "accessibilityLabel") as? String ?? attribute($0, "accessibilityValue") as? String) == "Projects"
              }),
              let projectsFrame = frame(projects),
              bannerFrame.minY >= projectsFrame.maxY else {
            fatalError("The error banner overlaps the native project header")
        }
        try snapshot(window, name: "error-presentation-workbench")
        guard let dismiss = element(window, identifier: "dismiss-workbench-error") else { fatalError("Missing native dismissal action") }
        _ = dismiss.perform(NSSelectorFromString("accessibilityPerformPress"))
        try await waitUntil { model.alert == nil && element(window, identifier: "workbench-error-banner") == nil }
        guard model.selectedDocument?.relativePath == "README.md", session.body == "Unsent text survives the application error." else {
            fatalError("Dismissing the application failure disturbed selection or draft")
        }

        let longMessage = String(repeating: "The selected operation could not be completed because the source is unavailable. ", count: 9)
        model.alert = WorkbenchAlert(title: "Couldn’t complete operation", message: longMessage)
        window.setContentSize(NSSize(width: 900, height: 700))
        try await waitUntil { labels(window).contains { $0.contains("Couldn’t complete operation") } }
        try snapshot(window, name: "error-presentation-light-narrow")
        window.appearance = NSAppearance(named: .darkAqua)
        try await Task.sleep(for: .milliseconds(180))
        try snapshot(window, name: "error-presentation-dark-narrow")
        guard element(window, identifier: "dismiss-workbench-error") != nil,
              labels(window).contains(where: { $0.contains("unavailable") }) else {
            fatalError("Narrow error notice clipped its message or dismissal action")
        }

        session.failure = longMessage
        let editor = DetachedConversationWindow(session: session, didClose: {})
        let editorWindow = editor.window
        editorWindow.orderFront(nil)
        try await waitUntil { labels(editorWindow).contains(where: { $0.contains("source is unavailable") }) }
        try snapshot(editorWindow, name: "error-presentation-conversation-editor")
        guard let postComment = element(editorWindow, identifier: "post-comment"),
              let postFrame = frame(postComment),
              editorWindow.frame.intersects(postFrame), postFrame.width > 0, postFrame.height > 0 else {
            fatalError("Conversation error notice obscured or removed the reachable post-comment control")
        }
        print("NATIVE_ERROR_PRESENTATION=PASS CODE_PRESENTER=PASS DISMISS_PRESERVES_STATE=PASS NARROW_EDITOR=PASS LIGHT_DARK=CAPTURED")
    }

    private static func elements(_ window: NSWindow) -> [NSObject] {
        var visited = Set<ObjectIdentifier>()
        func visit(_ value: Any, depth: Int) -> [NSObject] {
            guard depth < 40, let element = value as? NSObject,
                  visited.insert(ObjectIdentifier(element)).inserted else { return [] }
            let children = attribute(element, "accessibilityChildren") as? [Any] ?? []
            return [element] + children.flatMap { visit($0, depth: depth + 1) }
        }
        return visit(window, depth: 0)
    }

    private static func attribute(_ element: NSObject?, _ name: String) -> AnyObject? {
        let selector = NSSelectorFromString(name)
        guard let element, element.responds(to: selector) else { return nil }
        return element.perform(selector)?.takeUnretainedValue()
    }

    private static func element(_ window: NSWindow, identifier: String) -> NSObject? {
        elements(window).first { attribute($0, "accessibilityIdentifier") as? String == identifier }
    }

    /// KVC boxes AppKit's struct-valued geometry; NSObject.perform only supports object returns.
    private static func frame(_ element: NSObject) -> NSRect? {
        guard element.responds(to: NSSelectorFromString("accessibilityFrame")) else { return nil }
        return (element.value(forKey: "accessibilityFrame") as? NSValue)?.rectValue
    }

    private static func labels(_ window: NSWindow) -> [String] {
        elements(window).compactMap { attribute($0, "accessibilityLabel") as? String ?? attribute($0, "accessibilityValue") as? String }
    }

    private static func snapshot(_ window: NSWindow, name: String) throws {
        guard let view = window.contentView?.superview,
              let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
            throw CocoaError(.fileWriteUnknown, userInfo: [NSLocalizedDescriptionKey: "Could not capture full native window frame for \(name)."])
        }
        view.cacheDisplay(in: view.bounds, to: bitmap)
        guard let data = bitmap.representation(using: .png, properties: [:]) else {
            throw CocoaError(.fileWriteUnknown, userInfo: [NSLocalizedDescriptionKey: "Could not encode native window screenshot for \(name)."])
        }
        try data.write(to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/\(name).png"))
    }

    private static func waitUntil(line: UInt = #line, _ condition: @MainActor () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(12))
        while !condition() {
            if ContinuousClock.now >= deadline { fatalError("Native error presentation condition at line \(line) timed out") }
            try await Task.sleep(for: .milliseconds(50))
        }
    }
}

/// Starts mounted AppKit and SwiftUI checks after the application launch lifecycle completes.
@MainActor
private final class ErrorPresentationTestDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        Task {
            do {
                try await ErrorPresentationDriver.runChecks()
                NSApplication.shared.terminate(nil)
            } catch {
                fatalError("Native error presentation regression failed: \(error)")
            }
        }
    }
}
