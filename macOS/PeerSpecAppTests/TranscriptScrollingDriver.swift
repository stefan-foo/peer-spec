import AppKit
import Combine
import Darwin
import SwiftUI
import WebKit

/// Exercises mounted production transcript views with disposable core data and native viewport movement.
/// CPU measures direct native wheel handling, excluding global input posting and Accessibility automation.
@main
struct TranscriptScrollingDriver {
    @MainActor
    static func main() async throws {
        _ = NSApplication.shared
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("transcript-\(UUID())")
        try FileManager.default.createDirectory(at: root.appendingPathComponent("spec"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Transcript fixture\n".utf8).write(to: root.appendingPathComponent("spec/README.md"))
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path)
        let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
        var draft = try await workbench.startChatDraft(specificationId: spec.id, draftId: UUID().uuidString)
        for index in 1...10 {
            let paragraphs = (1...5).map { "Paragraph \($0): **Formatted text** with Café 🚀, `code`, and a [citation](README.md:1)." }
                .joined(separator: "\n\n")
            draft = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision,
                title: "Scroll fixture", body: "## Message \(index)\n\n\(paragraphs)\n\n```swift\nlet message = \(index)\n```")
            let receipt = try await workbench.submitMessage(draftId: draft.id, draftRevision: draft.revision,
                submissionId: UUID().uuidString)
            if index < 10 {
                draft = try await workbench.startReplyDraft(conversationId: receipt.conversationId, draftId: UUID().uuidString)
            }
        }
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: AgentSettings(workbench: workbench))
        await session.loadMessages(after: 0)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 700),
            styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        func mount() {
            let overlay = ReaderDiscussionOverlay()
            window.contentView = overlay
            overlay.update(session: session,
                placement: RenderedDiscussionPlacement(documentX: 20, documentY: 30, width: 780,
                    height: 40, viewportWidth: 900, scrollX: 0, scrollY: 0),
                generation: 1, dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
            window.orderFront(nil)
        }
        mount()
        let scroll = try await readyScroll(in: window)
        let originalViews = descendants(of: WKWebView.self, in: scroll)
        let identities = originalViews.map(ObjectIdentifier.init)
        let heights = originalViews.map { $0.frame.height }
        var updates = 0
        let observation = session.objectWillChange.sink { updates += 1 }
        let cpuStart = cpuTime()
        let start = ProcessInfo.processInfo.systemUptime
        for frame in 0..<240 {
            guard let wheel = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1,
                                      wheel1: frame < 120 ? -12 : 12, wheel2: 0, wheel3: 0),
                  let event = NSEvent(cgEvent: wheel) else {
                fatalError("cannot construct a native wheel event for the fixture")
            }
            // Invoke only the mounted fixture's handler; never post synthetic input to the desktop.
            scroll.scrollWheel(with: event)
            try await Task.sleep(for: .milliseconds(16))
        }
        let elapsed = ProcessInfo.processInfo.systemUptime - start
        let cpu = cpuTime() - cpuStart
        print(String(format: "TRANSCRIPT_SCROLL_CPU seconds=%.3f wall=%.3f percent=%.2f sessionUpdates=%d", cpu, elapsed, cpu / elapsed * 100, updates))
        withExtendedLifetime(observation) {}
        guard descendants(of: WKWebView.self, in: scroll).map(ObjectIdentifier.init) == identities,
              originalViews.map({ $0.frame.height }) == heights else {
            fatalError("scrolling replaced message renderers or changed their measured heights")
        }
        if CommandLine.arguments.contains("--benchmark-only") { return }
        guard updates == 0 else { fatalError("native scrolling must not invalidate the shared session") }
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 1300))
        scroll.reflectScrolledClipView(scroll.contentView)
        NotificationCenter.default.post(name: NSScrollView.didLiveScrollNotification, object: scroll)
        let savedID = session.visibleTranscriptMessageID
        let savedOffset = scroll.contentView.bounds.minY
        guard savedID != nil else { fatalError("scrolling did not retain a message anchor") }
        window.contentView = nil
        mount()
        let restored = try await readyScroll(in: window)
        guard session.visibleTranscriptMessageID == savedID,
              abs(restored.contentView.bounds.minY - savedOffset) < 2 else {
            fatalError("reopening lost position: expected \(savedOffset), got \(restored.contentView.bounds.minY)")
        }
        session.visibleTranscriptMessageID = session.messages.last?.id
        try await Task.sleep(for: .milliseconds(100))
        guard restored.contentView.bounds.minY > savedOffset else { fatalError("explicit message navigation did not scroll") }
        print("NATIVE_TRANSCRIPT_MOUNTED_RENDERERS=PASS POSITION_RESTORATION=PASS EXPLICIT_NAVIGATION=PASS")
    }

    @MainActor
    private static func readyScroll(in window: NSWindow) async throws -> NSScrollView {
        for _ in 0..<200 {
            if let root = window.contentView,
               let scroll = descendants(of: NSScrollView.self, in: root).first(where: {
                   ($0.documentView?.frame.height ?? 0) > 2000
               }) {
                let webViews = descendants(of: WKWebView.self, in: scroll)
                if webViews.count == 10 {
                    var measured = true
                    for webView in webViews {
                        let height = try? await webView.callAsyncJavaScript(
                            "return document.querySelector('#document')?.getBoundingClientRect().height",
                            arguments: [:], in: nil, contentWorld: .page)
                        if let height = height as? Double, height > 100, abs(height - webView.frame.height) < 2 {} else {
                            measured = false
                        }
                    }
                    if measured {
                        root.layoutSubtreeIfNeeded()
                        return scroll
                    }
                }
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        fatalError("the mounted transcript did not report ten measured message bodies")
    }

    @MainActor
    private static func descendants<T: NSView>(of type: T.Type, in view: NSView) -> [T] {
        (view as? T).map { [$0] } ?? view.subviews.flatMap { descendants(of: type, in: $0) }
    }

    private static func cpuTime() -> Double {
        var usage = rusage()
        getrusage(RUSAGE_SELF, &usage)
        return Double(usage.ru_utime.tv_sec + usage.ru_stime.tv_sec)
            + Double(usage.ru_utime.tv_usec + usage.ru_stime.tv_usec) / 1_000_000
    }
}
