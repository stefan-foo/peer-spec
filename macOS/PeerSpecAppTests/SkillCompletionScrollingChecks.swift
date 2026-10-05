import AppKit
import Combine
import SwiftUI

/// Exercises the real dollar menu with enough rows to scroll, including its inline overlay boundary.
@MainActor
enum SkillCompletionScrollingChecks {
    private enum CheckError: Error {
        case failed(String)
    }

    private final class Draft: ObservableObject {
        @Published var text = ""
    }

    private struct Composer: View {
        @ObservedObject var draft: Draft
        let skills: SkillCompletionSource

        var body: some View {
            VStack {
                Spacer(minLength: 0)
                SkillMessageInput(text: $draft.text, isEnabled: true, send: {}, skills: skills)
            }.padding(12).frame(width: 480, height: 420)
        }
    }

    static func run() async throws {
        _ = NSApplication.shared
        let skills = (0..<300).map { index in
            let name = String(format: "skill-%03d", index)
            let path = "/fixture/\(name)/SKILL.md"
            return AgentSkill(name: name, description: "A skill with a long description that remains on one line while scrolling",
                              path: path, origin: "Project", isProject: true,
                              mention: "[$\(name)](<\(path)#peer-skill=abcd>)")
        }
        let draft = Draft()
        var scans = 0
        let rankingDirectory = FileManager.default.temporaryDirectory.appendingPathComponent("peer-skill-scroll-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: rankingDirectory) }
        let ranking = try await Workbench(dataDirectory: rankingDirectory.path, interface: "SkillCompletionScrollingChecks")
        let source = SkillCompletionSource(discover: {
            scans += 1
            return SkillCatalog(skills: skills, diagnostics: [])
        }, rank: { candidates, query in try await ranking.rankSkills(skills: candidates, query: query) })
        let host = NSHostingView(rootView: Composer(draft: draft, skills: source))
        let window = NSWindow(contentRect: NSRect(x: 160, y: 180, width: 480, height: 420),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.title = "Skill scrolling regression"
        let overlay = ReaderDiscussionOverlay(frame: NSRect(x: 0, y: 0, width: 480, height: 420))
        let transcript = ConversationTranscriptScrollView(position: ConversationTranscriptPosition())
        overlay.addSubview(transcript)
        overlay.transcriptScrollView = transcript
        host.frame = overlay.bounds
        overlay.addSubview(host)
        window.contentView = overlay
        window.makeKeyAndOrderFront(nil)
        defer { window.close() }
        host.layoutSubtreeIfNeeded()
        guard let editor = descendants(of: SkillComposerTextView.self, in: host).first,
              let delegate = editor.delegate as? HumanMessageComposer.Coordinator else {
            throw CheckError.failed("production skill composer was not mounted")
        }
        window.makeFirstResponder(editor)
        editor.insertText("$skill-", replacementRange: NSRange(location: 0, length: 0))
        for _ in 0..<100 {
            host.layoutSubtreeIfNeeded()
            if !delegate.skills.isLoading, options(in: host) != nil { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        // The core ranks asynchronously; the list shows its answer once it arrives.
        for _ in 0..<200 where delegate.skills.matches.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        guard let options = options(in: host),
              let scroll = descendants(of: NSScrollView.self, in: options).first,
              let table = scroll.documentView as? NSTableView else {
            throw CheckError.failed("skill list must expose a native scrolling viewport")
        }
        try await Task.sleep(for: .milliseconds(100))
        host.layoutSubtreeIfNeeded()
        transcript.frame = overlay.convert(options.bounds, from: options)
        let point = NSPoint(x: options.bounds.midX, y: options.bounds.midY)
        let overlayPoint = overlay.convert(point, from: options)
        let stolen = overlay.transcriptScrollTarget(at: point, from: options) != nil
        print("SKILL_SCROLL_ROUTING_STOLEN=\(stolen)")
        guard overlay.skillCompletionView?.scrollTarget(at: point, from: options) === scroll else {
            throw CheckError.failed("inline wheel routing must reach the popup's viewport directly")
        }
        var publications = 0
        let observation = delegate.skills.objectWillChange.sink { publications += 1 }
        for _ in 0..<10 { delegate.skills.update(editor: editor, allowDiscovery: false) }
        let cpuStart = cpuTime()
        let start = CFAbsoluteTimeGetCurrent()
        for _ in 0..<120 {
            guard let cgEvent = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1,
                                        wheel1: -24, wheel2: 0, wheel3: 0),
                  let event = NSEvent(cgEvent: cgEvent) else {
                throw CheckError.failed("could not create wheel event")
            }
            scroll.scrollWheel(with: event)
            try await Task.sleep(for: .milliseconds(8))
        }
        let cpu = cpuTime() - cpuStart
        let elapsed = CFAbsoluteTimeGetCurrent() - start
        let scrolled = scroll.contentView.bounds.minY
        print(String(format: "SKILL_SCROLL_CPU seconds=%.3f wall=%.3f percent=%.2f offset=%.1f publications=%d", cpu, elapsed, cpu / elapsed * 100, scrolled, publications))
        withExtendedLifetime(observation) {}
        guard scrolled > 500, publications == 0, scans == 1,
              delegate.skills.selectedIndex == 0, window.firstResponder === editor else {
            throw CheckError.failed("wheel scrolling must move the skills without publishing, rescanning or moving editor focus")
        }
        editor.insertText("0", replacementRange: editor.selectedRange())
        try await Task.sleep(for: .milliseconds(100))
        host.layoutSubtreeIfNeeded()
        print("SKILL_FILTER_SCROLL_OFFSET=\(scroll.contentView.bounds.minY)")
        guard scroll.contentView.bounds.minY < 1 else {
            throw CheckError.failed("filtering after wheel scrolling must reveal the first selected match even when its index stays zero")
        }
        guard !stolen else {
            throw CheckError.failed("the popup must own wheel events where it overlaps the transcript")
        }
        let visibleCells = (0..<table.numberOfRows).filter {
            table.view(atColumn: 0, row: $0, makeIfNecessary: false) != nil
        }.count
        guard table.numberOfRows == 100, visibleCells < 20 else {
            throw CheckError.failed("a long catalog must materialize only a bounded number of native rows")
        }
        for command in [#selector(NSResponder.moveUp(_:)), #selector(NSResponder.moveDown(_:))] {
            guard delegate.textView(editor, doCommandBy: command) else {
                throw CheckError.failed("completion must consume arrow commands")
            }
            try await Task.sleep(for: .milliseconds(30))
            host.layoutSubtreeIfNeeded()
            let selected = table.selectedRow
            guard selected == delegate.skills.selectedIndex,
                  table.visibleRect.contains(table.rect(ofRow: selected)) else {
                throw CheckError.failed("keyboard wraparound must reveal the selected row at either end")
            }
        }
        guard delegate.skills.selectedIndex == 0,
              delegate.textView(editor, doCommandBy: #selector(NSResponder.insertTab(_:))),
              draft.text == skills[0].mention + " ", window.firstResponder === editor else {
            throw CheckError.failed("Tab after scrolling and filtering must insert the visible exact skill without moving focus")
        }
        try await Task.sleep(for: .milliseconds(30))
        host.layoutSubtreeIfNeeded()
        guard overlay.transcriptScrollTarget(at: overlayPoint, from: overlay) === transcript else {
            throw CheckError.failed("closing completion must restore transcript wheel ownership")
        }
        editor.setSelectedRange(NSRange(location: 0, length: editor.string.utf16.count))
        editor.insertText("$skill-", replacementRange: editor.selectedRange())
        for _ in 0..<100 {
            host.layoutSubtreeIfNeeded()
            if !delegate.skills.isLoading, self.options(in: host) != nil { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        try await Task.sleep(for: .milliseconds(50))
        host.layoutSubtreeIfNeeded()
        guard let reopened = self.options(in: host),
              let table = descendants(of: NSTableView.self, in: reopened).first else {
            throw CheckError.failed("completion must reopen for a fresh explicit token")
        }
        let row = table.rect(ofRow: 2)
        let click = table.convert(NSPoint(x: row.midX, y: row.midY), to: nil)
        guard let event = NSEvent.mouseEvent(with: .leftMouseDown, location: click, modifierFlags: [],
                                            timestamp: 0, windowNumber: window.windowNumber, context: nil,
                                            eventNumber: 0, clickCount: 1, pressure: 1) else {
            throw CheckError.failed("could not create row click")
        }
        window.sendEvent(event)
        guard draft.text == skills[2].mention + " ", window.firstResponder === editor else {
            throw CheckError.failed("clicking a reused native row must select its exact skill without moving focus")
        }
        print("NATIVE_SKILL_SCROLLING=PASS")
    }

    private static func options(in view: NSView) -> NSView? {
        descendants(of: SkillCompletionListView.self, in: view.window?.contentView ?? view).first
    }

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
