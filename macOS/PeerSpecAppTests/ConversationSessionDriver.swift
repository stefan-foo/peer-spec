import Combine
import SwiftUI
import AppKit
import Foundation
import Darwin
import WebKit

/// Calls the system advisory lock on a fixture-owned live descriptor; Swift also imports a `flock` struct.
@_silgen_name("flock")
private func lockFixtureDescriptor(_ descriptor: Int32, _ operation: Int32) -> Int32

/// Uses the production native session and generated async bridge against disposable SQLite.
/// This validates state/persistence behavior, not Accessibility or keyboard interaction.
@main
struct ConversationSessionDriver {
    /// Exercises caret/range semantics and origin ordering without starting a provider or scanning personal files.
    @MainActor
    private static func checkSkillCompletion() async throws {
        let text = "Café 🚀 $rev suffix"
        let caret = ("Café 🚀 $rev" as NSString).length
        guard let token = SkillCompletionToken.find(in: text, selection: NSRange(location: caret, length: 0)),
              token.query == "rev", (text as NSString).substring(with: token.range) == "$rev" else {
            fatalError("skill token must use UTF-16 and leave suffix text untouched")
        }
        guard SkillCompletionToken.find(in: "$", selection: NSRange(location: 1, length: 0))?.query == "",
              SkillCompletionToken.find(in: "cost$thing", selection: NSRange(location: 10, length: 0)) == nil,
              SkillCompletionToken.find(in: "[$review](path)", selection: NSRange(location: 8, length: 0)) == nil,
              SkillCompletionToken.find(in: "$review words", selection: NSRange(location: 13, length: 0)) == nil,
              SkillCompletionToken.find(in: "$review", selection: NSRange(location: 1, length: 3)) == nil else {
            fatalError("completion must require a caret-local dollar token outside an existing mention")
        }
        guard let middle = SkillCompletionToken.find(in: "$review suffix", selection: NSRange(location: 4, length: 0)),
              middle.query == "rev", middle.range == NSRange(location: 0, length: 7) else {
            fatalError("completion in the middle of a token must replace the entire skill word")
        }
        let personal = AgentSkill(name: "review", description: "Check requirements", path: "/personal/SKILL.md",
                                  origin: "Personal", isProject: false, mention: "[$review](</personal/SKILL.md#peer-skill=a>)")
        let project = AgentSkill(name: "review", description: "Project conventions", path: "/project/SKILL.md",
                                 origin: "example-storefront", isProject: true, mention: "[$review](</project/SKILL.md#peer-skill=b>)")
        // Ranking is the core's rule; the check keeps the user-visible behaviors against its answers.
        let rankingDirectory = FileManager.default.temporaryDirectory.appendingPathComponent("peer-skill-ranking-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: rankingDirectory) }
        let ranking = try await Workbench(dataDirectory: rankingDirectory.path, interface: "ConversationSessionDriver")
        func rank(_ skills: [AgentSkill], _ query: String) async throws -> [AgentSkill] {
            try await ranking.rankSkills(skills: skills, query: query)
        }
        let rows = try await rank([personal, project], "REV")
        guard rows.map(\.path) == [project.path, personal.path],
              try await rank(rows, "conventions").map(\.path) == [project.path],
              try await rank(rows, "storefront").map(\.path) == [project.path],
              try await rank(rows, "unmatched").isEmpty else {
            fatalError("completion must keep duplicate origins, project-first order and description filtering")
        }
        let hyphenated = AgentSkill(name: "sdd-update-change", description: "Update an SDD change",
                                    path: "/project/sdd-update-change/SKILL.md",
                                    origin: "example-storefront", isProject: true,
                                    mention: "[$sdd-update-change](</project/sdd-update-change/SKILL.md#peer-skill=c>)")
        let nameAndDescription = AgentSkill(name: "release-helper", description: "Review sdd-change notes",
                                            path: "/project/release-helper/SKILL.md",
                                            origin: "example-storefront", isProject: true,
                                            mention: "[$release-helper](</project/release-helper/SKILL.md#peer-skill=d>)")
        guard try await rank([hyphenated], "sdd-u").map(\.path) == [hyphenated.path],
              try await rank([hyphenated], "sdd-change").map(\.path) == [hyphenated.path],
              try await rank([hyphenated], ".").isEmpty,
              try await rank([hyphenated, nameAndDescription], "sdd-change").map(\.path)
                == [hyphenated.path, nameAndDescription.path] else {
            fatalError("completion must match hyphenated name tokens before description text")
        }
        print("NATIVE_SKILL_COMPLETION=PASS")
    }

    /// Throwing assertions preserve the clipboard restoration defer when a mounted check fails.
    private enum SkillCompletionCheckError: Error {
        case failed(String)
    }

    /// Publishes every keystroke just like a live conversation, exposing SwiftUI/coordinator races.
    @MainActor
    private final class SkillCompletionTestDraft: ObservableObject {
        @Published var body = ""
    }

    /// Places the real composer at a fixed window's bottom so suggestions must float above it.
    private struct SkillCompletionTestHost: View {
        @ObservedObject var draft: SkillCompletionTestDraft
        let send: @MainActor () -> Void
        let skills: SkillCompletionSource
        var body: some View {
            VStack {
                Spacer(minLength: 0)
                SkillMessageInput(text: $draft.body, isEnabled: true, send: send, skills: skills)
            }.padding(12).frame(width: 480, height: 420)
        }
    }

    /// Mounts the production editor and same-window inline list, exercising selection, dismissal,
    /// canonical clipboard text and undo without discovering skills on the user's filesystem.
    @MainActor
    private static func checkMountedSkillCompletion() async throws {
        _ = NSApplication.shared
        let originalPasteboard = (NSPasteboard.general.pasteboardItems ?? []).map { original in
            let copy = NSPasteboardItem()
            for type in original.types {
                if let data = original.data(forType: type) { copy.setData(data, forType: type) }
            }
            return copy
        }
        defer {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.writeObjects(originalPasteboard)
        }
        let mention = "[$review](</fixture/project/.agents/skills/review/SKILL.md#peer-skill=abcdef>)"
        let project = AgentSkill(name: "review", description: "Review project requirements and design against implementation evidence, verify invariants and identify missing acceptance scenarios", path: "/fixture/project/.agents/skills/review/SKILL.md",
                                 origin: "example-storefront", isProject: true, mention: mention)
        let personal = AgentSkill(name: "review", description: "Review personal writing", path: "/fixture/personal/review/SKILL.md",
                                  origin: "Personal", isProject: false, mention: "[$review](</fixture/personal/review/SKILL.md#peer-skill=123456>)")
        let spec = AgentSkill(name: "spec-new", description: "Create implementation-ready specifications with detailed requirements and architecture", path: "/fixture/project/spec-new/SKILL.md",
                              origin: "example-storefront", isProject: true, mention: "[$spec-new](</fixture/project/spec-new/SKILL.md#peer-skill=abcd>)")
        let descriptionMatch = AgentSkill(name: "feature-development", description: "Use spec-new to plan a feature", path: "/fixture/project/feature/SKILL.md",
                                          origin: "example-storefront", isProject: true, mention: "[$feature-development](</fixture/project/feature/SKILL.md#peer-skill=abcd>)")
        let draft = SkillCompletionTestDraft()
        var body: String { draft.body }
        var sends = 0
        var scans = 0
        var discovery: CheckedContinuation<SkillCatalog, Error>?
        let rankingDirectory = FileManager.default.temporaryDirectory.appendingPathComponent("peer-skill-ranking-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: rankingDirectory) }
        let ranking = try await Workbench(dataDirectory: rankingDirectory.path, interface: "ConversationSessionDriver")
        let skills = SkillCompletionSource(discover: {
            scans += 1
            return try await withCheckedThrowingContinuation { discovery = $0 }
        }, rank: { candidates, query in try await ranking.rankSkills(skills: candidates, query: query) })
        let host = NSHostingView(rootView: SkillCompletionTestHost(draft: draft, send: { sends += 1 }, skills: skills))
        let window = NSWindow(contentRect: NSRect(x: 160, y: 180, width: 480, height: 420),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.title = "Skill completion regression"
        window.contentView = host
        window.makeKeyAndOrderFront(nil)
        defer { window.close() }
        host.layoutSubtreeIfNeeded()
        func findEditor(_ view: NSView) -> SkillComposerTextView? {
            if let editor = view as? SkillComposerTextView { return editor }
            for child in view.subviews { if let result = findEditor(child) { return result } }
            return nil
        }
        guard let editor = findEditor(host), let delegate = editor.delegate as? HumanMessageComposer.Coordinator else {
            throw SkillCompletionCheckError.failed("production skill editor must be mounted")
        }
        window.makeFirstResponder(editor)
        for _ in 0..<100 where discovery == nil { try await Task.sleep(for: .milliseconds(10)) }
        guard scans == 1, delegate.skills.isLoading, !delegate.skills.isVisible else {
            throw SkillCompletionCheckError.failed("opening the composer must prepare skills quietly before typing")
        }
        func findOptions(_ view: NSView) -> NSView? {
            if view.identifier?.rawValue == "skill-completion-options" { return view }
            for child in view.subviews { if let result = findOptions(child) { return result } }
            return nil
        }
        guard let scroll = editor.enclosingScrollView else { throw SkillCompletionCheckError.failed("missing native scroll view") }
        let beforeField = window.convertToScreen(scroll.convert(scroll.bounds, to: nil))
        editor.insertText("$", replacementRange: NSRange(location: 0, length: 0))
        host.layoutSubtreeIfNeeded()
        guard findOptions(host) == nil, !delegate.skills.isVisible,
              delegate.textView(editor, doCommandBy: #selector(NSResponder.insertNewline(_:))), sends == 0 else {
            throw SkillCompletionCheckError.failed("pending discovery must show no loading popup or submit the dollar token")
        }
        editor.insertText(" ordinary text", replacementRange: editor.selectedRange())
        editor.setSelectedRange(NSRange(location: 0, length: editor.string.utf16.count))
        editor.insertText("$rev", replacementRange: editor.selectedRange())
        guard scans == 1, delegate.skills.isLoading else {
            throw SkillCompletionCheckError.failed("leaving and reentering a dollar token must reuse pending discovery")
        }
        discovery?.resume(returning: SkillCatalog(skills: [personal, project, descriptionMatch, spec], diagnostics: []))
        discovery = nil
        for _ in 0..<100 {
            host.layoutSubtreeIfNeeded()
            if !delegate.skills.isLoading, findOptions(host) != nil { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        // The core ranks asynchronously; the list shows its answer once it arrives.
        for _ in 0..<200 where delegate.skills.matches.map(\.path) != [project.path, personal.path] {
            try await Task.sleep(for: .milliseconds(10))
        }
        guard scans == 1, delegate.skills.matches.map(\.path) == [project.path, personal.path],
              let options = findOptions(host), options.window === window,
              window.childWindows?.isEmpty != false, window.firstResponder === editor else {
            throw SkillCompletionCheckError.failed("suggestions must remain inline in the editor's window without taking focus")
        }
        let fieldFrame = window.convertToScreen(scroll.convert(scroll.bounds, to: nil))
        let optionsFrame = window.convertToScreen(options.convert(options.bounds, to: nil))
        guard optionsFrame.minY >= fieldFrame.maxY - 1, abs(fieldFrame.minY - beforeField.minY) < 1,
              host.bounds.contains(host.convert(options.bounds, from: options)) else {
            throw SkillCompletionCheckError.failed("skill suggestions must float above the field without moving the composer")
        }
        let capture = host.convert(scroll.bounds, from: scroll).union(host.convert(options.bounds, from: options)).insetBy(dx: -4, dy: -4)
        if let bitmap = host.bitmapImageRepForCachingDisplay(in: capture) {
            host.cacheDisplay(in: capture, to: bitmap)
            let destination = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
                .appendingPathComponent(".build/skill-completion-popup.png")
            try bitmap.representation(using: .png, properties: [:])?.write(to: destination)
        }
        guard delegate.textView(editor, doCommandBy: #selector(NSResponder.moveDown(_:))),
              delegate.skills.selectedIndex == 1,
              delegate.textView(editor, doCommandBy: #selector(NSResponder.moveUp(_:))),
              delegate.skills.selectedIndex == 0,
              delegate.textView(editor, doCommandBy: #selector(NSResponder.insertNewline(_:))),
              sends == 0, editor.string == "$review ", body == mention + " ",
              !delegate.skills.isVisible else {
            throw SkillCompletionCheckError.failed("completion arrows/Enter must select an exact compact skill without sending")
        }
        editor.undoManager?.undo()
        guard editor.string == "$rev" else { throw SkillCompletionCheckError.failed("skill insertion must be undoable") }
        editor.undoManager?.redo()
        guard SkillMentionProjection.source(editor.attributedString()) == mention + " " else {
            throw SkillCompletionCheckError.failed("redo must retain the exact skill identity")
        }
        editor.setSelectedRange(NSRange(location: editor.string.utf16.count, length: 0))
        editor.insertText("suffix", replacementRange: editor.selectedRange())
        guard body == mention + " suffix" else { throw SkillCompletionCheckError.failed("typed suffix must not inherit skill identity") }
        editor.setSelectedRange(NSRange(location: 0, length: 7))
        editor.copy(nil)
        guard NSPasteboard.general.string(forType: .string) == mention else {
            throw SkillCompletionCheckError.failed("copy must preserve origin and digest in canonical Markdown")
        }
        // Native commands arrive in separate event groups; this programmatic driver runs them in one turn.
        while let undo = editor.undoManager, undo.groupingLevel > 0 { undo.endUndoGrouping() }
        editor.undoManager?.beginUndoGrouping()
        editor.cut(nil)
        guard SkillMentionProjection.source(editor.attributedString()) == " suffix" else {
            throw SkillCompletionCheckError.failed("cut must remove exactly the selected skill")
        }
        editor.undoManager?.undo()
        guard SkillMentionProjection.source(editor.attributedString()) == mention + " suffix" else {
            throw SkillCompletionCheckError.failed("undoing a cut must restore the selected skill's identity: \(SkillMentionProjection.source(editor.attributedString()))")
        }
        editor.setSelectedRange(NSRange(location: editor.string.utf16.count, length: 0))
        editor.paste(nil)
        guard SkillMentionProjection.source(editor.attributedString()) == mention + " suffix" + mention else {
            throw SkillCompletionCheckError.failed("pasted canonical Markdown must project compactly without losing identity")
        }
        editor.undoManager?.undo()
        guard SkillMentionProjection.source(editor.attributedString()) == mention + " suffix" else {
            throw SkillCompletionCheckError.failed("pasting a skill must be undoable")
        }
        let edited = NSMutableAttributedString(attributedString: editor.attributedString())
        edited.deleteCharacters(in: NSRange(location: 2, length: 1))
        guard !SkillMentionProjection.source(edited).contains("#peer-skill="),
              !SkillMentionProjection.isIntactMention(at: 0, in: edited) else {
            throw SkillCompletionCheckError.failed("partially editing a skill name must dissolve its captured identity")
        }
        editor.setSelectedRange(NSRange(location: 0, length: editor.string.utf16.count))
        editor.insertText("Café 🚀 $spec-", replacementRange: editor.selectedRange())
        for _ in 0..<100 where delegate.skills.isLoading { try await Task.sleep(for: .milliseconds(10)) }
        let progressiveScanCount = scans
        for character in ["n", "e", "w"] {
            editor.insertText(character, replacementRange: editor.selectedRange())
            for _ in 0..<200 where delegate.skills.matches.first?.path != spec.path { try await Task.sleep(for: .milliseconds(10)) }
            host.layoutSubtreeIfNeeded()
            guard delegate.skills.matches.first?.path == spec.path, delegate.skills.isVisible,
                  window.firstResponder === editor, window.childWindows?.isEmpty != false,
                  scans == progressiveScanCount else {
                throw SkillCompletionCheckError.failed("successive $spec-n/e/w typing must retain the prefix match, catalog and focused inline list")
            }
        }
        guard body == "Café 🚀 $spec-new", editor.string == body,
              delegate.textView(editor, doCommandBy: #selector(NSResponder.insertTab(_:))),
              body == "Café 🚀 " + spec.mention + " ", sends == 0, window.firstResponder === editor else {
            throw SkillCompletionCheckError.failed("progressive Unicode-prefixed typing and Tab selection must preserve text and exact skill identity")
        }
        editor.setSelectedRange(NSRange(location: 0, length: editor.string.utf16.count))
        editor.insertText("$", replacementRange: editor.selectedRange())
        for _ in 0..<200 where delegate.skills.matches.count != 4 { try await Task.sleep(for: .milliseconds(10)) }
        guard scans == 1, !delegate.skills.isLoading, delegate.skills.isVisible,
              delegate.skills.matches.count == 4 else {
            throw SkillCompletionCheckError.failed("reopening dollar completion must show the retained catalog immediately")
        }
        var dismissedDiscussion = false
        delegate.dismissDiscussion = { dismissedDiscussion = true }
        guard delegate.textView(editor, doCommandBy: #selector(NSResponder.cancelOperation(_:))),
              !delegate.skills.isVisible, !dismissedDiscussion else {
            throw SkillCompletionCheckError.failed("first Escape must dismiss completion, preserving the discussion")
        }
        guard delegate.textView(editor, doCommandBy: #selector(NSResponder.cancelOperation(_:))), dismissedDiscussion else {
            throw SkillCompletionCheckError.failed("second Escape must retain ordinary discussion dismissal")
        }
        print("NATIVE_MOUNTED_SKILL_COMPLETION=PASS")
    }

    @MainActor
    private static func checkInstalledSkillCompletion() async throws {
        _ = NSApplication.shared
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("peer-skills-installed-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let workbench = try await Workbench(dataDirectory: directory.path, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let specification = try await workbench.openSpecification(
            path: FileManager.default.currentDirectoryPath + "/.specs/SPEC-001-local-macos-workbench")
        let draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: AgentSettings(workbench: workbench, changes: changes))
        let host = ReaderDiscussionOverlay(frame: NSRect(x: 0, y: 0, width: 900, height: 650))
        let window = NSWindow(contentRect: NSRect(x: 160, y: 180, width: 900, height: 650),
                              styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        host.update(session: session, placement: RenderedDiscussionPlacement(
            documentX: 20, documentY: 20, width: 600, height: 40, viewportWidth: 900, scrollX: 0, scrollY: 0
        ), generation: 1, dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
        window.makeKeyAndOrderFront(nil)
        defer { window.close() }
        func find<T: NSView>(_ type: T.Type, in view: NSView) -> T? {
            if let match = view as? T { return match }
            for child in view.subviews { if let match = find(type, in: child) { return match } }
            return nil
        }
        host.layoutSubtreeIfNeeded()
        guard let editor = find(SkillComposerTextView.self, in: host),
              let delegate = editor.delegate as? HumanMessageComposer.Coordinator else {
            throw SkillCompletionCheckError.failed("installed-catalog composer was not mounted")
        }
        window.makeFirstResponder(editor)
        editor.insertText("$", replacementRange: NSRange(location: 0, length: 0))
        for _ in 0..<3_500 {
            if !delegate.skills.isLoading, delegate.skills.isVisible { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        try await Task.sleep(for: .milliseconds(100))
        host.layoutSubtreeIfNeeded()
        guard let options = find(SkillCompletionListView.self, in: host),
              let table = find(NSTableView.self, in: options), table.numberOfRows > 0,
              let selected = delegate.skills.matches.first else {
            throw SkillCompletionCheckError.failed("installed skill rows must be available: \(delegate.skills.diagnostic ?? "no diagnostic")")
        }
        if let bitmap = host.bitmapImageRepForCachingDisplay(in: host.bounds) {
            host.cacheDisplay(in: host.bounds, to: bitmap)
            try bitmap.representation(using: .png, properties: [:])?.write(to:
                URL(fileURLWithPath: FileManager.default.currentDirectoryPath + "/.build/installed-skill-completion.png"))
        }
        let firstRow = table.rect(ofRow: 0)
        let point = table.convert(NSPoint(x: firstRow.midX, y: firstRow.midY), to: host)
        let hit = host.hitTest(host.convert(point, to: host.superview))
        guard table.visibleRect.contains(firstRow),
              let hit, hit === table || hit.isDescendant(of: table), options.superview === host else {
            throw SkillCompletionCheckError.failed("the empty inline card must not clip skill rows or prevent mouse hit testing")
        }
        guard let field = editor.enclosingScrollView else {
            throw SkillCompletionCheckError.failed("inline field has no viewport")
        }
        let initialFieldFrame = field.convert(field.bounds, to: nil)
        let initialOptionsFrame = options.convert(options.bounds, to: nil)
        guard initialOptionsFrame.maxY <= initialFieldFrame.minY else {
            throw SkillCompletionCheckError.failed("a card near the window top must place the complete picker below the field")
        }
        host.update(session: session, placement: RenderedDiscussionPlacement(
            documentX: 20, documentY: 380, width: 600, height: 40, viewportWidth: 900, scrollX: 0, scrollY: 0
        ), generation: 1, dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
        host.layoutSubtreeIfNeeded()
        window.update()
        let movedFieldFrame = field.convert(field.bounds, to: nil)
        let movedOptionsFrame = options.convert(options.bounds, to: nil)
        guard movedOptionsFrame.minY >= movedFieldFrame.maxY,
              host.bounds.contains(host.convert(options.bounds, from: options)), window.firstResponder === editor else {
            throw SkillCompletionCheckError.failed("the picker must follow card movement and use the available space above it")
        }
        window.setContentSize(NSSize(width: 640, height: 650))
        host.layoutSubtreeIfNeeded()
        window.update()
        guard host.bounds.contains(host.convert(options.bounds, from: options)) else {
            throw SkillCompletionCheckError.failed("the picker must remain inside the resized window")
        }
        let clickPoint = table.convert(NSPoint(x: firstRow.midX, y: firstRow.midY), to: nil)
        guard let event = NSEvent.mouseEvent(with: .leftMouseDown, location: clickPoint, modifierFlags: [],
                                            timestamp: 0, windowNumber: window.windowNumber, context: nil,
                                            eventNumber: 0, clickCount: 1, pressure: 1) else {
            throw SkillCompletionCheckError.failed("could not create inline skill click")
        }
        window.sendEvent(event)
        try await Task.sleep(for: .milliseconds(30))
        guard session.body == selected.mention + " ", window.firstResponder === editor,
              options.superview == nil else {
            throw SkillCompletionCheckError.failed("clicking the floating skill must preserve its exact identity and focus, then dismiss")
        }
        editor.insertText("$", replacementRange: NSRange(location: 0, length: editor.string.utf16.count))
        try await Task.sleep(for: .milliseconds(30))
        guard options.superview === host else {
            throw SkillCompletionCheckError.failed("completion must reopen from the prepared catalog")
        }
        host.update(session: nil, placement: nil, generation: 1, dismiss: {}, detach: { _ in },
                    revealAnchor: nil, requestReattachment: nil)
        try await Task.sleep(for: .milliseconds(30))
        guard options.superview == nil else {
            throw SkillCompletionCheckError.failed("closing the inline card must remove its window-level popup")
        }
        print("NATIVE_INSTALLED_SKILL_COMPLETION=PASS rows=\(table.numberOfRows)")
    }

    @MainActor
    private static func checkPromptSettings(workbench: Workbench) async throws {
        let editor = PromptSettings(workbench: workbench)
        await editor.load()
        guard editor.isLoaded, editor.failure == nil else { fatalError("offline prompt settings must load") }
        let original = editor.ask
        editor.ask = "Custom {{comment}}"
        await editor.load()
        guard editor.ask == "Custom {{comment}}" else { fatalError("reappearance must preserve prompt drafts") }
        guard await editor.save() else { fatalError("valid prompt settings must save without provider discovery") }
        editor.restoreDefaults()
        let persisted = try await workbench.agentPromptSettings()
        guard persisted.templates.ask == "Custom {{comment}}" else { fatalError("restore defaults must only change the draft") }
        editor.ask = "Invalid {{unknown}} {{comment}}"
        guard !(await editor.save()), editor.ask == "Invalid {{unknown}} {{comment}}", editor.failure != nil else {
            fatalError("invalid save must retain the prompt draft and report validation")
        }
        await editor.showPreview(template: editor.ask)
        guard editor.preview == nil, editor.failure != nil else { fatalError("preview must use core validation") }
        editor.ask = original
        guard await editor.save() else { fatalError("valid settings must recover after a validation failure") }
    }

    /// Scroll anchors remain shared without notifying every session observer and message renderer.
    @MainActor
    private static func checkTranscriptInvalidation(session: ConversationSession) {
        var sessionUpdates = 0
        var navigationUpdates = 0
        let sessionObservation = session.objectWillChange.sink { sessionUpdates += 1 }
        let positionObservation = session.transcriptPosition.objectWillChange.sink { navigationUpdates += 1 }
        for index in 0..<100 {
            session.transcriptPosition.record(messageID: "message-\(index)", offset: 12)
        }
        guard sessionUpdates == 0, navigationUpdates == 0,
              session.visibleTranscriptMessageID == "message-99", session.transcriptPosition.offset == 12 else {
            fatalError("scrolling must retain reading position without invalidating SwiftUI content")
        }
        session.visibleTranscriptMessageID = "restored"
        guard navigationUpdates == 1, sessionUpdates == 0,
              session.transcriptPosition.messageID == "restored", session.transcriptPosition.offset == 0 else {
            fatalError("explicit navigation must publish only to the transcript and reset its offset")
        }
        session.visibleTranscriptMessageID = "restored"
        guard navigationUpdates == 1 else { fatalError("unchanged restoration must remain inert") }
        session.visibleTranscriptMessageID = nil
        withExtendedLifetime((sessionObservation, positionObservation)) {}
        print("NATIVE_TRANSCRIPT_INVALIDATION=PASS")
    }

    /// Exercises autosave, restart restoration, isolation and refused quit through the real async bridge.
    @MainActor
    private static func checkComposerPreferences() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-composer-choices-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root.appendingPathComponent("spec"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Choices\n".utf8).write(to: root.appendingPathComponent("spec/README.md"))
        let directory = root.appendingPathComponent("state").path
        let workbench = try await Workbench(dataDirectory: directory, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
        let settings = AgentSettings(workbench: workbench, changes: changes)
        await settings.loadConfiguration()
        settings.modelID = "first-model"
        settings.reasoningEffort = "high"
        let draft = try await workbench.startChatDraft(specificationId: spec.id, draftId: UUID().uuidString)
        let first = ConversationSession(workbench: workbench, draft: draft, agentSettings: settings)
        guard first.automaticallyApplyEdits == nil, !first.effectiveAutomaticEditApproval else {
            fatalError("an unmodified session must show the app's review setting")
        }
        await settings.saveAutomaticEditApproval(true)
        guard first.effectiveAutomaticEditApproval else {
            fatalError("an unmodified session must show the app's automatic approval setting")
        }
        await settings.saveAutomaticEditApproval(false)
        first.composerMode = .proposeChanges
        guard !first.showsResumeAction else { fatalError("an empty new Agent chat has no posted input to continue") }
        first.composerMode = .discuss
        guard !first.showsResumeAction else { fatalError("an empty new Ask chat has no posted input to continue") }
        first.body = "A question"
        guard !first.showsResumeAction else { fatalError("typing must restore the send action") }
        first.body = "  \n"
        guard !first.showsResumeAction else { fatalError("whitespace must not invent a posted input to continue") }
        first.body = ""
        first.composerMode = .note
        guard !first.showsResumeAction else { fatalError("Comment must retain its send action") }
        first.composerMode = .proposeChanges
        first.selectEditApproval(true)
        guard first.effectiveAutomaticEditApproval else {
            fatalError("a session override must take precedence over the app's review setting")
        }
        try await waitUntil { !first.isSaving }
        guard (try await workbench.listDrafts(specificationId: spec.id, afterId: "")).isEmpty else {
            fatalError("selecting a mode/model must not make an empty discussion durable")
        }
        first.body = "A posted discussion"
        first.postComment()
        try await waitUntil { !first.isPosting && !first.isSaving }
        guard first.failure == nil, let conversationID = first.saved.conversationId else {
            fatalError("preference fixture must post one comment")
        }
        first.composerMode = .discuss
        guard first.showsResumeAction, first.selectedComment?.id == first.messages.first?.id,
              first.messages.first.map({ first.canStartAgentAction(for: $0) }) == true,
              !first.canResumeAgentAction else {
            fatalError("empty Ask must target the posted comment and require a configured provider")
        }
        first.activateComposerAction()
        guard first.messages.count == 1, first.body.isEmpty,
              (try await workbench.listAgentRuns(conversationId: conversationID)).isEmpty else {
            fatalError("disabled play must not post a duplicate message or start Codex")
        }
        first.composerMode = .proposeChanges
        settings.modelID = "second-model"
        settings.reasoningEffort = "low"
        let secondDraft = try await workbench.startChatDraft(specificationId: spec.id, draftId: UUID().uuidString)
        let second = ConversationSession(workbench: workbench, draft: secondDraft, agentSettings: settings)
        second.body = "An unposted draft"
        second.composerMode = .discuss
        second.selectEditApproval(false)
        await settings.saveAutomaticEditApproval(true)
        guard !second.effectiveAutomaticEditApproval, first.effectiveAutomaticEditApproval else {
            fatalError("changing app approval must preserve each explicit session override")
        }
        guard await second.prepareToClose(), first.modelID == "first-model", first.reasoningEffort == "high" else {
            fatalError("discussions must retain independent model selections and flush draft choices at quit")
        }
        try await workbench.saveAgentEditPreferences(preferences: AgentEditPreferences(automaticallyApply: true))
        // Change mode and quit immediately, before the debounce can fire.
        for mode in ComposerMode.allCases {
            first.cancelClose()
            first.composerMode = mode
            guard await first.prepareToClose() else { fatalError("quit must flush the selected mode") }
            // The core admits one workbench per data directory, so a restart is simulated by a new workspace that
            // reloads only the persisted discussions through the same core.
            let workspace = ConversationWorkspace(workbench: workbench, changes: changes)
            workspace.agentSettings.modelID = "changed-startup-default"
            workspace.agentSettings.reasoningEffort = "medium"
            await workspace.load(specificationID: spec.id)
            guard let restored = workspace.sessions[first.id], let other = workspace.sessions[second.id],
                  restored.composerMode == mode, restored.modelID == "first-model", restored.reasoningEffort == "high",
                  other.composerMode == .discuss, other.modelID == "second-model", other.reasoningEffort == "low",
                  restored.automaticallyApplyEdits == true, other.automaticallyApplyEdits == false,
                  !restored.canSubmitComposerMessage,
                  (try await workbench.listAgentRuns(conversationId: conversationID)).isEmpty else {
                fatalError("restart must restore each discussion's choices without substituting defaults or starting a provider")
            }
        }
        first.cancelClose()
        let database = root.appendingPathComponent("state/workbench.sqlite").path
        try runSQLite(database: database, statement: "CREATE TRIGGER refuse_choices BEFORE UPDATE OF composer_preferences ON conversations BEGIN SELECT RAISE(ABORT,'fixture choice failure'); END;")
        first.composerMode = .note
        first.selectEditApproval(false)
        guard !(await first.prepareToClose()), first.hasUnsavedInput, first.failure != nil, first.composerMode == .note else {
            fatalError("failed preference saves must preserve input and block quit")
        }
        try runSQLite(database: database, statement: "DROP TRIGGER refuse_choices;")
        first.cancelClose()
        first.retrySave()
        guard await first.prepareToClose(), first.failure == nil else { fatalError("choice retry must recover") }
        let retained = try await workbench.startReplyDraft(conversationId: conversationID, draftId: UUID().uuidString)
        guard retained.composerPreferences.automaticallyApplyEdits == false else {
            fatalError("retried session approval must remain saved after restart")
        }

        print("NATIVE_COMPOSER_PREFERENCES_RESTART=PASS")
    }

    /// Main-run-loop target inspects and dismisses the production modal warning without starting a provider.
    @MainActor
    private final class QuitWarningDismissal: NSObject {
        var clickedKeepWorking = false
        var failure: String?
        private let deadline = Date().addingTimeInterval(5)

        @objc func inspectWarning(_ timer: Timer) {
            guard let window = NSApp.modalWindow else { return }
            func buttons(in view: NSView) -> [NSButton] {
                (view as? NSButton).map { [$0] } ?? view.subviews.flatMap { buttons(in: $0) }
            }
            if let content = window.contentView,
               let keepWorking = buttons(in: content).first(where: { $0.title == "Keep working" }),
               buttons(in: content).contains(where: { $0.title == "Stop sessions and quit" }) {
                do {
                    guard let bitmap = content.bitmapImageRepForCachingDisplay(in: content.bounds) else {
                        throw CocoaError(.coderInvalidValue)
                    }
                    content.cacheDisplay(in: content.bounds, to: bitmap)
                    guard let png = bitmap.representation(using: .png, properties: [:]) else { throw CocoaError(.coderInvalidValue) }
                    try png.write(to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath + "/.build/quit-active-warning.png"))
                } catch { failure = "The actual quit warning could not be captured: \(error)" }
                clickedKeepWorking = true
                timer.invalidate()
                keepWorking.performClick(nil)
            } else if Date() > deadline {
                failure = "The actual quit warning did not show both expected actions"
                timer.invalidate()
                NSApp.abortModal()
            }
        }
    }

    /// Exercises the real quit gate against synthetic durable reservations, without launching providers.
    @MainActor
    private static func checkQuitLifecycle() async throws {
        _ = NSApplication.shared
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-quit-lifecycle-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root.appendingPathComponent("spec"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Quit fixture\n".utf8).write(to: root.appendingPathComponent("spec/README.md"))
        let state = root.appendingPathComponent("state")
        let model = WorkbenchViewModel(arguments: ["quit-lifecycle", "--data-directory", state.path])
        await model.start()
        guard let workbench = model.workbench, let workspace = model.conversations else { fatalError("Missing quit fixture workbench") }
        let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
        guard let id = await workspace.newGlobalDiscussion(specificationID: spec.id), let session = workspace.sessions[id] else {
            fatalError("Missing quit fixture discussion")
        }
        session.body = "Posted quit fixture"
        session.postComment()
        try await waitUntil { !session.isPosting && !session.isSaving }
        guard let conversation = session.conversation, let trigger = session.messages.first else { fatalError("Missing quit fixture origin") }
        let runID = UUID().uuidString
        let snapshot = """
        {"run_id":"\(runID)","conversation_id":"\(conversation.id)","specification_id":"\(spec.id)","captured_message_version":\(conversation.messageVersion),"context_id":"\(UUID().uuidString)","status":"Preparing","requested_model":{"provider":"Codex","model_id":"fixture-no-provider"},"requested_reasoning_effort":"high","effective_model":null,"effective_reasoning_effort":null,"provisional_text":"No provider was launched","error":null,"question_request":null,"capture":{"Ready":{"digest":"fixture-capture"}},"action":{"intent":"Answer","trigger_message_id":"\(trigger.id)","refinement_proposal_id":null}}
        """
        let database = state.appendingPathComponent("workbench.sqlite").path
        try runSQLite(database: database, statement:
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('\(runID)','\(conversation.id)','\(snapshot)');"
            + "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES('\(runID)','\(conversation.id)','\(spec.id)','fixture-owner');")
        var warnings = 0
        var didFinish = false
        var closes = 0
        let lifecycle = PeerSpecLifecycle(scheduleRelaunch: { _, _ in fatalError("Quit cannot relaunch") },
                                         finishTermination: { didFinish = true }, confirmStopAgents: { warning, restarting in
            guard !restarting else { fatalError("Quit warning unexpectedly became restart") }
            guard warning.stopsAgents, warning.lines.contains(where: { $0.contains("Codex turn") }) else {
                fatalError("The warning must list the running turn from the core's shutdown preparation: \(warning.lines)")
            }
            warnings += 1
            return false
        }, closeWorkbench: { _ in fatalError("A cancelled quit must not close the workbench") })
        lifecycle.model = model
        for worker in [0, 1] {
            try runSQLite(database: database, statement: "UPDATE agent_reservations SET editing_worker=\(worker) WHERE run_id='\(runID)';")
            let previousWarnings = warnings
            guard lifecycle.applicationShouldTerminate(NSApp) == .terminateCancel else { fatalError("Busy quit must await confirmation") }
            try await waitUntil { warnings == previousWarnings + 1 }
            guard !didFinish, !session.isClosing, try await requiresAgentStop(workbench),
                  try await workbench.agentRun(runId: runID).status == .preparing else {
                fatalError("Cancelling quit must leave personal and worker reservations and draft editing untouched")
            }
        }
        let dismissal = QuitWarningDismissal()
        let timer = Timer(timeInterval: 0.05, target: dismissal, selector: #selector(QuitWarningDismissal.inspectWarning(_:)),
                          userInfo: nil, repeats: true)
        RunLoop.main.add(timer, forMode: .modalPanel)
        RunLoop.main.add(timer, forMode: .common)
        defer { timer.invalidate() }
        let nativeWarning = PeerSpecLifecycle(scheduleRelaunch: { _, _ in fatalError("Cancelled quit cannot relaunch") },
                                             finishTermination: { didFinish = true },
                                             closeWorkbench: { _ in fatalError("A cancelled quit must not close the workbench") })
        nativeWarning.model = model
        guard nativeWarning.applicationShouldTerminate(NSApp) == .terminateCancel else { fatalError("The actual warning must hold quit") }
        try await waitUntil { dismissal.clickedKeepWorking || dismissal.failure != nil }
        guard dismissal.clickedKeepWorking, dismissal.failure == nil, !didFinish, !session.isClosing,
              try await requiresAgentStop(workbench) else {
            fatalError(dismissal.failure ?? "Keep working in the actual warning must preserve the active reservation")
        }
        session.body = "Draft remains editable after cancelled quit"
        // The rest of this fixture keeps using the workbench, so the confirmed quits record the close instead of
        // performing it; the final check below runs the real close.
        let confirmed = PeerSpecLifecycle(scheduleRelaunch: { _, _ in fatalError("Quit cannot relaunch") },
                                         finishTermination: { didFinish = true }, confirmStopAgents: { _, _ in
            warnings += 1
            return true
        }, closeWorkbench: { _ in closes += 1 })
        confirmed.model = model
        guard confirmed.applicationShouldTerminate(NSApp) == .terminateCancel else { fatalError("Confirmed quit must wait for the shutdown gate") }
        try await waitUntil { didFinish }
        guard warnings == 3, closes == 1, !(try await requiresAgentStop(workbench)),
              try await workbench.agentRun(runId: runID).status == .interrupted,
              try await workbench.readDraft(draftId: id).body == session.body,
              confirmed.applicationShouldTerminate(NSApp) == .terminateNow else {
            fatalError("Confirmed quit must settle the synthetic orphan reservation and save the draft before finishing")
        }
        workspace.cancelClose()
        didFinish = false
        let idle = PeerSpecLifecycle(scheduleRelaunch: { _, _ in }, finishTermination: { didFinish = true },
                                    confirmStopAgents: { _, _ in fatalError("Idle quit must not warn") },
                                    closeWorkbench: { _ in closes += 1 })
        idle.model = model
        guard idle.applicationShouldTerminate(NSApp) == .terminateCancel else { fatalError("Idle quit must flush drafts") }
        try await waitUntil { didFinish }
        workspace.cancelClose()
        didFinish = false
        try runSQLite(database: database, statement: "ALTER TABLE agent_reservations RENAME TO unavailable_reservations;")
        let unreadable = PeerSpecLifecycle(scheduleRelaunch: { _, _ in }, finishTermination: { didFinish = true },
                                          confirmStopAgents: { _, _ in fatalError("An unavailable status requires an error before confirmation") },
                                          closeWorkbench: { _ in fatalError("An unreadable status must not close the workbench") })
        unreadable.model = model
        guard unreadable.applicationShouldTerminate(NSApp) == .terminateCancel else { fatalError("Unreadable active status must hold quit") }
        try await waitUntil { model.alert?.title == "Unable to check active sessions" }
        guard !didFinish, !session.isClosing else { fatalError("A status read failure must preserve the open discussion") }
        try runSQLite(database: database, statement: "ALTER TABLE unavailable_reservations RENAME TO agent_reservations;")
        guard closes == 2 else { fatalError("Each completed quit must close the workbench exactly once") }
        // The real close: it releases the data directory at once, even while this fixture still references the
        // workbench, so a second workbench opens it on the first attempt, and the closed one refuses every call.
        workspace.cancelClose()
        didFinish = false
        let closing = PeerSpecLifecycle(scheduleRelaunch: { _, _ in }, finishTermination: { didFinish = true },
                                       confirmStopAgents: { _, _ in fatalError("Idle quit must not warn") })
        closing.model = model
        guard closing.applicationShouldTerminate(NSApp) == .terminateCancel else { fatalError("Idle quit must flush drafts") }
        try await waitUntil { didFinish }
        guard model.workbench == nil else { fatalError("A completed quit must drop the closed workbench") }
        do {
            _ = try await workbench.agentRun(runId: runID)
            fatalError("A closed workbench must refuse later calls")
        } catch let error as WorkbenchError {
            guard case .Closed = error else { fatalError("A closed workbench must report Closed, not \(error)") }
        }
        _ = try await Workbench(dataDirectory: state.path, interface: "ConversationSessionDriver reopen")
        print("NATIVE_QUIT_ACTIVE_WARNING=PASS ACTUAL_WARNING_KEEP_WORKING=PASS CANCEL_RETAINS_WORK=PASS CONFIRM_FLUSHES_DRAFT=PASS IDLE_NO_WARNING=PASS READ_FAILURE_STAYS_OPEN=PASS CLOSE_RELEASES_DIRECTORY=PASS")
    }

    /// True while a provider turn or editing job would be stopped by quitting, as the core reports it.
    private static func requiresAgentStop(_ workbench: Workbench) async throws -> Bool {
        try await workbench.prepareShutdown().requiresAgentStop
    }

    /// A mutation must wait for the re-read requested during an older notice refresh, rather than navigating
    /// with the older snapshot or finishing before the committed state is published.
    @MainActor
    private static func checkAwaitedCatalogRefresh() async throws {
        var reads = 0
        var release: CheckedContinuation<Void, Never>?
        let refresh = CoalescedRefresh {
            reads += 1
            await withCheckedContinuation { release = $0 }
        }
        refresh.request()
        try await waitUntil { reads == 1 && release != nil }
        var isAwaiting = false
        var finished = false
        let mutation = Task {
            isAwaiting = true
            await refresh.refresh()
            finished = true
        }
        try await waitUntil { isAwaiting }
        release?.resume()
        release = nil
        try await waitUntil { reads == 2 && release != nil }
        guard !finished else { fatalError("Mutation returned before its catalog re-read finished") }
        release?.resume()
        release = nil
        await mutation.value
        guard finished && reads == 2 else { fatalError("Mutation did not await the coalesced catalog refresh") }
        print("NATIVE_AWAITED_CATALOG_REFRESH=PASS")
    }

    /// The composer answer follows the saved choices: wait for the autosave, then read the core's answer.
    @MainActor
    private static func settleComposer(_ session: ConversationSession) async throws {
        try await waitUntil { !session.isSaving }
        await session.refreshComposerState()
    }

    /// Whether the core holds a new editing submission back until a pending mode change settles.
    private static func isModeChangePending(_ reason: SendUnavailableReason?) -> Bool {
        if case .some(.modeChangePending) = reason { return true }
        return false
    }

    /// Checks the real send control with provider metadata only; mode changes never launch a turn.
    @MainActor
    private static func checkAgentSendAvailability(retainUIFixture: Bool = false) async throws {
        _ = NSApplication.shared
        NSApp.setActivationPolicy(.regular)
        NSApp.accessibilitySetValue(true, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
        let base = retainUIFixture
            ? URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build")
            : FileManager.default.temporaryDirectory
        let root = base.appendingPathComponent("peer-agent-send-\(UUID().uuidString)")
        defer { if !retainUIFixture { try? FileManager.default.removeItem(at: root) } }
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let settings = AgentSettings(workbench: workbench, changes: changes)
        settings.discover()
        try await waitUntil { !settings.isDiscovering }
        guard settings.setup?.available == true, let providerModel = settings.setup?.models.first else {
            fatalError("Agent send checks require installed provider metadata; no model turn is started")
        }
        settings.modelID = providerModel.id
        settings.reasoningEffort = providerModel.defaultReasoningEffort
        // The core's composer answer reads the saved provider settings, so the fixture saves them.
        guard await settings.configure() else {
            fatalError("Agent send checks require saved provider settings: \(settings.failure ?? "no failure")")
        }
        let window = NSWindow(contentRect: NSRect(x: 160, y: 180, width: 800, height: 420),
                              styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        func composerElements() -> [NSObject] {
            var visited = Set<ObjectIdentifier>()
            func collect(_ node: NSObject, depth: Int) -> [NSObject] {
                guard depth < 40, visited.insert(ObjectIdentifier(node)).inserted else { return [] }
                guard node.responds(to: NSSelectorFromString("accessibilityChildren")) else { return [node] }
                return [node] + (node.value(forKey: "accessibilityChildren") as? [NSObject] ?? []).flatMap { collect($0, depth: depth + 1) }
            }
            return collect(window, depth: 0)
        }
        func sendButton() -> NSObject? {
            composerElements().first {
                $0.responds(to: NSSelectorFromString("accessibilityIdentifier"))
                    && $0.value(forKey: "accessibilityIdentifier") as? String == "post-comment"
            }
        }
        for mode in [EditingMode.parallelSessions, .sequentialSessions, .singleWorker] {
            var options = try await workbench.editingOptions()
            options.defaultMode = mode
            options.workerModel = .codex("unavailable-worker-model")
            options.workerReasoning = "high"
            try await workbench.saveEditingOptions(options: options)
            let directory = root.appendingPathComponent(mode.label)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try Data("# Agent send fixture\n".utf8).write(to: directory.appendingPathComponent("README.md"))
            let specification = try await workbench.openSpecification(path: directory.path)
            let draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
            let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: settings)
            await session.editingActivity.refresh()
            guard session.editingActivity.failure == nil, session.editingActivity.snapshot?.effectiveMode == mode else {
                fatalError("A new specification must load its effective mode before enabling Agent send")
            }
            // The core answers about a posted discussion, so a first comment gives the composer one to ask about.
            session.body = "Seed comment"
            session.postComment()
            try await waitUntil { !session.isPosting && !session.isSaving }
            guard session.failure == nil, session.saved.conversationId != nil, session.messages.count == 1 else {
                fatalError("The send fixture must post its seed comment: \(session.failure ?? "no failure")")
            }
            session.body = "Discuss this specification"
            window.contentView = NSHostingView(rootView: AgentComposer(session: session, settings: settings, agent: session.agent).padding(12))
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            for composerMode in [ComposerMode.discuss, .proposeChanges] {
                session.composerMode = composerMode
                try await settleComposer(session)
                // Provider readiness is the core's answer (`composer_state`); the composer must follow it and
                // name the direct worker action.
                let available = session.composerState?.sendUnavailable?.blockingMessage == nil
                guard session.composerState?.mode == composerMode.stored,
                      session.canSubmitComposerMessage == available,
                      session.composerModeLabel == (mode == .singleWorker && composerMode == .proposeChanges ? "Submit work" : composerMode.label) else {
                    fatalError("The mode menu must name direct worker submission and follow the core's send availability")
                }
                try await waitUntil { sendButton()?.value(forKey: "accessibilityEnabled") as? Bool == available }
                try await waitUntil {
                    let showsApproval = composerElements().contains {
                        $0.responds(to: NSSelectorFromString("accessibilityIdentifier"))
                            && $0.value(forKey: "accessibilityIdentifier") as? String == "session-agent-edit-approval"
                    }
                    return showsApproval == (composerMode == .proposeChanges)
                }
            }
            if mode == .singleWorker {
                // Posting the seed comment saved the chat's personal choice. The composer keeps that choice;
                // the core resolves the worker override separately when it dispatches the queued job.
                guard session.composerState?.editingAction == .submitWork,
                      session.composerState?.selection?.model.modelId == "unavailable-worker-model" else {
                    fatalError("Submit work must report the worker override as its choice until the chat picks its own model")
                }
                session.selectModel(providerModel.id)
                session.selectReasoningEffort(providerModel.defaultReasoningEffort)
                try await settleComposer(session)
                guard session.composerState?.selection?.model.modelId == providerModel.id,
                      session.canSubmitComposerMessage == (session.composerState?.sendUnavailable?.blockingMessage == nil) else {
                    fatalError("A chat's own valid model must take precedence over the worker override")
                }
            }
            guard session.messages.count == 1, session.agent.latestRun == nil,
                  session.editingActivity.snapshot?.jobs.isEmpty == true else {
                fatalError("Selecting Agent must enable send without posting again or delegating work")
            }
            // Publish a retained transition directly: this fixture checks presentation of the
            // core's pending flag; core tests own which existing work delays a real selection.
            let pendingMode = mode == .sequentialSessions ? "ParallelSessions" : "SequentialSessions"
            try runSQLite(database: root.appendingPathComponent("state/workbench.sqlite").path,
                          statement: "UPDATE editing_specs SET selected_mode='\(pendingMode)',revision=revision+1 WHERE specification_id='\(specification.id)';")
            await session.editingActivity.refresh()
            guard session.editingActivity.snapshot?.modeChangePending == true else { fatalError("Missing pending-mode presentation fixture") }
            session.composerMode = .discuss
            try await settleComposer(session)
            guard !isModeChangePending(session.composerState?.sendUnavailable),
                  session.canSubmitComposerMessage == (session.composerState?.sendUnavailable?.blockingMessage == nil) else {
                fatalError("Pending editing mode must preserve personal Ask")
            }
            try await waitUntil { sendButton()?.value(forKey: "accessibilityEnabled") as? Bool == session.canSubmitComposerMessage }
            session.composerMode = .proposeChanges
            try await settleComposer(session)
            guard isModeChangePending(session.composerState?.sendUnavailable), !session.canSubmitComposerMessage,
                  session.composerSendHelp.contains("Ask remains available") else {
                fatalError("A pending session transition must block new edits with actionable composer help")
            }
            try await waitUntil { sendButton()?.value(forKey: "accessibilityEnabled") as? Bool == false }
            session.submitComposerMessage()
            guard !session.isPosting, session.messages.count == 1, session.body == "Discuss this specification" else {
                fatalError("Disabled editing admission must not post a new message or alter the draft")
            }
            // A valid worker override must still be blocked by the pending mode, independently
            // of the unavailable-model regression above.
            if mode == .singleWorker, let snapshot = session.editingActivity.snapshot {
                var options = snapshot.options
                options.workerModel = .codex(providerModel.id)
                options.workerReasoning = providerModel.defaultReasoningEffort
                _ = try await workbench.saveSpecificationEditingOptions(specificationId: specification.id, options: options,
                                                                       revision: snapshot.revision)
                await session.editingActivity.refresh()
                await session.refreshComposerState()
                guard !session.canSubmitComposerMessage else { fatalError("A valid worker model cannot bypass a pending mode change") }
            }
            session.composerMode = .note
            session.postComment()
            try await waitUntil { !session.isPosting && !session.isSaving }
            guard session.messages.count == 2, session.body.isEmpty else {
                fatalError("Pending editing mode must preserve explicit Comment posting")
            }
            session.composerMode = .discuss
            try await settleComposer(session)
            guard session.canResumeAgentAction == (session.composerState?.sendUnavailable?.blockingMessage == nil) else {
                fatalError("Pending editing mode must preserve Ask about a posted comment")
            }
            session.composerMode = .proposeChanges
            try await settleComposer(session)
            guard !session.canResumeAgentAction,
                  session.showsResumeAction == (session.composerState?.editingAction != .submitWork) else {
                fatalError("Pending mode must block editing resume and follow the selected editing action")
            }
            session.activateComposerAction()
            guard session.messages.count == 2, session.agent.latestRun == nil else {
                fatalError("Disabled editing resume must not post or admit another action")
            }
            if mode == .singleWorker {
                guard let snapshot = session.editingActivity.snapshot else { fatalError("Missing worker activity") }
                _ = try await workbench.selectEditingMode(specificationId: specification.id, mode: .singleWorker, revision: snapshot.revision)
                await session.editingActivity.refresh()
                guard let snapshot = session.editingActivity.snapshot else { fatalError("Missing current worker activity") }
                try await holdEditingQueue(workbench: workbench, root: root, specificationID: specification.id, revision: snapshot.revision)
                await session.editingActivity.refresh()
                guard let conversation = session.conversation, let trigger = session.messages.first else { fatalError("Missing personal-run origin") }
                let personalRunID = UUID().uuidString
                // Recovery must observe a live OS owner for this synthetic personal Ask;
                // inserting Running alone correctly represents an abandoned run.
                let leases = root.appendingPathComponent("state/agent-leases")
                try FileManager.default.createDirectory(at: leases, withIntermediateDirectories: true)
                let leaseDescriptor = Darwin.open(leases.appendingPathComponent("\(personalRunID).lock").path,
                                                  O_RDWR | O_CREAT | O_NOFOLLOW | O_CLOEXEC, mode_t(0o600))
                guard leaseDescriptor >= 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
                defer { Darwin.close(leaseDescriptor) }
                guard lockFixtureDescriptor(leaseDescriptor, LOCK_EX | LOCK_NB) == 0 else {
                    throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
                }
                let personalSnapshot = """
                {"run_id":"\(personalRunID)","conversation_id":"\(conversation.id)","specification_id":"\(specification.id)","captured_message_version":\(conversation.messageVersion),"context_id":"\(UUID().uuidString)","status":"Running","requested_model":{"provider":"Codex","model_id":"fixture-no-provider"},"requested_reasoning_effort":"high","effective_model":null,"effective_reasoning_effort":null,"provisional_text":"Synthetic personal Ask; no provider launched","error":null,"question_request":null,"capture":{"Ready":{"digest":"fixture-capture"}},"action":{"intent":"Answer","trigger_message_id":"\(trigger.id)","refinement_proposal_id":null}}
                """
                let database = root.appendingPathComponent("state/workbench.sqlite").path
                try runSQLite(database: database, statement:
                    "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('\(personalRunID)','\(conversation.id)','\(personalSnapshot)');")
                await session.agent.load(conversationID: conversation.id)
                await session.refreshComposerState()
                guard session.agent.hasActiveRun, !session.hasComposerActiveRun else { fatalError("Submit work must keep Send separate from the active personal Ask's Stop") }
                try runSQLite(database: database, statement:
                    "UPDATE editing_specs SET effective_mode='ParallelSessions',selected_mode='SingleWorker',revision=revision+1 WHERE specification_id='\(specification.id)';")
                await session.editingActivity.refresh()
                await session.refreshComposerState()
                guard session.composerModeLabel == "Submit work", session.editingActivity.snapshot?.modeChangePending == true,
                      !session.hasComposerActiveRun, !session.showsResumeAction, !session.canSubmitComposerMessage else {
                    fatalError("A pending switch to worker must show disabled Submit work instead of Stop for an unrelated personal Ask")
                }
                session.composerMode = .discuss
                try await settleComposer(session)
                guard session.hasComposerActiveRun else { fatalError("Ask must retain its personal Stop during a pending worker switch") }
                session.composerMode = .proposeChanges
                try runSQLite(database: database, statement:
                    "UPDATE editing_specs SET effective_mode='SingleWorker',revision=revision+1 WHERE specification_id='\(specification.id)';")
                await session.editingActivity.refresh()
                try await settleComposer(session)
                session.body = "Exact direct worker instruction\n\nKeep the captured draft unchanged."
                for compact in [false, true] {
                    window.setContentSize(NSSize(width: compact ? 480 : 800, height: 420))
                    window.contentView = NSHostingView(rootView: AgentComposer(session: session, settings: settings, agent: session.agent, compact: compact).padding(12))
                    try await waitUntil { sendButton()?.value(forKey: "accessibilityEnabled") as? Bool == true }
                    guard session.composerModeLabel == "Submit work", !session.hasComposerActiveRun else { fatalError("Worker submission must retain its own send action") }
                    let identifiers = composerElements().compactMap { node -> String? in
                        guard node.responds(to: NSSelectorFromString("accessibilityIdentifier")) else { return nil }
                        return node.value(forKey: "accessibilityIdentifier") as? String
                    }
                    guard identifiers.filter({ $0 == "post-comment" }).count == 1,
                          !identifiers.contains("prepare-worker-request"), !identifiers.contains("submit-worker-request"),
                          !identifiers.contains("review-worker-request") else { fatalError("Global and compact composers must show one Send without extra worker handoff buttons") }
                }
                let instruction = session.body
                session.activateComposerAction()
                try await waitUntil { !session.isPosting && !session.isAdmittingAgentAction && !session.hasPendingAgentAction }
                await session.editingActivity.refresh()
                await session.refreshComposerState()
                guard let job = session.editingActivity.snapshot?.jobs.last else { fatalError("Direct worker Send did not retain a job: \(session.failure ?? "no session failure")") }
                guard job.instruction == instruction, job.mode == .singleWorker, job.state == .queued else {
                    fatalError("Direct worker job changed instruction/mode/state: \(job.mode) / \(job.state) / \(job.instruction)")
                }
                guard session.editingActivity.snapshot?.paused == true else { fatalError("Direct worker Send unexpectedly resumed the fixture queue") }
                guard session.messages.last?.body == instruction, session.body.isEmpty else { fatalError("Direct worker receipt did not match the posted and cleared draft") }
                guard session.steering == nil else { fatalError("Direct worker Send steered the unrelated personal Ask") }
                let retainedPersonal = try await workbench.agentRun(runId: personalRunID)
                guard retainedPersonal.status == .running else { fatalError("Direct worker Send changed the live personal fixture: \(retainedPersonal.status) / \(retainedPersonal.error ?? "no diagnostic")") }
                session.composerMode = .discuss
                guard session.composerMode == .discuss, !session.showsAskModeWarning, session.hasComposerActiveRun else { fatalError("Worker Ask must retain its independent personal Stop") }
                session.composerMode = .proposeChanges
                guard !session.hasComposerActiveRun, !session.showsResumeAction, !session.canSubmitComposerMessage else { fatalError("An empty worker composer must remain disabled after acknowledgement") }
                session.activateComposerAction()
                await session.editingActivity.refresh()
                await session.refreshComposerState()
                guard session.editingActivity.snapshot?.jobs.count == 1 else { fatalError("Empty worker Send must not repeat the previous submission") }
                try runSQLite(database: database, statement: "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Completed') WHERE id='\(personalRunID)';")
                // The fixture writes the database directly, so the core publishes no `RunChanged`; loading the
                // conversation's runs stands in for that notice.
                await session.agent.load(conversationID: conversation.id)
                await session.refreshComposerState()
                session.composerMode = .discuss
                session.body = "Another immediate Ask"
                try await settleComposer(session)
                try await waitUntil { !session.agent.hasActiveRun }
                guard session.composerMode == .discuss, !session.showsAskModeWarning, session.canSubmitComposerMessage, !session.hasComposerActiveRun,
                      session.editingActivity.queuePosition(conversationID: conversation.id) == 1 else {
                    fatalError("Worker queued work must preserve independent personal Ask completion and Send")
                }
                session.showsAskModeWarning = false
                try await waitUntil { sendButton()?.value(forKey: "accessibilityEnabled") as? Bool == true }
                await session.agent.load(conversationID: conversation.id)
            }
            guard await session.prepareToClose() else { fatalError("Agent send fixture must flush its retained draft") }
        }
        try await checkQueuedSessionComposer(workbench: workbench, changes: changes, root: root, window: window, providerModel: providerModel)
        try await checkSessionQueueControls(workbench: workbench, changes: changes, root: root, window: window, providerModel: providerModel)
        if retainUIFixture {
            let workspace = ConversationWorkspace(workbench: workbench, changes: changes)
            await workspace.agentSettings.loadConfiguration()
            workspace.agentSettings.discover()
            try await waitUntil { !workspace.agentSettings.isDiscovering && workspace.agentSettings.setup != nil }
            let directory = root.appendingPathComponent("Inline queued chats")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try Data("# Inline queued chats\n\nThe original passage stays readable while its chats wait for editing.\n".utf8).write(to: directory.appendingPathComponent("README.md"))
            let spec = try await workbench.openSpecification(path: directory.path)
            let activity = workspace.agentSettings.editingActivity(for: spec.id)
            await activity.refresh()
            guard let initial = activity.snapshot else { fatalError("Missing inline UI fixture") }
            _ = try await workbench.selectEditingMode(specificationId: spec.id, mode: .sequentialSessions, revision: initial.revision)
            await activity.refresh()
            guard let selected = activity.snapshot else { fatalError("Missing inline UI mode") }
            try await holdEditingQueue(workbench: workbench, root: root, specificationID: spec.id, revision: selected.revision)
            await activity.refresh()
            let source = try await workbench.readDocument(operationId: UUID().uuidString, specificationId: spec.id, relativePath: "README.md")
            var ids: [String] = []
            for index in 1...2 {
                guard let id = await workspace.newDiscussion(snapshot: source, range: NSRange(location: 23, length: 20)),
                      let session = workspace.sessions[id] else { fatalError("Missing inline queue chat") }
                session.title = "Queued passage changes \(index)"
                session.body = "Editing request \(index) for this passage"
                session.selectModel(providerModel.id)
                session.selectReasoningEffort(providerModel.defaultReasoningEffort)
                session.composerMode = .proposeChanges
                session.activateComposerAction()
                try await waitUntil { !session.isPosting && !session.isAdmittingAgentAction && !session.hasPendingAgentAction }
                guard session.failure == nil, session.saved.conversationId != nil else { fatalError("Inline UI queue submission failed") }
                session.body = "Continue with this chat's queued work"
                guard await session.prepareToClose() else { fatalError("Inline UI draft must save") }
                ids.append(id)
            }
            let metadata = root.appendingPathComponent("queue-ui.json")
            try JSONSerialization.data(withJSONObject: ["state": root.appendingPathComponent("state").path,
                "specification": directory.path, "drafts": ids], options: .prettyPrinted).write(to: metadata)
            print("NATIVE_QUEUED_CHAT_UI_FIXTURE=\(metadata.path)")
        }
        var options = try await workbench.editingOptions()
        options.defaultMode = .parallelSessions
        try await workbench.saveEditingOptions(options: options)
        let directory = root.appendingPathComponent("Paged inline send")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let source = "# Inline Send\n\nA passage for a long discussion.\n"
        try Data(source.utf8).write(to: directory.appendingPathComponent("README.md"))
        let specification = try await workbench.openSpecification(path: directory.path)
        let snapshot = try await workbench.readDocument(operationId: UUID().uuidString, specificationId: specification.id, relativePath: "README.md")
        var draft = try await workbench.startInlineDiscussionDraft(request: InlineDiscussionDraftRequest(
            specificationId: specification.id, draftId: UUID().uuidString, relativePath: "README.md",
            expectedRevision: snapshot.revision, startUtf16: 0, endUtf16: 13, kind: .passage))
        for index in 1...51 {
            draft = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision,
                title: "Paged inline Send", body: "Posted context \(index)")
            _ = try await workbench.submitAndAct(request: SubmitRequest(draftId: draft.id, draftRevision: draft.revision, submissionId: UUID().uuidString, contentDigest: "fixture", mode: .post, targetRun: nil, choice: nil, refinementId: nil))
            draft = try await workbench.readDraft(draftId: draft.id)
        }
        let paged = ConversationSession(workbench: workbench, draft: draft, agentSettings: settings)
        settings.modelID = providerModel.id
        settings.reasoningEffort = providerModel.defaultReasoningEffort
        await paged.editingActivity.refresh()
        paged.composerMode = .discuss
        await paged.loadMessages(after: 0)
        try await settleComposer(paged)
        guard let latest = paged.selectedComment, latest.body == "Posted context 51",
              paged.hasNextPage, !paged.messages.contains(where: { $0.id == latest.id }),
              paged.canResumeAgentAction, !paged.canAct(on: latest) else {
            fatalError("Ask must continue a freshly read newest input outside the visible page without enabling off-page row actions")
        }
        window.setContentSize(NSSize(width: 480, height: 420))
        window.contentView = NSHostingView(rootView: AgentComposer(session: paged, settings: settings, agent: paged.agent, compact: true).padding(12))
        try await waitUntil { sendButton()?.value(forKey: "accessibilityEnabled") as? Bool == true }
        guard let earlier = paged.messages.first else { fatalError("Missing earlier posted input") }
        paged.selectComment(messageID: earlier.id)
        await paged.loadMessages(after: latest.ordinal - 1)
        guard paged.selectedComment?.id == earlier.id, paged.canResumeAgentAction,
              !paged.messages.contains(where: { $0.id == earlier.id }) else {
            fatalError("Paging must preserve an explicit earlier input and keep Ask Send available")
        }
        let corrected = try await workbench.correctMessage(messageId: earlier.id, expectedVersion: earlier.version,
                                                          body: "Corrected earlier posted input")
        await paged.loadMessages(after: latest.ordinal - 1)
        guard paged.selectedComment?.id == corrected.id, paged.selectedComment?.version == corrected.version,
              paged.selectedComment?.body == corrected.body, paged.canResumeAgentAction,
              paged.pageAfter == latest.ordinal - 1 else {
            fatalError("Off-page selection must refresh its exact corrected version without changing the displayed page")
        }
        // The core names why a send is unavailable; the composer words each typed reason.
        guard SendUnavailableReason.modelNotAdvertised(model: "unavailable-saved-model").blockingMessage
                .contains("saved model is unavailable"),
              SendUnavailableReason.effortUnsupported(model: providerModel.id, effort: "unsupported-reasoning")
                .blockingMessage.contains("supported reasoning") else {
            fatalError("Every typed send-unavailable reason must be worded for the composer")
        }
        try runSQLite(database: root.appendingPathComponent("state/workbench.sqlite").path,
                      statement: "UPDATE editing_specs SET selected_mode='SequentialSessions',revision=revision+1 WHERE specification_id='\(specification.id)';")
        await paged.editingActivity.refresh()
        paged.body = "Continue"
        paged.composerMode = .proposeChanges
        try await settleComposer(paged)
        guard isModeChangePending(paged.composerState?.sendUnavailable), !paged.canSubmitComposerMessage,
              paged.composerSendUnavailableReason?.contains("Switching to Sequential") == true else {
            fatalError("A pending mode switch must explain the disabled Agent Send beside the draft")
        }
        try await waitUntil { sendButton()?.value(forKey: "accessibilityEnabled") as? Bool == false }
        try await waitUntil {
            composerElements().contains {
                $0.responds(to: NSSelectorFromString("accessibilityIdentifier"))
                    && $0.value(forKey: "accessibilityIdentifier") as? String == "composer-send-show-activity"
            }
        }
        paged.composerMode = .discuss
        try await settleComposer(paged)
        guard paged.canSubmitComposerMessage == (paged.composerState?.sendUnavailable?.blockingMessage == nil),
              !isModeChangePending(paged.composerState?.sendUnavailable) else {
            fatalError("Switching the same nonempty pending-mode draft to Ask must not be held back by the mode switch")
        }
        try await waitUntil { sendButton()?.value(forKey: "accessibilityEnabled") as? Bool == paged.canSubmitComposerMessage }
        guard paged.agent.latestRun == nil, paged.messages.count == 1, paged.messages[0].id == latest.id else {
            fatalError("Availability checks must not post input, start a provider or replace the displayed page")
        }
        paged.composerMode = .proposeChanges
        guard await paged.prepareToClose() else { fatalError("Paged Send fixture must retain its draft") }
        if retainUIFixture {
            let metadata = root.appendingPathComponent("send-ui.json")
            try JSONSerialization.data(withJSONObject: ["state": root.appendingPathComponent("state").path,
                "specification": directory.path, "draft": paged.id], options: .prettyPrinted).write(to: metadata)
            print("NATIVE_AGENT_SEND_UI_FIXTURE=\(metadata.path)")
        }
        print("NATIVE_PAGED_INLINE_ASK_SEND=PASS RETAINED_OFF_PAGE_CORRECTION=PASS VISIBLE_SEND_BLOCK_REASON=PASS PENDING_MODE_ASK_SEND=PASS")
        print("NATIVE_AGENT_SEND_MODES=PASS ONE_STEP_WORKER_SUBMIT=PASS WORKER_OVERRIDE_RESOLVED_BY_CORE=PASS NO_IMPLICIT_DELEGATION=PASS PENDING_EDIT_BLOCK=PASS PERSONAL_ASK_PRESERVED=PASS")
    }

    /// Holds disposable work with an intervention reason independently of the native Pause control.
    @MainActor
    private static func holdEditingQueue(workbench: Workbench, root: URL, specificationID: String, revision: Int64) async throws {
        try runSQLite(database: root.appendingPathComponent("state/workbench.sqlite").path, statement:
            "UPDATE editing_specs SET paused=1,reason='Test requires manual intervention',revision=revision+1 WHERE specification_id='\(specificationID)' AND revision=\(revision);")
        let held = try await workbench.editingActivity(specificationId: specificationID)
        guard held.paused, held.reason == "Test requires manual intervention", held.revision == revision + 1 else {
            fatalError("Disposable queue intervention hold was not retained")
        }
    }

    /// Checks originating-session Ask warnings and Stop/Continue through the mounted production composer.
    /// Synthetic owned turns exercise cancellation receipts and real deadlines without starting a provider.
    @MainActor
    private static func checkSessionQueueControls(workbench: Workbench, changes: WorkbenchChanges, root: URL, window: NSWindow, providerModel: AgentModel) async throws {
        func elements(_ node: NSObject, depth: Int = 0) -> [NSObject] {
            guard depth < 35 else { return [] }
            let children = node.responds(to: NSSelectorFromString("accessibilityChildren"))
                ? node.value(forKey: "accessibilityChildren") as? [NSObject] ?? [] : []
            return [node] + children.flatMap { elements($0, depth: depth + 1) }
        }
        func element(_ identifier: String) -> NSObject? {
            elements(window).first { $0.responds(to: NSSelectorFromString("accessibilityIdentifier"))
                && $0.value(forKey: "accessibilityIdentifier") as? String == identifier }
        }
        func askConfirmationWindow() -> NSWindow? {
            NSApp.windows.first { candidate in
                candidate.isVisible && elements(candidate).contains { node in
                    node.responds(to: NSSelectorFromString("accessibilityLabel"))
                        && node.value(forKey: "accessibilityLabel") as? String == "Remove job and send"
                }
            }
        }
        for mode in [EditingMode.sequentialSessions, .singleWorker] {
            let directory = root.appendingPathComponent("Session controls \(mode.label)")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try Data("# Session controls\n\nRetained source.\n".utf8).write(to: directory.appendingPathComponent("README.md"))
            let spec = try await workbench.openSpecification(path: directory.path)
            var view = try await workbench.editingActivity(specificationId: spec.id)
            view = try await workbench.selectEditingMode(specificationId: spec.id, mode: mode, revision: view.revision)
            try await holdEditingQueue(workbench: workbench, root: root, specificationID: spec.id, revision: view.revision)
            let settings = AgentSettings(workbench: workbench, changes: changes)
            await settings.loadConfiguration()
            settings.discover()
            try await waitUntil { !settings.isDiscovering }
            let draft = try await workbench.startChatDraft(specificationId: spec.id, draftId: UUID().uuidString)
            let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: settings)
            await session.editingActivity.refresh()
            session.selectModel(providerModel.id)
            session.selectReasoningEffort(providerModel.defaultReasoningEffort)
            session.composerMode = .proposeChanges
            session.body = "Editing instruction"
            session.activateComposerAction()
            try await waitUntil { !session.isPosting && session.saved.conversationId != nil && !session.hasPendingAgentAction }
            guard let conversationID = session.saved.conversationId else { fatalError("Missing session-control origin") }
            let activity = session.editingActivity
            session.body = "Retained unsent draft"
            window.setContentSize(NSSize(width: mode == .singleWorker ? 480 : 900, height: 560))
            window.contentView = NSHostingView(rootView: AgentComposer(session: session, settings: settings, agent: session.agent, compact: mode == .singleWorker).padding(12))
            if mode == .sequentialSessions {
                session.selectComposerMode(.discuss)
                try await settleComposer(session)
                try await waitUntil { element("composer-send-unavailable") != nil }
                guard session.composerMode == .discuss, !session.showsAskModeWarning,
                      session.canSubmitComposerMessage, askConfirmationWindow() == nil,
                      activity.queuePosition(conversationID: conversationID) == 1 else { fatalError("Selecting Ask must show its notice without withdrawing work or opening confirmation") }
                session.selectComposerMode(.proposeChanges)
                try await settleComposer(session)
                try await waitUntil { element("composer-send-unavailable") == nil }
                guard activity.queuePosition(conversationID: conversationID) == 1 else { fatalError("Returning to Agent must hide the notice and retain the job") }
                session.selectComposerMode(.discuss)
                try await settleComposer(session)
                try await waitUntil { element("post-comment")?.value(forKey: "accessibilityEnabled") as? Bool == true }
                guard let send = element("post-comment") else { fatalError("Ask Send is not mounted") }
                _ = send.perform(NSSelectorFromString("accessibilityPerformPress"))
                try await waitUntil { askConfirmationWindow() != nil }
                guard session.composerMode == .discuss, activity.queuePosition(conversationID: conversationID) == 1 else { fatalError("Ask Send confirmation must precede withdrawal") }
                guard let confirmation = askConfirmationWindow() else { fatalError("Missing native Ask confirmation") }
                let cancel = elements(confirmation).first { $0.responds(to: NSSelectorFromString("accessibilityLabel")) && $0.value(forKey: "accessibilityLabel") as? String == "Cancel" }
                guard let cancel else { fatalError("Ask Send warning must provide a native cancel action") }
                _ = cancel.perform(NSSelectorFromString("accessibilityPerformPress"))
                try await waitUntil { askConfirmationWindow() == nil && !session.showsAskModeWarning }
                guard session.body == "Retained unsent draft", session.composerMode == .discuss,
                      activity.queuePosition(conversationID: conversationID) == 1 else { fatalError("Cancelled Ask Send must preserve selection, queue and draft") }
                // The atomic common-core submission posts one Ask after confirmed withdrawal.
                let messageCount = session.messages.filter { $0.author.isLocalHuman }.count
                try await settleComposer(session)
                try await waitUntil { element("post-comment")?.value(forKey: "accessibilityEnabled") as? Bool == true }
                _ = element("post-comment")?.perform(NSSelectorFromString("accessibilityPerformPress"))
                try await waitUntil { askConfirmationWindow() != nil }
                guard let confirmation = askConfirmationWindow(), let confirm = elements(confirmation).first(where: { $0.responds(to: NSSelectorFromString("accessibilityLabel")) && $0.value(forKey: "accessibilityLabel") as? String == "Remove job and send" }) else { fatalError("Missing dequeue/send confirmation") }
                _ = confirm.perform(NSSelectorFromString("accessibilityPerformPress"))
                try await waitUntil { !session.isDequeuingForAsk && !session.isPosting && session.body.isEmpty && !session.hasPendingMessageSubmission }
                guard activity.queuePosition(conversationID: conversationID) == nil,
                      session.messages.filter({ $0.author.isLocalHuman }).count == messageCount + 1,
                      session.messages.filter({ $0.body == "Retained unsent draft" }).count == 1 else { fatalError("Confirmed Ask must dequeue before posting exactly one message") }
                try await waitUntil { !session.agent.hasActiveRun }
                session.body = "Editing instruction"
            } else {
                session.selectComposerMode(.discuss)
                try await settleComposer(session)
                guard session.composerMode == .discuss, !session.showsAskModeWarning, session.canSubmitComposerMessage,
                      activity.queuePosition(conversationID: conversationID) == 1 else { fatalError("Single worker must allow Ask without dequeue or warning") }
            }
            session.composerMode = .proposeChanges
            try await settleComposer(session)
            session.activateComposerAction()
            try await waitUntil { !session.isPosting && !session.hasPendingAgentAction }
            await activity.refresh()
            for resume in [true, false] {
                guard let job = activity.queuedJob(conversationID: conversationID) else { fatalError("Missing stopped-job fixture") }
                let leases = root.appendingPathComponent("state/agent-leases")
                try FileManager.default.createDirectory(at: leases, withIntermediateDirectories: true)
                var descriptor = Darwin.open(leases.appendingPathComponent("\(job.jobId).lock").path, O_RDWR | O_CREAT | O_NOFOLLOW | O_CLOEXEC, mode_t(0o600))
                guard descriptor >= 0, lockFixtureDescriptor(descriptor, LOCK_EX | LOCK_NB) == 0 else { fatalError("Fixture must own its synthetic provider") }
                defer { if descriptor >= 0 { Darwin.close(descriptor) } }
                let database = root.appendingPathComponent("state/workbench.sqlite").path
                try runSQLite(database: database, statement: "BEGIN; UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Running') WHERE id='\(job.jobId)'; UPDATE editing_jobs SET state='Running',version=version+1 WHERE id='\(job.jobId)'; INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id,editing_worker) VALUES('\(job.jobId)','\(conversationID)','\(spec.id)','native-fixture',\(mode == .singleWorker ? 1 : 0)); UPDATE editing_specs SET revision=revision+1 WHERE specification_id='\(spec.id)'; COMMIT;")
                await activity.refresh()
                await session.agent.load(conversationID: conversationID)
                session.body = "Draft survives stopping"
                if mode == .singleWorker {
                    session.selectComposerMode(.discuss)
                    try await settleComposer(session)
                    guard !session.hasComposerActiveRun, session.canSubmitComposerMessage, !session.showsAskModeWarning else { fatalError("Ask must not expose the worker's Stop as a personal Stop") }
                    session.selectComposerMode(.proposeChanges)
                    try await settleComposer(session)
                }
                try await waitUntil { session.hasComposerActiveRun && element("stop-codex") != nil }
                _ = element("stop-codex")?.perform(NSSelectorFromString("accessibilityPerformPress"))
                try await waitUntil { !activity.isSaving && activity.sessionJob(conversationID: conversationID)?.version != job.version + 1 }
                guard session.hasComposerActiveRun else { fatalError("Unconfirmed foreign cancellation must remain active") }
                try runSQLite(database: database, statement: "BEGIN; UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Stopped') WHERE id='\(job.jobId)'; DELETE FROM agent_reservations WHERE run_id='\(job.jobId)'; UPDATE editing_specs SET revision=revision+1 WHERE specification_id='\(spec.id)'; COMMIT;")
                Darwin.close(descriptor); descriptor = -1
                // Direct SQL emits no notice. Commit the unchanged options through the core to wake
                // the dispatcher, standing in for the real worker's terminal publication.
                let settled = try await workbench.editingActivity(specificationId: spec.id)
                _ = try await workbench.saveSpecificationEditingOptions(specificationId: spec.id,
                    options: settled.usesAppDefault ? nil : settled.options, revision: settled.revision)
                await activity.refresh()
                session.agent.observeEditingQueue(conversationID: conversationID)
                try await waitUntil { session.stoppedEditingJob != nil && element("post-comment") != nil }
                if resume {
                    _ = element("post-comment")?.perform(NSSelectorFromString("accessibilityPerformPress"))
                    try await waitUntil { !activity.isSaving && activity.queuedJob(conversationID: conversationID) != nil }
                    guard activity.queuedJob(conversationID: conversationID)?.jobId != job.jobId else { fatalError("Continue must retain stopped history and create one explicit continuation") }
                } else {
                    try await waitUntil {
                        let stopped = activity.snapshot?.jobs.first { $0.jobId == job.jobId }
                        return stopped?.state == EditingJobState.cancelled && stopped?.canRetry == true
                    }
                    guard session.stoppedEditingJob == nil, !session.hasComposerActiveRun else { fatalError("Elapsed stop must remove Continue and Stop") }
                }
                guard activity.snapshot?.paused == true, session.body == "Draft survives stopping" else { fatalError("Session controls must preserve explicit queue pause and unsent input") }
            }
            guard await session.prepareToClose() else { fatalError("Session control draft must save") }
        }
        print("NATIVE_ASK_SELECTION_RETAINS_QUEUE=PASS ASK_NOTICE_AGENT_HIDE=PASS ASK_SEND_DEQUEUE_CANCEL_CONFIRM=PASS SESSION_STOP_BOTH_MODES=PASS SESSION_CONTINUE=PASS FIVE_SECOND_STOP_RETRY=PASS STOP_DRAFT_PRESERVED=PASS")
    }

    /// Queued inputs share one chat position in both ordered modes; Ask requires explicit withdrawal.
    @MainActor
    private static func checkQueuedSessionComposer(workbench: Workbench, changes: WorkbenchChanges, root: URL, window: NSWindow, providerModel: AgentModel) async throws {
        let workspace = ConversationWorkspace(workbench: workbench, changes: changes)
        await workspace.agentSettings.loadConfiguration()
        workspace.agentSettings.discover()
        try await waitUntil { !workspace.agentSettings.isDiscovering && workspace.agentSettings.setup != nil }
        for mode in [EditingMode.sequentialSessions, .singleWorker] {
            let directory = root.appendingPathComponent("Queued chats \(mode.label)")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try Data("# Queued chats\n\nOriginal source.\n".utf8).write(to: directory.appendingPathComponent("README.md"))
            let specification = try await workbench.openSpecification(path: directory.path)
            let activity = workspace.agentSettings.editingActivity(for: specification.id)
            await activity.refresh()
            guard let initial = activity.snapshot else { fatalError("Missing session queue fixture") }
            _ = try await workbench.selectEditingMode(specificationId: specification.id, mode: mode, revision: initial.revision)
            await activity.refresh()
            guard let selected = activity.snapshot else { fatalError("Missing selected queue mode") }
            try await holdEditingQueue(workbench: workbench, root: root, specificationID: specification.id, revision: selected.revision)
            await activity.refresh()
            var sessions: [ConversationSession] = []
            for index in 1...2 {
                guard let id = await workspace.newGlobalDiscussion(specificationID: specification.id),
                      let session = workspace.sessions[id] else { fatalError("Missing queue chat") }
                session.title = "Waiting chat \(index)"
                session.body = "Editing request \(index)"
                session.selectModel(providerModel.id)
                session.selectReasoningEffort(providerModel.defaultReasoningEffort)
                session.composerMode = .proposeChanges
                guard session.canSubmitComposerMessage else { fatalError("Valid queued Send disabled") }
                session.activateComposerAction()
                try await waitUntil { !session.isPosting && !session.isAdmittingAgentAction && !session.hasPendingAgentAction }
                guard session.saved.conversationId != nil, session.failure == nil else { fatalError("Queue submission failed: \(session.failure ?? "no receipt")") }
                sessions.append(session)
            }
            let first = sessions[0], second = sessions[1]
            guard let firstConversation = first.saved.conversationId, let secondConversation = second.saved.conversationId else { fatalError("Missing posted queue chats") }
            await activity.refresh()
            guard let original = activity.queuedJob(conversationID: firstConversation) else { fatalError("Missing first queued admission") }
            first.body = "More detail for the same waiting work"
            first.activateComposerAction()
            try await waitUntil { !first.isPosting && !first.isAdmittingAgentAction && !first.hasPendingAgentAction }
            await activity.refresh()
            guard activity.snapshot?.jobs.filter({ $0.state == .queued }).count == 2,
                  activity.queuedJob(conversationID: firstConversation)?.jobId != original.jobId,
                  activity.queuePosition(conversationID: firstConversation) == 1,
                  activity.queuePosition(conversationID: secondConversation) == 2,
                  activity.snapshot?.jobs.first(where: { $0.jobId == original.jobId })?.state == .skipped else {
                fatalError("Later input must update one waiting chat, retain superseded history and preserve queue order")
            }
            await workspace.loadDiscussionSummaries(specificationID: specification.id)
            window.setContentSize(NSSize(width: 1000, height: 620))
            window.contentView = NSHostingView(rootView: DiscussionNavigator(workspace: workspace, specificationID: specification.id,
                revealAnchor: nil, requestReattachment: nil).padding(12))
            try await QueuedSessionBadgeChecks.expectPositions(in: window, queuedRows: [first.id: 1, second.id: 2], rowTitles: [first.id: first.title, second.id: second.title])
            guard let firstJob = activity.queuedJob(conversationID: firstConversation),
                  let secondJob = activity.queuedJob(conversationID: secondConversation), let beforeOrder = activity.snapshot else {
                fatalError("Missing reorder queue state")
            }
            // Change authoritative order without opening Activity or calling refresh. Mounted rows
            // must share one scalar-revision observer and reflect both positions automatically.
            _ = try await workbench.reorderEditingQueue(specificationId: specification.id, revision: beforeOrder.revision,
                                                       jobIds: [secondJob.jobId, firstJob.jobId])
            try await QueuedSessionBadgeChecks.expectPositions(in: window, queuedRows: [first.id: 2, second.id: 1], rowTitles: [first.id: first.title, second.id: second.title])
            if let content = window.contentView, let bitmap = content.bitmapImageRepForCachingDisplay(in: content.bounds) {
                content.cacheDisplay(in: content.bounds, to: bitmap)
                guard let png = bitmap.representation(using: .png, properties: [:]) else { fatalError("Queue fixture PNG unavailable") }
                try png.write(to: root.appendingPathComponent("queued-chats-\(mode == .singleWorker ? "worker" : "sequential").png"))
            } else { fatalError("Queue fixture snapshot unavailable") }

            // A failed pre-post save has no committed submission identity and must release the captured mode.
            guard let failedID = await workspace.newGlobalDiscussion(specificationID: specification.id),
                  let failed = workspace.sessions[failedID] else { fatalError("Missing failed-save chat") }
            _ = try await workbench.saveDraft(draftId: failed.id, expectedRevision: failed.saved.revision,
                                              title: "Externally saved fixture", body: "Server draft")
            failed.title = "Failed save chat"
            failed.body = "Retained local draft"
            failed.selectModel(providerModel.id)
            failed.selectReasoningEffort(providerModel.defaultReasoningEffort)
            failed.composerMode = .proposeChanges
            failed.activateComposerAction()
            try await waitUntil { !failed.isPosting && !failed.isSaving }
            guard failed.failure != nil, failed.saved.conversationId == nil, failed.body == "Retained local draft" else {
                fatalError("A failed save must retain unposted input")
            }
            failed.composerMode = .discuss
            guard failed.canSubmitComposerMessage else { fatalError("A failed pre-post Agent save must not freeze Ask into Agent") }
            guard let beforeSwitch = activity.snapshot else { fatalError("Missing pending queue snapshot") }
            let nextMode: EditingMode = mode == .singleWorker ? .sequentialSessions : .singleWorker
            _ = try await workbench.selectEditingMode(specificationId: specification.id, mode: nextMode, revision: beforeSwitch.revision)
            await activity.refresh()
            guard activity.snapshot?.modeChangePending == true, failed.canSubmitComposerMessage,
                  failed.composerSendUnavailableReason == nil else { fatalError("Failed-save Ask must remain sendable while switching mode") }

            first.body = "A correction while this chat waits"
            first.composerMode = .discuss
            try await settleComposer(first)
            if mode == .sequentialSessions {
                guard first.composerMode == .discuss, !first.showsAskModeWarning, first.canSubmitComposerMessage,
                      first.composerSendUnavailableReason == first.askModeWarning else { fatalError("Queued Ask selection must retain work and show its pre-send notice") }
                first.showsAskModeWarning = false
            } else {
                guard first.composerMode == .discuss, !first.showsAskModeWarning, first.canSubmitComposerMessage else { fatalError("Single worker Ask must remain immediate") }
            }
            first.composerMode = .proposeChanges
            try await settleComposer(first)
            guard first.canSubmitComposerMessage, first.composerSendUnavailableReason == nil else { fatalError("A pending switch must allow updates to existing waiting work") }
            first.activateComposerAction()
            try await waitUntil { !first.isPosting && !first.isAdmittingAgentAction && !first.hasPendingAgentAction }
            await activity.refresh()
            guard activity.queuedJob(conversationID: firstConversation)?.instruction == "A correction while this chat waits",
                  activity.queuePosition(conversationID: firstConversation) == 2,
                  activity.snapshot?.effectiveMode == mode, activity.snapshot?.jobs.filter({ $0.state == .queued }).count == 2 else {
                fatalError("Existing waiting-chat updates must retain effective mode and position")
            }
            first.composerMode = .discuss
            first.body = "Another Ask without waiting"
            guard let freshID = await workspace.newGlobalDiscussion(specificationID: specification.id),
                  let fresh = workspace.sessions[freshID] else { fatalError("Missing new chat for pending-mode refusal") }
            fresh.title = "Pending new chat"
            fresh.body = "First editing request"
            fresh.selectModel(providerModel.id)
            fresh.selectReasoningEffort(providerModel.defaultReasoningEffort)
            fresh.composerMode = .proposeChanges
            fresh.submitComposerMessage()
            try await waitUntil { !fresh.isPosting && !fresh.isSaving }
            // An unposted chat has no conversation to ask the core about, so the admission itself refuses the edit.
            guard fresh.saved.conversationId == nil, fresh.failure != nil, fresh.body == "First editing request" else {
                fatalError("New chat must not bypass pending editing mode: the core refuses and the draft stays")
            }
            fresh.failure = nil
            fresh.composerMode = .discuss
            guard fresh.canSubmitComposerMessage else { fatalError("A new Ask must remain immediate during mode switching") }

            guard let waitingSecond = activity.queuedJob(conversationID: secondConversation) else { fatalError("Missing waiting second chat") }
            try await workbench.cancelQueuedEdit(jobId: waitingSecond.jobId, version: waitingSecond.version)
            try await QueuedSessionBadgeChecks.expectPositions(in: window, queuedRows: [first.id: 1], unqueuedRows: [second.id, fresh.id, failed.id], rowTitles: [first.id: first.title, second.id: second.title, fresh.id: fresh.title, failed.id: failed.title])
            guard let fastJob = activity.queuedJob(conversationID: firstConversation) else { fatalError("Missing fast completion queue fixture") }
            var completionCount = 0
            let didComplete = first.agent.didComplete
            first.agent.didComplete = { run, outcome in completionCount += 1; didComplete?(run, outcome) }
            // Simulate a terminal snapshot between shared revision reads. Its immutable admission
            // is real; this starts no provider and verifies presentation, not source settlement.
            try runSQLite(database: root.appendingPathComponent("state/workbench.sqlite").path, statement:
                "BEGIN; UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Completed') WHERE id='\(fastJob.jobId)'; UPDATE editing_jobs SET state='NoChanges',version=version+1 WHERE id='\(fastJob.jobId)'; UPDATE editing_specs SET revision=revision+1 WHERE specification_id='\(specification.id)'; COMMIT;")
            // The fixture writes the database directly, so the core publishes no notice; reading Activity here
            // stands in for the `EditingChanged` notice a real commit would publish.
            await activity.refresh()
            first.agent.observeEditingQueue(conversationID: firstConversation)
            try await QueuedSessionBadgeChecks.expectPositions(in: window, queuedRows: [:], unqueuedRows: [first.id, second.id], rowTitles: [first.id: first.title, second.id: second.title])
            try await waitUntil { first.agent.outcome(for: fastJob.run) != nil && completionCount == 1 }
            first.agent.observeEditingQueue(conversationID: firstConversation)
            guard completionCount == 1 else { fatalError("A fast queued completion must reconcile its outcome and notification exactly once") }
            guard first.agent.runs.allSatisfy({ !$0.status.isActive }), second.agent.runs.allSatisfy({ !$0.status.isActive }) else {
                fatalError("Queue display and waiting submissions must not start a provider")
            }
            guard !(await failed.prepareToClose()), failed.body == "Retained local draft" else { fatalError("An unresolved save must preserve input and reject close") }
            for session in [first, second, fresh] { guard await session.prepareToClose() else { fatalError("Queue session must save on close") } }
        }
        print("NATIVE_CHAT_QUEUE_COALESCING=PASS QUEUE_BADGE_REORDER=PASS QUEUE_BADGE_CANCEL=PASS QUEUED_ASK_WARNING=PASS PENDING_CHAT_UPDATE=PASS FAILED_SAVE_ASK_SEND=PASS FAST_QUEUE_COMPLETION=PASS")
    }

    /// New composers inherit the last changed mode even before autosave or after an empty composer closes.
    @MainActor
    private static func checkNewDiscussionMode() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-new-discussion-mode-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root.appendingPathComponent("spec"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Modes\n".utf8).write(to: root.appendingPathComponent("spec/README.md"))
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let spec = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
        let snapshot = try await workbench.readDocument(operationId: UUID().uuidString, specificationId: spec.id, relativePath: "README.md")
        let workspace = ConversationWorkspace(workbench: workbench, changes: changes)
        guard let firstID = await workspace.newGlobalDiscussion(specificationID: spec.id),
              let first = workspace.sessions[firstID], first.composerMode == .note else {
            fatalError("the first new discussion must use Comment before a mode is selected")
        }
        for mode in [ComposerMode.discuss, .note, .proposeChanges] {
            first.composerMode = mode
            guard let inlineID = await workspace.newDiscussion(snapshot: snapshot, range: NSRange(location: 2, length: 5)),
                  let inline = workspace.sessions[inlineID], inline.composerMode == mode,
                  let globalID = await workspace.newGlobalDiscussion(specificationID: spec.id),
                  let global = workspace.sessions[globalID], global.composerMode == mode else {
                fatalError("new inline and global discussions must immediately inherit the selected mode")
            }
            inline.composerMode = mode == .note ? .discuss : .note
            guard first.composerMode == mode, global.composerMode == mode else {
                fatalError("selecting a mode must preserve other existing discussions")
            }
            await workspace.discardEmptyDraft(inline)
            guard workspace.sessions[inlineID] == nil,
                  let nextID = await workspace.newGlobalDiscussion(specificationID: spec.id),
                  let next = workspace.sessions[nextID], next.composerMode == inline.composerMode else {
                fatalError("closing an empty composer must retain its last selected mode for new discussions")
            }
        }
        // Restoring a different saved mode must not replace the last explicit selection.
        first.composerMode = .note
        first.body = "A retained discussion"
        guard await first.prepareToClose() else { fatalError("mode fixture must save its retained draft") }
        first.cancelClose()
        let restoredWorkspace = ConversationWorkspace(workbench: workbench, changes: changes)
        guard let selectionID = await restoredWorkspace.newGlobalDiscussion(specificationID: spec.id),
              let selection = restoredWorkspace.sessions[selectionID] else { fatalError("selection fixture unavailable") }
        selection.composerMode = .discuss
        await restoredWorkspace.load(specificationID: spec.id)
        guard restoredWorkspace.sessions[firstID]?.composerMode == .note,
              let nextID = await restoredWorkspace.newGlobalDiscussion(specificationID: spec.id),
              restoredWorkspace.sessions[nextID]?.composerMode == .discuss else {
            fatalError("loading retained discussion choices must not replace the mode for new discussions")
        }
        guard await workspace.prepareToClose(), await restoredWorkspace.prepareToClose(),
              first.saved.conversationId == nil, first.agent.latestRun == nil else {
            fatalError("mode changes must flush normally without posting or starting an agent")
        }
        print("NATIVE_NEW_DISCUSSION_MODE=PASS")
    }

    /// Checks durable paging and new composer placement through the production workspace.
    @MainActor
    private static func checkDiscussionOrdering() async throws {
        let retainedRoot = ProcessInfo.processInfo.environment["PEER_SPEC_DISCUSSION_FIXTURE_ROOT"]
        let root = retainedRoot.map { URL(fileURLWithPath: $0) }
            ?? FileManager.default.temporaryDirectory.appendingPathComponent("peer-spec-ordering-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root.appendingPathComponent("spec"), withIntermediateDirectories: true)
        defer { if retainedRoot == nil { try? FileManager.default.removeItem(at: root) } }
        try Data("# Discussion ordering\n\nReview discussions from newest to oldest.\n".utf8)
            .write(to: root.appendingPathComponent("spec/README.md"))
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let specification = try await workbench.openSpecification(path: root.appendingPathComponent("spec").path)
        var created: [String] = []
        for index in 1...52 {
            let draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
            let saved = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision,
                title: "Discussion \(index)", body: "Created in position \(index).")
            _ = try await workbench.submitAndAct(request: SubmitRequest(draftId: saved.id, draftRevision: saved.revision, submissionId: UUID().uuidString, contentDigest: "fixture", mode: .post, targetRun: nil, choice: nil, refinementId: nil))
            created.append(draft.id)
        }
        let workspace = ConversationWorkspace(workbench: workbench, changes: changes)
        await workspace.load(specificationID: specification.id)
        // The core orders and pages the discussions; the workspace shows its answer.
        func shown(_ workspace: ConversationWorkspace) -> [String] {
            workspace.displayedSessions(specificationID: specification.id, scope: .global, filter: .all).map(\.id)
        }
        let firstPage = shown(workspace)
        guard !firstPage.isEmpty, firstPage.count < created.count,
              firstPage == Array(created.reversed().prefix(firstPage.count)),
              workspace.hasMoreDiscussions(specificationID: specification.id, scope: .global, filter: .all),
              workspace.selectedDraftIDs[specification.id] == created.last else {
            fatalError("first page must show and select the newest discussion")
        }
        workspace.selectDiscussion(specificationID: specification.id, draftID: created[30])
        try await waitUntil {
            guard let conversation = workspace.sessions[created[30]]?.conversation else { return false }
            return conversation.readMessageVersion == conversation.messageVersion
        }
        try await waitUntil { !workspace.unreadConversationIDs.contains(workspace.sessions[created[30]]?.saved.conversationId ?? "") }
        guard let newest = await workspace.newGlobalDiscussion(specificationID: specification.id) else {
            fatalError("new composer must open")
        }
        await workspace.loadMoreDiscussions(specificationID: specification.id, scope: .global, filter: .all)
        guard shown(workspace) == [newest] + created.reversed(),
              workspace.selectedDraftIDs[specification.id] == created[30],
              !workspace.hasMoreDiscussions(specificationID: specification.id, scope: .global, filter: .all) else {
            fatalError("new composers must stay above older pages without changing selection")
        }
        guard let older = workspace.sessions[created[0]], let answered = workspace.sessions[created[1]],
              let conversationID = answered.saved.conversationId else { fatalError("older discussions must be loaded") }
        older.body = "Newest human comment"
        older.postComment()
        try await waitUntil { !older.isPosting && !older.isSaving }
        try await waitUntil { Array(shown(workspace).prefix(2)) == [newest, older.id] }
        guard older.failure == nil, workspace.selectedDraftIDs[specification.id] == created[30] else {
            fatalError("posting must reorder without changing selection")
        }
        let database = root.appendingPathComponent("state/workbench.sqlite").path
        let messageID = UUID().uuidString
        try runSQLite(database: database, statement: """
            BEGIN;
            INSERT INTO messages(id,conversation_id,version,actor) VALUES('\(messageID)','\(conversationID)',1,'codex:fixture');
            INSERT INTO message_versions(message_id,version,body,actor) VALUES('\(messageID)',1,'Newest Codex response','codex:fixture');
            UPDATE conversations SET message_version=message_version+1 WHERE id='\(conversationID)';
            COMMIT;
            """)
        await answered.loadMessages(after: 0)
        try await waitUntil { Array(shown(workspace).prefix(3)) == [newest, answered.id, older.id] }
        guard workspace.selectedDraftIDs[specification.id] == created[30] else {
            fatalError("confirmed Codex responses must reorder the list without changing selection")
        }
        // The core admits one workbench per data directory, so a restart is simulated by a new workspace that
        // reloads only the persisted discussions through the same core.
        let reopened = ConversationWorkspace(workbench: workbench, changes: changes)
        await reopened.load(specificationID: specification.id)
        guard Array(shown(reopened).prefix(2)) == [answered.id, older.id] else {
            fatalError("restart must retain latest-message order")
        }
        // Move the last loaded row before asking for more: the core's cursor must not skip or duplicate rows.
        guard let boundaryID = shown(reopened).last, let boundary = reopened.sessions[boundaryID] else {
            fatalError("page boundary must exist")
        }
        boundary.body = "Reply moves the page boundary"
        boundary.postComment()
        try await waitUntil { !boundary.isPosting && !boundary.isSaving }
        await reopened.loadMoreDiscussions(specificationID: specification.id, scope: .global, filter: .all)
        guard Set(shown(reopened)) == Set(created), shown(reopened).count == created.count,
              !reopened.hasMoreDiscussions(specificationID: specification.id, scope: .global, filter: .all) else {
            fatalError("paging after activity must retain each discussion exactly once")
        }
        print("NATIVE_DISCUSSION_ORDERING=PASS")
    }

    /// Exercises scoped paging and shared-editor receipts against the real Rust transaction boundary.
    @MainActor
    private static func checkBulkResolution(prepareUI: Bool = false) async throws {
        let base = prepareUI ? URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build")
            : FileManager.default.temporaryDirectory
        let root = base.appendingPathComponent("peer-bulk-resolution-\(UUID())")
        let repo = root.appendingPathComponent("project")
        let specURL = repo.appendingPathComponent(".specs/bulk-resolution")
        try FileManager.default.createDirectory(at: specURL, withIntermediateDirectories: true)
        defer { if !prepareUI { try? FileManager.default.removeItem(at: root) } }
        try Data("# Bulk resolution\n\nReview this passage.\n".utf8).write(to: specURL.appendingPathComponent("README.md"))
        let state = root.appendingPathComponent("state")
        let workbench = try await Workbench(dataDirectory: state.path, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        _ = try await workbench.addProject(operationId: UUID().uuidString, path: repo.path, label: "Bulk resolution validation", trust: .trusted)
        let specification = try await workbench.openSpecification(path: specURL.path)
        let snapshot = try await workbench.readDocument(operationId: UUID().uuidString, specificationId: specification.id, relativePath: "README.md")
        var globals: [Conversation] = []
        var inlines: [Conversation] = []
        for index in 0..<55 {
            let inline = index >= 52
            let draft: Draft
            if inline {
                draft = try await workbench.startInlineDiscussionDraft(request: InlineDiscussionDraftRequest(
                    specificationId: specification.id, draftId: UUID().uuidString, relativePath: "README.md",
                    expectedRevision: snapshot.revision, startUtf16: 19, endUtf16: 38, kind: .passage))
            } else {
                draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
            }
            let saved = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision,
                title: "\(inline ? "Inline" : "Global") discussion \(index + 1)", body: "Posted review comment \(index + 1)")
            let receipt = try await workbench.submitAndAct(request: SubmitRequest(draftId: saved.id, draftRevision: saved.revision, submissionId: UUID().uuidString, contentDigest: "fixture", mode: .post, targetRun: nil, choice: nil, refinementId: nil))
            let conversation = try await workbench.readConversation(conversationId: receipt.conversationId)
            if inline { inlines.append(conversation) } else { globals.append(conversation) }
        }
        let alreadyResolved = try await workbench.setConversationResolved(conversationId: globals[0].id,
            messageVersion: globals[0].messageVersion, resolutionVersion: globals[0].resolutionVersion, resolved: true)
        let unposted = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        let draft = try await workbench.saveDraft(draftId: unposted.id, expectedRevision: unposted.revision,
            title: "Unposted draft", body: "Keep this draft")
        if prepareUI {
            let metadata = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/resolve-all-ui.json")
            try JSONSerialization.data(withJSONObject: ["state": state.path, "root": root.path], options: .prettyPrinted).write(to: metadata)
            print("BULK_RESOLUTION_UI_FIXTURE=\(metadata.path)")
            return
        }
        let workspace = ConversationWorkspace(workbench: workbench, changes: changes)
        await workspace.load(specificationID: specification.id)
        await workspace.loadDiscussionSummaries(specificationID: specification.id)
        guard workspace.hasMoreDiscussions(specificationID: specification.id, scope: .global, filter: .all),
              let session = workspace.sessions.values.first(where: { $0.saved.conversationId == globals[51].id }) else {
            fatalError("fixture must retain a loaded editor with additional unloaded discussions")
        }
        await session.loadMessages(after: 0)
        session.body = "Unsent reply stays visible"
        session.visibleTranscriptMessageID = "retained-reading-position"
        workspace.selectedDraftIDs[specification.id] = session.id
        await workspace.resolveAll(specificationID: specification.id, scope: .global)
        guard workspace.failure == nil, session.conversation?.resolved == true,
              session.body == "Unsent reply stays visible", session.visibleTranscriptMessageID == "retained-reading-position",
              workspace.selectedDraftIDs[specification.id] == session.id else {
            fatalError("bulk receipts must update shared editors while retaining draft, selection and reading position")
        }
        for conversation in globals {
            let updated = try await workbench.readConversation(conversationId: conversation.id)
            guard updated.resolved, updated.resolutionVersion == 1 else {
                fatalError("bulk resolution must include unloaded pages and avoid resolving an already resolved thread again")
            }
        }
        guard try await workbench.readConversation(conversationId: alreadyResolved.id) == alreadyResolved,
              try await workbench.readDraft(draftId: draft.id) == draft else { fatalError("resolved history and unposted drafts must remain unchanged") }
        for conversation in inlines {
            guard try await workbench.readConversation(conversationId: conversation.id) == conversation else {
                fatalError("resolving globals must preserve inline discussions")
            }
        }
        await workspace.resolveAll(specificationID: specification.id, scope: .inline)
        guard workspace.failure == nil else { fatalError("inline resolution must succeed independently") }
        for conversation in inlines {
            guard try await workbench.readConversation(conversationId: conversation.id).resolved else {
                fatalError("inline resolution must resolve its selected scope")
            }
        }
        // A later human reply must win over an older bulk receipt delivered to this editor.
        let oldReceipt = try await workbench.readConversation(conversationId: globals[51].id)
        let replyDraft = try await workbench.startReplyDraft(conversationId: oldReceipt.id, draftId: UUID().uuidString)
        let reply = try await workbench.saveDraft(draftId: replyDraft.id, expectedRevision: replyDraft.revision, title: replyDraft.title, body: "New concern")
        _ = try await workbench.submitAndAct(request: SubmitRequest(draftId: reply.id, draftRevision: reply.revision, submissionId: UUID().uuidString, contentDigest: "fixture", mode: .post, targetRun: nil, choice: nil, refinementId: nil))
        await session.loadMessages(after: 0)
        session.applyResolutionReceipt(oldReceipt)
        guard session.conversation?.resolved == false else { fatalError("late bulk receipts must preserve newer reopened state") }
        let database = state.appendingPathComponent("workbench.sqlite").path
        try runSQLite(database: database, statement: "CREATE TRIGGER refuse_bulk_resolution BEFORE INSERT ON resolution_events BEGIN SELECT RAISE(ABORT,'fixture failure'); END;")
        await workspace.resolveAll(specificationID: specification.id, scope: .global)
        guard workspace.failure != nil, workspace.resolvingSpecificationIDs.isEmpty,
              try await workbench.readConversation(conversationId: oldReceipt.id).resolved == false else {
            fatalError("failed bulk writes must surface an error, release admission and retain open state")
        }
        try runSQLite(database: database, statement: "DROP TRIGGER refuse_bulk_resolution;")
        guard await workspace.prepareToClose() else { fatalError("retained drafts must flush on close") }
        print("NATIVE_BULK_RESOLUTION=PASS")
    }

    /// Exercises queue transfer, batching, stale versions and draft return through the native session/FFI.
    /// A live leased synthetic run stands in for the discussion's turn; no provider is launched.
    @MainActor
    private static func checkOpenDocumentViews() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-document-views-\(UUID().uuidString)")
        let spec = root.appendingPathComponent("spec")
        try FileManager.default.createDirectory(at: spec, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Source\n\nThe attached passage.\n".utf8).write(to: spec.appendingPathComponent("README.md"))
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let settings = AgentSettings(workbench: workbench, changes: changes)
        let specification = try await workbench.openSpecification(path: spec.path)
        let source = try await workbench.readDocument(operationId: UUID().uuidString, specificationId: specification.id, relativePath: "README.md")
        let draft = try await workbench.startInlineDiscussionDraft(request: InlineDiscussionDraftRequest(
            specificationId: specification.id, draftId: UUID().uuidString, relativePath: "README.md",
            expectedRevision: source.revision, startUtf16: 10, endUtf16: 31, kind: .passage))
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: settings)
        await session.loadAnchor()
        session.retainAnchorSource(viewID: "inline-view")
        session.retainAnchorSource(viewID: "detached-view")
        session.retainAnchorSource(viewID: "detached-view")
        guard session.failure == nil else { fatalError("Inline source registrations failed") }
        try workbench.setOpenDocuments(documents: [OpenDocument(specificationId: specification.id, relativePath: "README.md", revision: source.revision)])
        // Reader navigation and one editor closing must leave the detached source registered.
        try workbench.setOpenDocuments(documents: [])
        session.releaseAnchorSource(viewID: "inline-view")
        let fillers = (0..<64).map { OpenDocument(specificationId: specification.id, relativePath: "fixture-\($0).md", revision: source.revision) }
        do {
            try workbench.setOpenDocumentsForView(viewId: "capacity-check", documents: fillers)
            fatalError("Detached source registration was lost during reader navigation")
        } catch let error as WorkbenchError {
            guard case .Limit = error else { throw error }
        }
        try workbench.setOpenDocumentsForView(viewId: "capacity-check", documents: Array(fillers.prefix(63)))
        session.releaseAnchorSource(viewID: "detached-view")
        session.releaseAnchorSource(viewID: "detached-view")
        try workbench.setOpenDocumentsForView(viewId: "capacity-check", documents: fillers)
        try workbench.setOpenDocumentsForView(viewId: "capacity-check", documents: [])
        guard session.failure == nil else { fatalError("Closing must release the detached source exactly once") }
        print("NATIVE_OPEN_DOCUMENT_VIEWS=PASS READER_NAVIGATION_RETAINS_DETACHED=PASS INDEPENDENT_CLOSE=PASS NO_DUPLICATE_REGISTRATION=PASS")
    }

    @MainActor
    private static func checkFollowUps() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-follow-ups-\(UUID().uuidString)")
        let spec = root.appendingPathComponent("spec")
        try FileManager.default.createDirectory(at: spec, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Follow-ups\n".utf8).write(to: spec.appendingPathComponent("README.md"))
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let settings = AgentSettings(workbench: workbench, changes: changes)
        let specification = try await workbench.openSpecification(path: spec.path)
        let initial = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        let posted = try await workbench.saveDraft(draftId: initial.id, expectedRevision: initial.revision, title: "Follow-ups", body: "Initial message")
        let receipt = try await workbench.submitAndAct(request: SubmitRequest(
            draftId: posted.id, draftRevision: posted.revision, submissionId: UUID().uuidString,
            contentDigest: SubmissionDigest.hex(body: posted.body, mode: .post, targetRun: nil),
            mode: .post, targetRun: nil, choice: nil, refinementId: nil))
        let draft = try await workbench.startReplyDraft(conversationId: receipt.conversationId, draftId: UUID().uuidString)
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: settings)
        let runID = UUID().uuidString
        let leases = root.appendingPathComponent("state/agent-leases")
        try FileManager.default.createDirectory(at: leases, withIntermediateDirectories: true)
        let descriptor = Darwin.open(leases.appendingPathComponent("\(runID).lock").path,
                                     O_RDWR | O_CREAT | O_NOFOLLOW | O_CLOEXEC, mode_t(0o600))
        guard descriptor >= 0, lockFixtureDescriptor(descriptor, LOCK_EX | LOCK_NB) == 0 else {
            fatalError("Follow-up fixture must own its synthetic turn")
        }
        defer { Darwin.close(descriptor) }
        let snapshot = """
        {"run_id":"\(runID)","conversation_id":"\(receipt.conversationId)","specification_id":"\(specification.id)","captured_message_version":1,"context_id":"\(UUID().uuidString)","status":"Running","requested_model":{"provider":"Codex","model_id":"fixture-no-provider"},"requested_reasoning_effort":"high","effective_model":null,"effective_reasoning_effort":null,"provisional_text":"Synthetic follow-up turn","error":null,"question_request":null,"capture":{"Ready":{"digest":"fixture-capture"}},"action":{"intent":"Answer","trigger_message_id":"\(receipt.messageId)","refinement_proposal_id":null}}
        """
        let database = root.appendingPathComponent("state/workbench.sqlite").path
        try runSQLite(database: database, statement: "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('\(runID)','\(receipt.conversationId)','\(snapshot)');")
        await session.loadMessages(after: 0)
        session.composerMode = .discuss
        session.body = "First follow-up"
        try await settleComposer(session)
        guard session.queuesFollowUp, session.canSubmitComposerMessage else { fatalError("The native composer must queue during its own turn") }
        session.submitComposerMessage()
        try await waitUntil { !session.isPosting && session.body.isEmpty }
        await session.followUps.refresh()
        guard let first = session.followUps.snapshot?.followUps.first,
              first.body == "First follow-up", first.mode == .ask,
              session.messages.count == 1, !session.hasPendingMessageSubmission else {
            fatalError("Queueing must transfer the draft without posting or leaving a retry identity")
        }
        session.body = "Second follow-up"
        try await settleComposer(session)
        session.submitComposerMessage()
        try await waitUntil { !session.isPosting && session.body.isEmpty }
        await session.followUps.refresh()
        guard let appended = session.followUps.snapshot?.followUps.first,
              session.followUps.snapshot?.followUps.count == 1,
              appended.body == "First follow-up\n\nSecond follow-up", appended.version > first.version else {
            fatalError("Same-choice follow-ups must append in delivery order")
        }
        do {
            try await workbench.removeFollowUp(followUpId: first.id, expectedVersion: first.version)
            fatalError("Stale follow-up removal must refuse")
        } catch let error as WorkbenchError {
            guard case .Conflict = error else { throw error }
        }
        // Draft text typed meanwhile precedes the follow-up when Edit returns it.
        session.body = "Keep my draft"
        session.editFollowUp(appended)
        try await waitUntil { !session.isPosting }
        guard session.body == "Keep my draft\n\nFirst follow-up\n\nSecond follow-up",
              session.followUps.snapshot?.followUps.isEmpty == true,
              session.messages.count == 1 else { fatalError("Edit must retain existing draft text and remove only its follow-up") }
        session.submitComposerMessage()
        try await waitUntil { !session.isPosting && session.body.isEmpty }
        await session.followUps.refresh()
        guard let waiting = session.followUps.snapshot?.followUps.first else { fatalError("Missing retained follow-up") }
        try runSQLite(database: database, statement: "UPDATE discussion_follow_ups SET hold_reason='TurnFailed',version=version+1 WHERE id='\(waiting.id)';")
        await session.followUps.refresh()
        guard let held = session.followUps.snapshot?.followUps.first, case .held(.turnFailed, _) = held.state else {
            fatalError("The core's held reason must remain explicit")
        }
        guard session.editNewestFollowUpFromEmptyComposer() else { fatalError("Empty-composer Up must take the newest retained follow-up back") }
        try await waitUntil { !session.isPosting }
        guard session.body == waiting.body, session.followUps.snapshot?.followUps.isEmpty == true else { fatalError("Up lost the retained message") }
        // Pin validation is still mandatory for the follow-up path.
        session.body = "[$missing](</missing/SKILL.md#peer-skill=invalid>)"
        session.submitComposerMessage()
        try await waitUntil { !session.isPosting }
        guard session.failure?.contains("Skill selection could not be validated") == true,
              session.followUps.snapshot?.followUps.isEmpty == true,
              session.body.contains("$missing") else { fatalError("Follow-up queueing bypassed skill validation") }
        print("NATIVE_FOLLOW_UP_QUEUE=PASS BATCHING=PASS NO_IMPLICIT_POST=PASS STALE_VERSION=PASS EDIT_RETAINS_DRAFT=PASS HELD_REASON=PASS EMPTY_UP=PASS SKILL_VALIDATION=PASS")
    }

    @MainActor
    static func main() async throws {
        if CommandLine.arguments.contains("--message-provenance-ui-fixture") {
            try await MessageProvenanceChecks.run(retainUIFixture: true)
            return
        }
        if CommandLine.arguments.contains("--message-provenance-only") {
            try await MessageProvenanceChecks.run()
            return
        }
        if CommandLine.arguments.contains("--provider-settings-only") {
            try await ProviderSelectionChecks.run()
            return
        }
        if CommandLine.arguments.contains("--open-document-views-only") {
            try await checkOpenDocumentViews()
            return
        }
        if CommandLine.arguments.contains("--follow-ups-only") {
            try await checkFollowUps()
            return
        }
        if CommandLine.arguments.contains("--catalog-refresh-only") {
            try await checkAwaitedCatalogRefresh()
            return
        }
        if CommandLine.arguments.contains("--agent-send-ui-fixture") {
            try await checkAgentSendAvailability(retainUIFixture: true)
            return
        }
        if CommandLine.arguments.contains("--quit-lifecycle-only") {
            try await checkQuitLifecycle()
            return
        }
        if CommandLine.arguments.contains("--agent-send-only") {
            try await checkAgentSendAvailability()
            return
        }
        if CommandLine.arguments.contains("--resolve-all-ui-fixture") {
            try await checkBulkResolution(prepareUI: true)
            return
        }
        if CommandLine.arguments.contains("--resolve-all-only") {
            try await checkBulkResolution()
            return
        }
        if CommandLine.arguments.contains("--question-layout-only") {
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent("peer-spec-question-layout-\(UUID().uuidString)")
            defer { try? FileManager.default.removeItem(at: directory) }
            let workbench = try await Workbench(dataDirectory: directory.path, interface: "ConversationSessionDriver")
            checkQuestionLayout(workbench: workbench)
            return
        }
        if CommandLine.arguments.contains("--discussion-ordering-only") {
            try await checkDiscussionOrdering()
            return
        }
        if CommandLine.arguments.contains("--discussion-deletion-only") {
            try await DiscussionDeletionChecks.run()
            return
        }
        if CommandLine.arguments.contains("--inline-tabs-only") {
            try await InlineDiscussionTabChecks.run()
            return
        }
        if CommandLine.arguments.contains("--refine-ui-fixture") {
            try await RefinementChecks.prepareUIFixture()
            return
        }
        if CommandLine.arguments.contains("--refine-provider-only") {
            try await RefinementChecks.runProvider()
            return
        }
        if CommandLine.arguments.contains("--composer-preferences-only") {
            try await checkComposerPreferences()
            try await checkNewDiscussionMode()
            return
        }
        if CommandLine.arguments.contains("--skills-provider-only") {
            try await checkInstalledSkillCompletion()
            return
        }
        if CommandLine.arguments.contains("--document-refresh-only") {
            try await checkDocumentRefresh()
            return
        }
        if CommandLine.arguments.contains("--skills-scrolling-only") {
            try await SkillCompletionScrollingChecks.run()
            return
        }
        guard WorkbenchErrorPresentation.describe(WorkbenchError.unavailable("Provider unavailable"))
            == "Provider unavailable" else {
            fatalError("native diagnostics must show the core message without generated enum syntax")
        }
        let geometry = RenderedDiscussionGeometry(x: 0.2, y: 0.1, width: 0.4, height: 0.05)
        let bounds = NSRect(x: 10, y: 30, width: 800, height: 600)
        guard geometry.rect(in: bounds, isFlipped: true) == NSRect(x: 170, y: 90, width: 320, height: 30),
              geometry.rect(in: bounds, isFlipped: false) == NSRect(x: 170, y: 540, width: 320, height: 30) else {
            fatalError("inline placement must respect the native view's vertical orientation and bounds origin")
        }
        let fixture = FileManager.default.temporaryDirectory.appendingPathComponent("peer-spec-native-chat-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: fixture.appendingPathComponent("spec"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: fixture) }
        try Data("# Native chat\n\nA **formatted** block with Café 🚀.\n".utf8).write(to: fixture.appendingPathComponent("spec/README.md"))
        try Data("# Another document\n".utf8).write(to: fixture.appendingPathComponent("spec/other.md"))
        let workbench = try await Workbench(dataDirectory: fixture.appendingPathComponent("state").path, interface: "ConversationSessionDriver")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        try await checkAwaitedCatalogRefresh()
        checkQuestionLiveness(workbench: workbench)
        try await MessageProvenanceChecks.run()
        try await DiscussionDeletionChecks.run()
        try await checkSkillCompletion()
        try await checkMountedSkillCompletion()
        try await SkillCompletionScrollingChecks.run()
        try await checkPromptSettings(workbench: workbench)
        try await RefinementChecks.run(workbench: workbench)
        try await checkComposerPreferences()
        try await checkNewDiscussionMode()
        let specification = try await workbench.openSpecification(path: fixture.appendingPathComponent("spec").path)
        try await checkEmptyDraftLifecycle(workbench: workbench, changes: changes, specificationID: specification.id)
        let draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: AgentSettings(workbench: workbench, changes: changes))
        checkTranscriptInvalidation(session: session)
        let invalidSkillMention = "[$missing](</missing/SKILL.md#peer-skill=invalid>)"
        session.body = invalidSkillMention
        session.submitComposerMessage()
        try await waitUntil { !session.isPosting && !session.isSaving }
        guard session.body == invalidSkillMention, session.saved.conversationId == nil,
              session.messages.isEmpty, session.failure != nil else {
            fatalError("invalid skill preflight must preserve the unposted draft and report its failure")
        }
        session.body = ""
        try await waitUntil { !session.isSaving }
        print("NATIVE_SKILL_PREFLIGHT_DRAFT=PASS")
        checkDiscussionOverlay(session: session)
        await checkOpeningDiscussionReveal(session: session)
        checkMessageScrollRouting()
        let sharedSettings = session.agentSettings
        let secondDraft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        let secondSession = ConversationSession(workbench: workbench, draft: secondDraft, agentSettings: sharedSettings)
        session.composerMode = .discuss
        sharedSettings.modelID = "session-model"
        sharedSettings.reasoningEffort = "high"
        guard secondSession.composerMode == .note,
              secondSession.modelID == "session-model",
              secondSession.reasoningEffort == "high" else {
            fatalError("a new discussion must keep its own mode and use the initial model defaults")
        }
        secondSession.composerMode = .proposeChanges
        guard session.composerMode == .discuss else {
            fatalError("changing another discussion must preserve this discussion's mode")
        }
        session.composerMode = .note
        guard secondSession.composerMode == .proposeChanges else {
            fatalError("switching to Note must not change another discussion's Agent mode")
        }
        print("NATIVE_COMPOSER_MODE_ISOLATION=PASS")
        sharedSettings.modelID = ""
        sharedSettings.reasoningEffort = ""
        session.title = "Durable native chat"
        session.body = "First text"
        session.body = "@ask remains a human message\n\n**Formatted** 🚀"
        try await waitUntil { !session.isSaving }
        guard !session.hasUnsavedInput, session.failure == nil else { fatalError("native autosave failed") }
        // An unposted discussion has no conversation to ask the core about, so the admission itself refuses an
        // Ask or an editing request without a configured provider, posts nothing and keeps the draft.
        for refused in [ComposerMode.discuss, .proposeChanges] {
            session.composerMode = refused
            session.submitComposerMessage()
            try await waitUntil { !session.isPosting }
            guard session.saved.conversationId == nil, session.failure != nil, session.messages.isEmpty,
                  session.body.hasPrefix("@ask remains a human message") else {
                fatalError("\(refused.label) must be refused by the admission without a configured provider")
            }
            session.failure = nil
        }
        session.composerMode = .note
        guard session.canSubmitComposerMessage else {
            fatalError("Note must remain available without a configured provider")
        }
        session.submitComposerMessage()
        session.submitComposerMessage()
        // The submission task has not resumed yet: a picker change cannot retarget its captured behavior.
        session.composerMode = .discuss
        try await waitUntil { !session.isPosting }
        guard session.failure == nil, session.saved.scope == .global,
              session.body.isEmpty, session.messages.count == 1,
              let globalConversation = session.conversation,
              globalConversation.scope == .global, session.hasActionableComment,
              !session.agent.hasActiveRun,
              session.editableMessage?.id == session.messages.last?.id,
              session.canStartAgentAction(for: session.messages[0]) else {
            fatalError("posting one native comment must create one message without starting an agent action")
        }
        guard (try await workbench.listAgentRuns(conversationId: globalConversation.id)).isEmpty,
              !session.agent.isStarting, !session.isAdmittingAgentAction, !session.hasPendingAgentAction else {
            fatalError("a captured Note must remain save-only after the mode picker changes during submission")
        }
        session.composerMode = .note
        print("NATIVE_COMPOSER_NOTE_MODE=PASS")
        let globalSummaries = try await workbench.discussionSummaries(
            specificationId: specification.id, scope: .global, filter: .all, sort: .latestActivity, cursor: nil
        ).items
        guard globalSummaries.map(\.id) == [globalConversation.id], !globalSummaries[0].isUnread else {
            fatalError("A local author's own post must retain scope and remain read")
        }
        let markedGlobal = try await workbench.markConversationRead(
            conversationId: globalConversation.id, observedMessageVersion: globalConversation.messageVersion
        )
        guard markedGlobal.readMessageVersion == markedGlobal.messageVersion else {
            fatalError("native discussion read acknowledgement must use the observed message version")
        }
        var pagedDraft = try await workbench.startReplyDraft(
            conversationId: globalConversation.id, draftId: UUID().uuidString
        )
        var newestPagedReceipt: SubmitReceipt?
        for ordinal in 1...51 {
            pagedDraft = try await workbench.saveDraft(
                draftId: pagedDraft.id,
                expectedRevision: pagedDraft.revision,
                title: pagedDraft.title,
                body: "Paged human comment \(ordinal)"
            )
            newestPagedReceipt = try await workbench.submitAndAct(request: SubmitRequest(
                draftId: pagedDraft.id,
                draftRevision: pagedDraft.revision,
                submissionId: UUID().uuidString,
                contentDigest: "fixture",
                mode: .post, targetRun: nil, choice: nil, refinementId: nil
            ))
            pagedDraft = try await workbench.readDraft(draftId: pagedDraft.id)
        }
        guard let newestPagedReceipt,
              let newestHuman = try await workbench.latestHumanMessage(conversationId: globalConversation.id),
              newestHuman.id == newestPagedReceipt.messageId else {
            fatalError("latest human lookup must retain the newest posted trigger")
        }
        let firstCommentID = session.actionableCommentID
        await session.loadMessages(after: 0)
        guard session.hasNextPage,
              !session.messages.contains(where: { $0.id == newestHuman.id }),
              session.actionableCommentID == firstCommentID else {
            fatalError("refresh must preserve the explicitly selected earlier comment")
        }
        let earlierComment = session.messages[10]
        var staleComment = earlierComment
        staleComment.version += 1
        var providerComment = earlierComment
        providerComment.actor = "codex:fixture"
        providerComment.author = .provider(provider: "codex", model: "fixture")
        guard !session.canAct(on: staleComment), !session.canAct(on: providerComment) else {
            fatalError("row actions must reject stale versions and non-human comments")
        }
        guard session.canStartAgentAction(for: earlierComment) else {
            fatalError("each loaded human row must support an explicit action")
        }
        session.visibleTranscriptMessageID = earlierComment.id
        await session.loadMessages(after: 0)
        guard session.visibleTranscriptMessageID == earlierComment.id else {
            fatalError("refresh must preserve the native transcript reading anchor")
        }
        session.selectComment(messageID: earlierComment.id)
        await session.loadMessages(after: newestHuman.ordinal - 1)
        guard session.selectedComment?.id == earlierComment.id,
              session.selectableComments.contains(where: { $0.id == earlierComment.id }),
              !session.agent.hasActiveRun else {
            fatalError("paging must retain the selected comment without invoking the agent")
        }
        guard !session.canAct(on: earlierComment), session.canAct(on: newestHuman) else {
            fatalError("row actions must reject off-page snapshots and permit the current posted row")
        }
        await session.refreshPostedAnswer(messageID: newestHuman.id)
        guard session.messages.contains(where: { $0.id == newestHuman.id }),
              session.selectedComment?.id == earlierComment.id,
              !session.agent.hasActiveRun else {
            fatalError("revealing a posted answer must preserve the target and never invoke the agent")
        }
        session.selectComment(messageID: newestHuman.id)
        guard session.selectedComment?.id == newestHuman.id else {
            fatalError("any loaded human comment must be selectable")
        }
        let preparingRunID = UUID().uuidString
        let beforeActivePost = try await workbench.readConversation(conversationId: globalConversation.id)
        let runSnapshot = """
        {"run_id":"\(preparingRunID)","conversation_id":"\(globalConversation.id)","specification_id":"\(specification.id)","captured_message_version":\(beforeActivePost.messageVersion),"context_id":"\(UUID().uuidString)","status":"Preparing","requested_model":{"provider":"Codex","model_id":"fixture-no-provider"},"requested_reasoning_effort":"high","effective_model":null,"effective_reasoning_effort":null,"provisional_text":"Test fixture: no provider was launched","error":null,"question_request":null,"capture":{"Ready":{"digest":"fixture-no-provider-capture"}},"action":{"intent":"Answer","trigger_message_id":"\(newestHuman.id)","refinement_proposal_id":null}}
        """
        try runSQLite(
            database: fixture.appendingPathComponent("state/workbench.sqlite").path,
            statement: "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('" + preparingRunID
                + "','" + globalConversation.id + "','" + runSnapshot + "');"
        )
        await session.loadMessages(after: newestHuman.ordinal - 1)
        guard session.messages.last?.id == newestHuman.id,
              session.editableMessage == nil,
              !session.canStartAgentAction(for: newestHuman) else {
            fatalError("agent admission must remove the message edit action")
        }
        session.body = "Comment while a persisted Preparing run is visible"
        try await waitUntil { !session.isSaving }
        guard session.agent.hasActiveRun, session.canSend else {
            fatalError("a retained Preparing run must not disable native comment posting")
        }
        session.postComment()
        try await waitUntil { !session.isPosting }
        let afterActivePost = try await workbench.readConversation(conversationId: globalConversation.id)
        let retainedRuns = try await workbench.listAgentRuns(conversationId: globalConversation.id)
        guard afterActivePost.messageVersion == beforeActivePost.messageVersion + 1,
              retainedRuns.filter({ $0.runId == preparingRunID }).count == 1 else {
            fatalError("posting beside a persisted run must add one comment and start zero provider requests")
        }
        session.body = "Retain this unsent reply"
        try await waitUntil { !session.isSaving }
        // The core admits one workbench per data directory, so reads that follow a restart reuse the open core:
        // they still see only what was persisted.
        let reopened = workbench
        let stored = try await reopened.readDraft(draftId: draft.id)
        guard stored.body == session.body, stored.conversationId == session.saved.conversationId else {
            fatalError("restart must retain the native draft and conversation binding")
        }
        let workspace = ConversationWorkspace(workbench: reopened, changes: changes)
        await workspace.load(specificationID: specification.id)
        guard workspace.sessions[draft.id]?.body == stored.body else {
            fatalError("restart discovery must recover the existing composer identity")
        }
        for _ in 0..<10 {
            let concurrentWorkspace = ConversationWorkspace(workbench: reopened, changes: changes)
            async let initialLoad: Void = concurrentWorkspace.load(specificationID: specification.id)
            let newID = await concurrentWorkspace.newGlobalDiscussion(specificationID: specification.id)
            await initialLoad
            guard let newID,
                  concurrentWorkspace.draftIDs[specification.id]?.contains(newID) == true,
                  concurrentWorkspace.draftIDs[specification.id]?.contains(draft.id) == true else {
                fatalError("concurrent initial listing must retain both existing and newly created chats")
            }
        }
        let snapshot = try await reopened.readDocument(operationId: UUID().uuidString, specificationId: specification.id, relativePath: "README.md")
        guard let discussionID = await workspace.newDiscussion(snapshot: snapshot, range: NSRange(location: 2, length: 6)),
              let discussion = workspace.sessions[discussionID] else {
            fatalError("source selection must create an anchored shared composer")
        }
        await discussion.loadMessages(after: 0)
        guard discussion.anchor?.selectedSource == "Native" else { fatalError("source evidence must use exact selected bytes") }
        discussion.body = "An anchored question"
        try await waitUntil { !discussion.isSaving }
        discussion.postComment()
        try await waitUntil { !discussion.isPosting }
        guard discussion.saved.scope == .inline, discussion.messages.count == 1,
              let inlineConversation = discussion.conversation,
              inlineConversation.scope == .inline else { fatalError("anchored first submit failed") }
        let inlineSummaries = try await workbench.listDiscussions(
            specificationId: specification.id, scope: .inline, after: 0
        )
        guard inlineSummaries.map(\.id) == [inlineConversation.id] else {
            fatalError("inline discussion listing must retain the anchored conversation scope")
        }
        discussion.edit(discussion.messages[0])
        discussion.correctionText = "A corrected anchored question"
        discussion.saveCorrection()
        try await waitUntil { !discussion.isCorrecting }
        guard discussion.messages.first?.version == 2,
              discussion.messages.first?.body == "A corrected anchored question" else {
            fatalError("native correction must refresh the current version")
        }
        let retainedAnchor = try await reopened.readDiscussionAnchor(draftId: discussionID, currentPath: nil)
        guard retainedAnchor?.selectedSource == "Native" else { fatalError("anchored submission lost evidence") }

        let deletionRoot = fixture.appendingPathComponent("deletion-spec")
        try FileManager.default.createDirectory(at: deletionRoot, withIntermediateDirectories: true)
        try Data("# Deletion fixture\n".utf8).write(to: deletionRoot.appendingPathComponent("README.md"))
        let deletionSpecification = try await reopened.openSpecification(path: deletionRoot.path)
        var deletionDraft = try await reopened.startChatDraft(
            specificationId: deletionSpecification.id, draftId: UUID().uuidString
        )
        deletionDraft = try await reopened.saveDraft(
            draftId: deletionDraft.id, expectedRevision: deletionDraft.revision,
            title: "Delete shared discussion", body: "Persisted discussion message"
        )
        let deletionReceipt = try await reopened.submitAndAct(request: SubmitRequest(
            draftId: deletionDraft.id, draftRevision: deletionDraft.revision, submissionId: UUID().uuidString,
            contentDigest: "fixture", mode: .post, targetRun: nil, choice: nil, refinementId: nil
        ))
        var deletionSibling = try await reopened.startReplyDraft(
            conversationId: deletionReceipt.conversationId, draftId: UUID().uuidString
        )
        deletionSibling = try await reopened.saveDraft(
            draftId: deletionSibling.id, expectedRevision: deletionSibling.revision,
            title: deletionSibling.title, body: "Unposted sibling reply"
        )
        var unpostedDeletionDraft = try await reopened.startChatDraft(
            specificationId: deletionSpecification.id, draftId: UUID().uuidString
        )
        unpostedDeletionDraft = try await reopened.saveDraft(
            draftId: unpostedDeletionDraft.id, expectedRevision: unpostedDeletionDraft.revision,
            title: "Unposted discussion", body: "Discard this saved draft"
        )
        var deletionSourceChanges = 0
        var deletedSessionIDs: Set<String> = []
        let deletionWorkspace = ConversationWorkspace(workbench: reopened, changes: changes) { _, _ in
            deletionSourceChanges += 1
        } didDelete: { deletedSession in
            deletedSessionIDs.insert(deletedSession.id)
        }
        await deletionWorkspace.load(specificationID: deletionSpecification.id)
        await deletionWorkspace.loadDiscussionSummaries(specificationID: deletionSpecification.id)
        guard let deletionSession = deletionWorkspace.sessions[deletionDraft.id],
              let siblingSession = deletionWorkspace.sessions[deletionSibling.id],
              let unpostedSession = deletionWorkspace.sessions[unpostedDeletionDraft.id],
              deletionWorkspace.summary(for: deletionReceipt.conversationId) != nil else {
            fatalError("deletion fixture must load every draft sharing the persisted discussion")
        }
        deletionSession.beginClosing()
        siblingSession.beginClosing()
        guard await deletionSession.prepareToClose(), await siblingSession.prepareToClose() else {
            fatalError("deletion must drain every loaded discussion session before confirmation")
        }
        let discussionPreview = try await reopened.previewDiscussionDeletion(conversationId: deletionReceipt.conversationId)
        try await deletionWorkspace.deleteConfirmedDiscussion(of: deletionSession, preview: discussionPreview)
        guard deletionWorkspace.sessions[deletionDraft.id] == nil,
              deletionWorkspace.sessions[deletionSibling.id] == nil,
              deletionWorkspace.draftIDs[deletionSpecification.id]?.contains(deletionDraft.id) != true,
              deletionWorkspace.draftIDs[deletionSpecification.id]?.contains(deletionSibling.id) != true,
              deletionWorkspace.summary(for: deletionReceipt.conversationId) == nil,
              deletedSessionIDs == [deletionDraft.id, deletionSibling.id],
              (try? await reopened.readDraft(draftId: deletionDraft.id)) == nil else {
            fatalError("confirmed discussion deletion must remove every loaded sibling and retained workspace selection")
        }
        unpostedSession.beginClosing()
        guard await unpostedSession.prepareToClose() else {
            fatalError("unposted deletion must drain its native draft before confirmation")
        }
        let draftPreview = try await reopened.previewDraftDeletion(draftId: unpostedDeletionDraft.id)
        try await deletionWorkspace.deleteConfirmedDraft(of: unpostedSession, preview: draftPreview)
        guard deletionWorkspace.sessions[unpostedDeletionDraft.id] == nil,
              deletionWorkspace.draftIDs[deletionSpecification.id]?.contains(unpostedDeletionDraft.id) != true,
              deletedSessionIDs.contains(unpostedDeletionDraft.id),
              (try? await reopened.readDraft(draftId: unpostedDeletionDraft.id)) == nil else {
            fatalError("confirmed draft deletion must remove its native workspace session")
        }
        session.body = "Last keystroke immediately before quit"
        guard deletionSourceChanges == 0 else {
            fatalError("discussion and draft deletion must not announce a source change")
        }
        guard await session.prepareToClose() else { fatalError("termination must await unsaved input") }
        let afterClose = try await reopened.readDraft(draftId: draft.id)
        guard afterClose.body == session.body else { fatalError("immediate termination must retain the last edit") }

        let modelState = fixture.appendingPathComponent("model-state")
        let model = WorkbenchViewModel(arguments: ["conversation-session-driver", "--data-directory", modelState.path])
        await model.start()
        await model.openSpecification(path: fixture.appendingPathComponent("spec").path)
        guard let modelSpecification = model.selectedSpecification else {
            fatalError("view model did not select the opened specification")
        }
        model.selectDocument(path: "README.md")
        try await waitUntil { model.documentSnapshot != nil && model.conversations != nil && !model.isLoadingDocument }
        try await model.openMessageReference(specificationID: modelSpecification.id, reference: "other.md:1")
        try await waitUntil { !model.isLoadingDocument }
        guard model.selectedDocumentPath == "other.md", model.readerMode == .source,
              let referenceSnapshot = model.documentSnapshot, let reveal = model.sourceReveal,
              reveal.revision == referenceSnapshot.revision,
              reveal.range(in: referenceSnapshot.source) == NSRange(location: 0, length: referenceSnapshot.source.utf16.count) else {
            fatalError("message citation must select its spec document and reveal its exact line")
        }
        let firstRevealID = reveal.id
        try await model.openMessageReference(specificationID: modelSpecification.id, reference: "other.md:1")
        guard model.sourceReveal?.id != firstRevealID else { fatalError("repeated citation clicks must reveal again") }
        try Data("# Changed\nNew cited line\n".utf8).write(to: fixture.appendingPathComponent("spec/other.md"))
        try await model.openMessageReference(specificationID: modelSpecification.id, reference: "other.md:2")
        try await waitUntil { !model.isLoadingDocument }
        guard let currentSnapshot = model.documentSnapshot, let currentReveal = model.sourceReveal,
              let currentRange = currentReveal.range(in: currentSnapshot.source),
              currentReveal.revision == currentSnapshot.revision,
              (currentSnapshot.source as NSString).substring(with: currentRange) == "New cited line\n" else {
            fatalError("clicking a citation must refresh stale displayed bytes before revealing its line")
        }
        try Data("# Another document\n".utf8).write(to: fixture.appendingPathComponent("spec/other.md"))
        let editorFile = URL(fileURLWithPath: "/tmp/space & question?.swift")
        let vscode = try ExternalEditor.destination(fileURL: editorFile, line: 23, bundleID: "com.microsoft.VSCode")
        let idea = try ExternalEditor.destination(fileURL: editorFile, line: 23, bundleID: "com.jetbrains.intellij")
        guard vscode.scheme == "vscode", vscode.host == "file", vscode.path == editorFile.path + ":23",
              let query = URLComponents(url: idea, resolvingAgainstBaseURL: false)?.queryItems,
              query == [URLQueryItem(name: "file", value: editorFile.path), URLQueryItem(name: "line", value: "23")],
              try ExternalEditor.destination(fileURL: editorFile, line: 23, bundleID: "com.apple.TextEdit") == editorFile else {
            fatalError("editor destinations must preserve literal path punctuation and requested lines")
        }
        print("NATIVE_MESSAGE_REFERENCE_NAVIGATION=PASS")
        model.selectDocument(path: "README.md")
        model.setReaderMode(.read)
        model.sourceReveal = nil
        try await waitUntil { !model.isLoadingDocument }
        guard let renderedSnapshot = model.documentSnapshot,
              renderedSnapshot.sourceSpans.count > 1 else {
            fatalError("native reader fixture must expose at least two source spans")
        }
        let lastIndex = renderedSnapshot.sourceSpans.count - 1
        let lastSpan = renderedSnapshot.sourceSpans[lastIndex]
        let blockSelection = RenderedSelection(
            startSpan: 0, startOffset: 0,
            endSpan: UInt32(lastIndex),
            endOffset: UInt64(lastSpan.text.utf16.count)
        )
        let modelGeneration = model.documentGeneration
        model.startRenderedDiscussion(snapshot: renderedSnapshot, selection: blockSelection,
                                      geometry: nil, generation: modelGeneration)
        guard model.isStartingInlineDiscussion else {
            fatalError("rendered block discussion must admit immediately")
        }
        model.startRenderedDiscussion(snapshot: renderedSnapshot, selection: blockSelection,
                                      geometry: nil, generation: modelGeneration)
        try await waitUntil { !model.isStartingInlineDiscussion }
        guard let modelConversations = model.conversations,
              modelConversations.sessions.count == 1,
              let blockDraft = modelConversations.sessions.values.first,
              blockDraft.saved.scope == .inline,
              blockDraft.saved.conversationId == nil,
              blockDraft.anchor != nil,
              model.focusedDiscussion?.id == blockDraft.id else {
            fatalError("one multi-span rendered selection must create one focused inline draft")
        }
        // The core admits one workbench per data directory, so persisted state is read through the model's own core.
        guard let reopenedModel = model.workbench else { fatalError("view model has no workbench") }
        let noStoredConversation = try await reopenedModel.listDiscussions(
            specificationId: modelSpecification.id, scope: .inline, after: 0
        )
        let noStoredDraft = try await reopenedModel.listDrafts(specificationId: modelSpecification.id, afterId: "")
        guard noStoredConversation.isEmpty, noStoredDraft.isEmpty, !blockDraft.agent.hasActiveRun else {
            fatalError("inline draft creation must not persist a draft, conversation or launch an agent")
        }
        model.selectDocument(path: "other.md")
        try await waitUntil { !model.isLoadingDocument }
        model.isChatVisible = true
        modelConversations.selectDiscussion(specificationID: modelSpecification.id, draftID: blockDraft.id)
        await model.openInlineDiscussion(blockDraft)
        try await waitUntil { !model.isLoadingDocument }
        guard !model.isChatVisible, model.readerMode == .read,
              model.selectedDocumentPath == "README.md",
              model.focusedDiscussion?.id == blockDraft.id,
              modelConversations.sessions.count == 1 else {
            fatalError("discussion navigation must close the browser and reveal the same thread at its source")
        }

        let firstReveal = model.discussionRevealID
        await model.openInlineDiscussion(blockDraft)
        guard model.discussionRevealID != nil, model.discussionRevealID != firstReveal else {
            fatalError("reopening the same discussion must issue a new source reveal")
        }
        blockDraft.body = "Notify this discussion"
        try await waitUntil { !blockDraft.isSaving }
        blockDraft.postComment()
        try await waitUntil { !blockDraft.isPosting }
        guard let notificationConversation = blockDraft.conversation else { fatalError("notification discussion was not posted") }
        var notificationRun = AgentRun(runId: UUID().uuidString, conversationId: notificationConversation.id,
            specificationId: modelSpecification.id, capturedMessageVersion: notificationConversation.messageVersion,
            contextId: UUID().uuidString, status: .running, requestedModel: .codex("fixture"), requestedReasoningEffort: "high",
            effectiveModel: nil, effectiveReasoningEffort: nil, provisionalText: "", error: nil,
            questionRequest: nil, capture: .pending)
        let answerOutcome = AgentActionOutcome(action: AgentAction(intent: .answer,
            triggerMessageId: "fixture", triggerMessageVersion: notificationConversation.messageVersion), proposal: nil)
        modelConversations.recordCompletion(notificationRun, outcome: answerOutcome, session: blockDraft)
        guard modelConversations.notifications.isEmpty else { fatalError("an active run must not notify") }
        notificationRun.status = .completed
        modelConversations.recordCompletion(notificationRun, outcome: answerOutcome, session: blockDraft)
        modelConversations.recordCompletion(notificationRun, outcome: answerOutcome, session: blockDraft)
        guard modelConversations.notifications.count == 1, modelConversations.unreadNotificationCount == 1,
              let notification = modelConversations.notifications.first else { fatalError("completion must notify exactly once") }
        let otherSpec = fixture.appendingPathComponent("notification-other-spec")
        try FileManager.default.createDirectory(at: otherSpec, withIntermediateDirectories: true)
        try Data("# Other specification\n".utf8).write(to: otherSpec.appendingPathComponent("README.md"))
        await model.openSpecification(path: otherSpec.path)
        try await waitUntil { !model.isLoadingDocuments && !model.isLoadingDocument }
        var presentedDiscussionBrowser = false
        let browserObservation = model.$isChatVisible.sink { visible in
            if visible { presentedDiscussionBrowser = true }
        }
        await model.openNotification(notification)
        browserObservation.cancel()
        guard !presentedDiscussionBrowser else {
            fatalError("attached notification must never present the discussion browser during navigation")
        }
        try await waitUntil { !model.isLoadingDocument }
        guard model.selectedSpecification?.id == modelSpecification.id,
              model.selectedDocumentPath == "README.md", model.focusedDiscussion?.id == blockDraft.id,
              !model.isChatVisible, modelConversations.unreadNotificationCount == 0,
              modelConversations.notifications.isEmpty else {
            fatalError("notification must navigate across specifications and clear the opened discussion")
        }
        notificationRun.runId = UUID().uuidString
        let suggestion = ProposalSummary(ordinal: 1, proposalId: UUID().uuidString, predecessorId: nil,
            conversationId: notificationConversation.id, specificationId: modelSpecification.id,
            origin: .localRun(runId: notificationRun.runId), rationale: "Fixture", groupDigest: "fixture", baseRevision: "fixture",
            affectedPaths: ["README.md"], status: .pending, operationStatus: nil, diagnostic: nil, afterMessageId: nil,
            placementMessageId: notificationRun.runId, isOutstanding: true)
        let editOutcome = AgentActionOutcome(action: AgentAction(intent: .requestEdit,
            triggerMessageId: "fixture", triggerMessageVersion: notificationConversation.messageVersion), proposal: suggestion)
        modelConversations.recordCompletion(notificationRun, outcome: editOutcome, session: blockDraft)
        guard modelConversations.unreadNotificationCount == 1,
              modelConversations.notifications.first?.detail == "Solution ready to review" else {
            fatalError("a later proposal must create a separately unread result")
        }
        blockDraft.editorAppeared()
        blockDraft.editorAppeared()
        guard modelConversations.notifications.isEmpty else { fatalError("opening a chat must clear its notifications") }
        notificationRun.runId = UUID().uuidString
        modelConversations.recordCompletion(notificationRun, outcome: answerOutcome, session: blockDraft)
        blockDraft.editorDisappeared()
        notificationRun.runId = UUID().uuidString
        modelConversations.recordCompletion(notificationRun, outcome: answerOutcome, session: blockDraft)
        guard modelConversations.notifications.isEmpty else { fatalError("any remaining editor must suppress notifications") }
        blockDraft.editorDisappeared()
        modelConversations.recordCompletion(notificationRun, outcome: answerOutcome, session: blockDraft)
        guard modelConversations.notifications.isEmpty else { fatalError("a seen completion must not reappear after closing") }
        notificationRun.runId = UUID().uuidString
        modelConversations.recordCompletion(notificationRun, outcome: answerOutcome, session: blockDraft)
        notificationRun.runId = UUID().uuidString
        modelConversations.recordCompletion(notificationRun, outcome: editOutcome, session: blockDraft)
        guard modelConversations.notifications.count == 2 else { fatalError("closed chats must notify for new completions") }
        modelConversations.clearAllNotifications()
        modelConversations.recordCompletion(notificationRun, outcome: editOutcome, session: blockDraft)
        guard modelConversations.notifications.isEmpty, modelConversations.unreadNotificationCount == 0 else {
            fatalError("clear all must remove every entry without allowing duplicate delivery")
        }
        print("AGENT_NOTIFICATION_INBOX=PASS REPEATED_DISCUSSION_REVEAL=PASS CROSS_SPEC_NOTIFICATION_NAVIGATION=PASS")

        let staleState = fixture.appendingPathComponent("stale-model-state")
        let staleModel = WorkbenchViewModel(arguments: ["conversation-session-driver", "--data-directory", staleState.path])
        await staleModel.start()
        await staleModel.openSpecification(path: fixture.appendingPathComponent("spec").path)
        staleModel.selectDocument(path: "README.md")
        try await waitUntil { staleModel.documentSnapshot != nil && !staleModel.isLoadingDocument }
        guard let staleSnapshot = staleModel.documentSnapshot else { fatalError("stale fixture did not load") }
        let staleGeneration = staleModel.documentGeneration
        staleModel.startRenderedDiscussion(snapshot: staleSnapshot, selection: blockSelection,
                                           geometry: nil, generation: staleGeneration)
        staleModel.select(nil)
        try await waitUntil { !staleModel.isStartingInlineDiscussion }
        guard staleModel.conversations?.sessions.isEmpty != false else {
            fatalError("a stale rendered selection must not create or focus an inline draft")
        }
        print("EMPTY_DRAFT_LIFECYCLE=PASS INLINE_DISCUSSION_NAVIGATION=PASS NATIVE_CHAT_AUTOSAVE_SUBMIT_RESTART=PASS IMMEDIATE_CLOSE_FLUSH=PASS CONCURRENT_CHAT_LIST=PASS SOURCE_DISCUSSION=PASS CORRECTION_HISTORY=PASS DISCUSSION_DELETION=PASS RENDERED_BLOCK_DISCUSSION=PASS STALE_RENDERED_SELECTION=PASS")
    }

    /// Both blocking and background dialogs use durable request liveness, not the run's singular question field.
    @MainActor
    private static func checkQuestionLiveness(workbench: Workbench) {
        let question = AgentQuestion(id: "choice", header: "Delivery", question: "Which delivery?",
            options: [AgentQuestionOption(label: "First", description: "First option"),
                      AgentQuestionOption(label: "Second", description: "Second option")],
            isSecret: false, isOther: true)
        for blocking in [true, false] {
            let request = AgentQuestionRequest(requestId: UUID().uuidString,
                questions: [question], isBlocking: blocking, isAsyncMessage: false)
            var run = AgentRun(runId: UUID().uuidString, conversationId: "fixture",
                specificationId: "fixture", capturedMessageVersion: 1, contextId: "fixture",
                status: blocking ? .waitingForAnswers : .running, requestedModel: .codex("fixture"),
                requestedReasoningEffort: "high", effectiveModel: nil, effectiveReasoningEffort: nil,
                provisionalText: "", error: nil, questionRequest: nil, capture: .pending)
            var draft = AgentQuestionDraft(runId: run.runId, request: request, revision: 0,
                answers: [AgentAnswer(questionId: question.id, answers: ["Second"])],
                submitted: false, isLive: true, delivery: nil, answerMessageId: nil)
            let session = AgentQuestionSession(workbench: workbench, draft: draft, run: run)
            guard session.canEdit, session.canSubmit, session.showsQuestionForm,
                  session.values[question.id] == ["Second"],
                  session.saved.request.questions[0].options == question.options else {
                fatalError("live blocking and nonblocking RPC option dialogs must preserve choices and allow submission")
            }
            draft.isLive = false
            session.refresh(draft: draft, run: run)
            guard !session.canEdit, !session.canSubmit, !session.showsQuestionForm, session.values[question.id] == ["Second"] else {
                fatalError("resolved provider requests must retain answers without remaining editable")
            }
            draft.isLive = true
            draft.submitted = true
            draft.delivery = .queued
            session.refresh(draft: draft, run: run)
            guard !session.showsQuestionForm else { fatalError("submitted answers must immediately hide the form") }
            draft.submitted = false
            draft.delivery = nil
            for status: AgentRunStatus in [.completed, .stopped, .failed, .interrupted] {
                run.status = .running
                session.refresh(draft: draft, run: run)
                guard session.showsQuestionForm else { fatalError("pending live questions must remain visible") }
                run.status = status
                session.update(run: run)
                guard !session.canEdit, !session.canSubmit, !session.showsQuestionForm else {
                    fatalError("every terminal state must hide blocking and nonblocking question forms")
                }
            }
            if !blocking {
                draft.request.isAsyncMessage = true
                draft.isLive = false
                let asyncSession = AgentQuestionSession(workbench: workbench, draft: draft, run: run)
                guard asyncSession.canEdit, asyncSession.canSubmit, asyncSession.postsWithoutAgent, !asyncSession.showsQuestionForm else {
                    fatalError("terminal async message questions must allow posting answers without restarting the agent")
                }
                draft.submitted = true
                draft.delivery = .posted
                draft.answerMessageId = "posted-answer"
                asyncSession.refresh(draft: draft, run: run)
                guard !asyncSession.canEdit, !asyncSession.canSubmit,
                      asyncSession.deliveryLabel == "Answers posted · use Ask agent on the comment to continue" else {
                    fatalError("posted async answers must display their posted status and prevent repeat submission")
                }
            }
        }
        let questions = [question, AgentQuestion(id: "custom", header: "Details", question: "Details?",
            options: [], isSecret: false, isOther: true)]
        let request = AgentQuestionRequest(requestId: UUID().uuidString,
            questions: questions, isBlocking: true, isAsyncMessage: false)
        let run = AgentRun(runId: UUID().uuidString, conversationId: "fixture", specificationId: "fixture",
            capturedMessageVersion: 1, contextId: "fixture", status: .waitingForAnswers,
            requestedModel: .codex("fixture"), requestedReasoningEffort: "high", effectiveModel: nil,
            effectiveReasoningEffort: nil, provisionalText: "", error: nil, questionRequest: nil, capture: .pending)
        let draft = AgentQuestionDraft(runId: run.runId, request: request, revision: 0,
            answers: [], submitted: false, isLive: true, delivery: nil, answerMessageId: nil)
        let pager = AgentQuestionSession(workbench: workbench, draft: draft, run: run)
        pager.previousQuestion()
        pager.advanceAnsweredQuestion()
        guard pager.questionIndex == 0 else { fatalError("empty answers must not advance") }
        pager.selectOption(questionID: "choice", text: "Second")
        pager.advanceAnsweredQuestion()
        guard pager.questionIndex == 1, !pager.canSubmit else { fatalError("option selection must advance without submitting") }
        pager.setAnswer(questionID: "custom", text: "My details")
        pager.advanceAnsweredQuestion()
        pager.nextQuestion()
        guard pager.questionIndex == 1, pager.canSubmit, !pager.saved.submitted else {
            fatalError("the last answer must remain available for explicit submission")
        }
        pager.previousQuestion()
        guard pager.questionIndex == 0, pager.values["choice"] == ["Second"],
              pager.values["custom"] == ["My details"] else { fatalError("navigation must retain all answers") }
        pager.setAnswer(questionID: "choice", text: "  ")
        pager.advanceAnsweredQuestion()
        guard pager.questionIndex == 0 else { fatalError("whitespace must not advance") }
        print("SYNC_ASYNC_QUESTION_LIVENESS=PASS QUESTION_NAVIGATION=PASS QUESTION_FORM_LIFECYCLE=PASS")
    }

    /// A mounted form must grow for ordinary wrapped text and bound an unusually long prompt.
    @MainActor
    private static func checkQuestionLayout(workbench: Workbench) {
        func form(for text: String, width: CGFloat) -> some View {
            let question = AgentQuestion(id: "layout", header: "Review", question: text,
                options: [AgentQuestionOption(label: "Continue", description: "Keep the current approach."),
                          AgentQuestionOption(label: "Revise", description: "Change the proposed behavior before proceeding.")],
                isSecret: false, isOther: true)
            let request = AgentQuestionRequest(requestId: UUID().uuidString,
                questions: [question], isBlocking: true, isAsyncMessage: false)
            let run = AgentRun(runId: UUID().uuidString, conversationId: "layout",
                specificationId: "layout", capturedMessageVersion: 1, contextId: "layout",
                status: .waitingForAnswers, requestedModel: .codex("fixture"), requestedReasoningEffort: "high",
                effectiveModel: nil, effectiveReasoningEffort: nil, provisionalText: "", error: nil,
                questionRequest: nil, capture: .pending)
            let draft = AgentQuestionDraft(runId: run.runId, request: request, revision: 0,
                answers: [], submitted: false, isLive: true, delivery: nil, answerMessageId: nil)
            let session = AgentQuestionSession(workbench: workbench, draft: draft, run: run)
            return AgentQuestionForm(session: session, stop: {})
                .frame(width: width).frame(maxHeight: 470)
        }
        func height(for text: String) -> CGFloat {
            let host = NSHostingView(rootView: form(for: text, width: 360))
            host.layoutSubtreeIfNeeded()
            return host.fittingSize.height
        }

        let short = height(for: "Should we continue with this design?")
        let wrapped = height(for: String(repeating: "Check the complete requirement and its effect on the current design. ", count: 4))
        let longText = String(repeating: "Check the complete requirement and its effect on the current design. ", count: 40)
        let longHeight = height(for: longText)
        guard wrapped > short + 20, longHeight <= 470, longHeight > wrapped else {
            fatalError("question form must expand for wrapped text and bound long content: \(short), \(wrapped), \(longHeight)")
        }
        print("QUESTION_LAYOUT=PASS short=\(short) wrapped=\(wrapped) long=\(longHeight)")
    }

    /// Verifies that vertical message wheels reach native scrolling while horizontal/document wheels stay in WebKit.
    @MainActor
    private static func checkMessageScrollRouting() {
        let scroll = ScrollEventProbe(frame: NSRect(x: 0, y: 0, width: 400, height: 200))
        let host = InlineReaderHost(webView: WKWebView())
        host.frame = NSRect(x: 0, y: 0, width: 400, height: 1200)
        scroll.documentView = host
        host.verticalScrollOwner = .enclosingScrollView
        guard let cgVertical = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2,
                                       wheel1: -80, wheel2: 0, wheel3: 0),
              let vertical = NSEvent(cgEvent: cgVertical),
              let cgHorizontal = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2,
                                         wheel1: 0, wheel2: -80, wheel3: 0),
              let horizontal = NSEvent(cgEvent: cgHorizontal) else { fatalError("cannot create native scroll fixture events") }
        host.scrollWheel(with: vertical)
        guard scroll.events == 1 else { fatalError("vertical message scrolling must reach the enclosing native transcript") }
        host.scrollWheel(with: horizontal)
        guard scroll.events == 1 else { fatalError("horizontal message scrolling must stay in WebKit") }
        host.verticalScrollOwner = .webContent
        host.scrollWheel(with: vertical)
        guard scroll.events == 1 else { fatalError("full documents must retain their own scrolling") }
        print("NATIVE_MESSAGE_SCROLL_ROUTING=PASS")
    }

    /// Records the actual responder chosen for a message wheel without needing a visible window.
    @MainActor
    private final class ScrollEventProbe: NSScrollView {
        var events = 0
        override func scrollWheel(with event: NSEvent) { events += 1 }
    }

    /// An initially offscreen native card must measure and request reveal exactly once.
    @MainActor
    private static func checkOpeningDiscussionReveal(session: ConversationSession) async {
        let window = NSWindow(contentRect: NSRect(x: 100, y: 100, width: 900, height: 600),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        let host = InlineReaderHost(webView: WKWebView())
        window.contentView = host
        window.orderFront(nil)
        defer { window.close() }
        host.layoutSubtreeIfNeeded()
        var heights: [CGFloat] = []
        host.discussionOverlay.revealOpeningCard = { heights.append($0) }
        let placement = RenderedDiscussionPlacement(documentX: 80, documentY: 40, width: 700,
            height: 1400, viewportWidth: 900, scrollX: 0, scrollY: 0)
        host.discussionOverlay.update(session: session, placement: placement, generation: 1,
            dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
        host.layoutSubtreeIfNeeded()
        for _ in 0..<20 {
            if !heights.isEmpty { break }
            try? await Task.sleep(for: .milliseconds(100))
        }
        guard heights.count == 1, let height = heights.first, height > 0 else {
            fatalError("an offscreen comment card must report its measured opening height")
        }
        host.discussionOverlay.update(session: session, placement: placement, generation: 1,
            dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
        host.layoutSubtreeIfNeeded()
        try? await Task.sleep(for: .milliseconds(100))
        guard heights.count == 1 else { fatalError("ordinary updates must not repeat opening reveal") }
        print("NATIVE_OFFSCREEN_COMMENT_REVEAL=PASS")
    }

    /// Exercises source-attached overlay placement without document reflow.
    @MainActor
    private static func checkDiscussionOverlay(session: ConversationSession) {
        _ = NSApplication.shared
        let close = NativeCloseButton.CloseControl()
        let nativeSize = close.button.frame.size
        close.frame = NSRect(x: 0, y: 0, width: 80, height: 40)
        close.needsLayout = true
        close.layoutSubtreeIfNeeded()
        var dismissed = false
        close.action = { dismissed = true }
        close.button.performClick(nil)
        guard close.button.frame.size == nativeSize, dismissed else {
            fatalError("the AppKit close control must keep its native size and invoke panel dismissal")
        }
        let host = InlineReaderHost(webView: WKWebView())
        host.frame = NSRect(x: 0, y: 0, width: 900, height: 900)
        host.layoutSubtreeIfNeeded()
        let readerFrame = host.webView.frame
        let overlay = host.discussionOverlay
        func update(_ placement: RenderedDiscussionPlacement?, session: ConversationSession?) {
            overlay.update(session: session, placement: placement, generation: 1,
                           dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
            overlay.layoutSubtreeIfNeeded()
        }
        update(RenderedDiscussionPlacement(
            documentX: 90, documentY: 90, width: 450, height: 90, viewportWidth: 900,
            scrollX: 0, scrollY: 0
        ), session: session)
        guard let card = overlay.subviews.first, card.frame.minY == 188,
              host.webView.frame == readerFrame else {
            fatalError("discussion must overlay below its block without reserving document space")
        }
        guard card.frame.minX == 90, card.frame.width == 420 else {
            fatalError("discussion must align left and stop near two-thirds of a wide source block")
        }
        update(RenderedDiscussionPlacement(
            documentX: 90, documentY: 90, width: 450, height: 90, viewportWidth: 900,
            scrollX: 0, scrollY: 108
        ), session: session)
        guard card.frame.minY == 80 else {
            fatalError("renderer measurements must move the existing card to the actual scroll position")
        }
        update(RenderedDiscussionPlacement(
            documentX: 90, documentY: 720, width: 450, height: 90, viewportWidth: 900,
            scrollX: 0, scrollY: 0
        ), session: session)
        guard card.frame.minY == 818, host.webView.frame == readerFrame else {
            fatalError("a low anchor must not relocate the card above or beside its source")
        }
        update(nil, session: session)
        guard card.isHidden else { fatalError("missing source geometry must not leave a floating card") }
        update(RenderedDiscussionPlacement(
            documentX: 90, documentY: 90, width: 450, height: 90, viewportWidth: 900,
            scrollX: 0, scrollY: 0
        ), session: session)
        host.frame.size = NSSize(width: 500, height: 650)
        host.layoutSubtreeIfNeeded()
        update(RenderedDiscussionPlacement(
            documentX: 50, documentY: 65, width: 250, height: 65, viewportWidth: 500,
            scrollX: 0, scrollY: 0
        ), session: session)
        guard card.frame.minX == 50, card.frame.minY == 138, card.frame.width == 250 else {
            fatalError("resized discussion must preserve source alignment")
        }
        host.frame.size.width = 900
        host.layoutSubtreeIfNeeded()
        update(RenderedDiscussionPlacement(
            documentX: 50, documentY: 65, width: 450, height: 65, viewportWidth: 900,
            scrollX: 0, scrollY: 0
        ), session: session)
        guard let grip = overlay.subviews.last, grip !== card else {
            fatalError("discussion must expose a native width adjustment grip")
        }
        for _ in 0..<8 { _ = grip.accessibilityPerformIncrement() }
        let requestedWidth = card.frame.width
        guard requestedWidth > 450, card.frame.minX == 50, card.frame.minY == 138 else {
            fatalError("width adjustment must widen beyond the source without moving its anchor")
        }
        host.frame.size.width = 500
        host.layoutSubtreeIfNeeded()
        guard card.frame.maxX <= overlay.bounds.maxX - 8 else {
            fatalError("discussion width must fit the available reader viewport")
        }
        host.frame.size.width = 900
        host.layoutSubtreeIfNeeded()
        guard card.frame.width == requestedWidth else {
            fatalError("a temporary narrow viewport must preserve the requested discussion width")
        }
        update(nil, session: nil)
        guard overlay.subviews.isEmpty, host.webView.frame == host.bounds else {
            fatalError("closing the overlay must remove it without changing the document frame")
        }
        let transcript = ConversationTranscriptScrollView(position: ConversationTranscriptPosition())
        transcript.frame = NSRect(x: 40, y: 40, width: 240, height: 120)
        overlay.addSubview(transcript)
        overlay.transcriptScrollView = transcript
        guard overlay.transcriptScrollTarget(at: NSPoint(x: 80, y: 80), from: transcript) === transcript,
              overlay.transcriptScrollTarget(at: NSPoint(x: 400, y: 80), from: transcript) == nil else {
            fatalError("discussion wheel routing must not capture proposal content outside the transcript")
        }
        transcript.removeFromSuperview()
        print("NATIVE_DISCUSSION_OVERLAY=PASS")
    }

    @MainActor
    private static func checkEmptyDraftLifecycle(workbench: Workbench, changes: WorkbenchChanges, specificationID: String) async throws {
        // The core admits one workbench per data directory, so durable state is read back through the same core.
        let workspace = ConversationWorkspace(workbench: workbench, changes: changes)
        let snapshot = try await workbench.readDocument(operationId: UUID().uuidString, specificationId: specificationID, relativePath: "README.md")
        guard let globalID = await workspace.newGlobalDiscussion(specificationID: specificationID),
              let inlineID = await workspace.newDiscussion(snapshot: snapshot, range: NSRange(location: 2, length: 6)),
              let global = workspace.sessions[globalID], let inline = workspace.sessions[inlineID] else {
            fatalError("empty draft fixture must open both composer scopes")
        }
        await inline.loadAnchor()
        guard inline.anchor?.selectedSource == "Native" else { fatalError("empty inline composer lost its selection") }
        for session in [global, inline] {
            session.title = "Title without a comment"
            session.body = " \n\t"
            try await waitUntil { !session.isSaving }
            let beforeTyping = try await workbench.listDrafts(specificationId: specificationID, afterId: "")
            guard beforeTyping.isEmpty, !session.hasUnsavedInput, session.failure == nil else {
                fatalError("opening, title changes and whitespace must leave drafts unpersisted")
            }
            session.body = "Retain a meaningful draft"
            try await waitUntil { !session.isSaving }
            let saved = try await workbench.readDraft(draftId: session.id)
            guard saved.body == session.body else { fatalError("nonempty autosave must survive restart") }
            session.body = " \n\t"
            try await waitUntil { !session.isSaving }
            let cleared = try await workbench.listDrafts(specificationId: specificationID, afterId: "")
            guard cleared.isEmpty, !session.hasUnsavedInput, session.failure == nil else {
                fatalError("clearing a saved draft must remove it from durable state")
            }
            session.body = "Typing again in the same composer"
            try await waitUntil { !session.isSaving }
            if session.saved.scope == .inline {
                await session.loadAnchor()
                guard session.anchor?.selectedSource == "Native" else { fatalError("clear/retype lost the inline anchor") }
            }
            session.body = ""
            guard await session.prepareToClose() else { fatalError("close must flush a just-cleared draft") }
            let afterClose = try await workbench.listDrafts(specificationId: specificationID, afterId: "")
            guard afterClose.isEmpty else { fatalError("immediate close resurrected cleared draft content") }
        }
        for clearSavedText in [false, true] {
            guard let id = await workspace.newDiscussion(snapshot: snapshot, range: NSRange(location: 2, length: 6)),
                  let session = workspace.sessions[id] else { fatalError("missing abandoned draft") }
            session.editorAppeared()
            session.editorAppeared()
            if clearSavedText {
                session.body = "Temporary comment"
                try await waitUntil { !session.isSaving }
                session.body = ""
            }
            session.editorDisappeared()
            await workspace.discardEmptyDraft(session)
            guard workspace.sessions[id] === session else {
                fatalError("another visible editor must retain the shared composer")
            }
            session.editorDisappeared()
            try await waitUntil { workspace.sessions[id] == nil }
            guard !(workspace.draftIDs[specificationID] ?? []).contains(id),
                  (try? await workbench.readDraft(draftId: id)) == nil else {
                fatalError("closing an empty composer must remove its workspace and core identity")
            }
        }
        guard let disposableID = await workspace.newGlobalDiscussion(specificationID: specificationID),
              let disposable = workspace.sessions[disposableID] else {
            fatalError("empty deletion fixture must open a composer")
        }
        disposable.beginClosing()
        guard await disposable.prepareToClose() else { fatalError("empty composer could not close") }
        let preview = try await workbench.previewDraftDeletion(draftId: disposableID)
        try await workspace.deleteConfirmedDraft(of: disposable, preview: preview)
        guard workspace.sessions[disposableID] == nil,
              (try? await workbench.readDraft(draftId: disposableID)) == nil else {
            fatalError("explicitly deleting an empty composer must remove its live identity")
        }
    }

    /// Refreshes verified source without removing the previous snapshot, then checks navigation cancellation.
    @MainActor
    private static func checkDocumentRefresh() async throws {
        let fixture = FileManager.default.temporaryDirectory.appendingPathComponent("peer-reader-refresh-\(UUID().uuidString)")
        let spec = fixture.appendingPathComponent("spec")
        try FileManager.default.createDirectory(at: spec, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: fixture) }
        let document = spec.appendingPathComponent("README.md")
        try Data("# Original\n\nReading passage.\n".utf8).write(to: document)
        try Data("# Other document\n".utf8).write(to: spec.appendingPathComponent("other.md"))
        let model = WorkbenchViewModel(arguments: ["refresh-driver", "--data-directory", fixture.appendingPathComponent("state").path])
        await model.start()
        await model.openSpecification(path: spec.path)
        model.selectDocument(path: "README.md")
        try await waitUntil { model.documentSnapshot != nil && !model.isLoadingDocument }
        guard let snapshot = model.documentSnapshot, let specification = model.selectedSpecification else {
            fatalError("missing refresh snapshot")
        }
        let generation = model.documentGeneration
        try Data("# Updated\n\nReading passage.\n".utf8).write(to: document)
        model.reloadAcceptedSource(specificationID: specification.id, relativePaths: ["README.md"])
        guard model.isLoadingDocument, model.documentSnapshot?.revision == snapshot.revision,
              model.documentGeneration == generation else {
            fatalError("refresh must retain the displayed snapshot and renderer generation while reading saved bytes")
        }
        try await waitUntil { !model.isLoadingDocument }
        guard model.documentSnapshot?.source.contains("Updated") == true, model.documentGeneration > generation else {
            fatalError("refresh did not adopt the verified saved revision")
        }
        model.reloadAcceptedSource(specificationID: specification.id, relativePaths: ["README.md"])
        model.selectDocument(path: "other.md")
        try await waitUntil { !model.isLoadingDocument }
        guard model.documentSnapshot?.relativePath == "other.md", model.documentFailure == nil else {
            fatalError("cancelled refresh replaced the newly selected document")
        }
        model.selectDocument(path: "README.md")
        try await waitUntil { !model.isLoadingDocument }
        try Data([0xff]).write(to: document)
        model.reloadOpenDocument()
        try await waitUntil { !model.isLoadingDocument }
        guard model.documentFailure != nil else { fatalError("refresh failure must remain visible") }
        print("NATIVE_DOCUMENT_REFRESH=PASS RETAINED_SNAPSHOT=PASS NAVIGATION_CANCELLATION=PASS FAILURE=PASS")
    }

    @MainActor
    private static func waitUntil(file: StaticString = #fileID, line: UInt = #line, _ predicate: @MainActor () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(10))
        while !predicate() {
            guard ContinuousClock.now < deadline else { fatalError("native conversation command timed out at \(file):\(line)") }
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    /// Inserts a disposable persisted run fixture after Workbench startup; it never launches a provider process.
    private static func runSQLite(database: String, statement: String) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        process.arguments = [database, statement]
        try process.run()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw CocoaError(.fileWriteUnknown)
        }
    }
}
