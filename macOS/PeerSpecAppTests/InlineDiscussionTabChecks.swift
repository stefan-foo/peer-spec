import AppKit
import Foundation

/// Protects immediate tab navigation and the mounted card against regressions in the reader.
@MainActor
enum InlineDiscussionTabChecks {
    static func run() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-spec-inline-tabs-\(UUID().uuidString)")
        let specification = root.appendingPathComponent("spec")
        try FileManager.default.createDirectory(at: specification, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Review\n\nFirst block has alpha and beta.\n\nSecond block has gamma.\n".utf8)
            .write(to: specification.appendingPathComponent("README.md"))

        let model = WorkbenchViewModel(arguments: ["inline-tab-check", "--data-directory",
                                                   root.appendingPathComponent("state").path])
        await model.start()
        await model.openSpecification(path: specification.path)
        model.selectDocument(path: "README.md")
        for _ in 0..<100 where model.documentSnapshot == nil {
            try await Task.sleep(for: .milliseconds(20))
        }
        guard let snapshot = model.documentSnapshot,
              let workspace = model.conversations else { fatalError("inline tab fixture must load the reader") }

        var sessions: [ConversationSession] = []
        for passage in ["alpha", "beta", "gamma"] {
            let range = (snapshot.source as NSString).range(of: passage)
            guard let id = await workspace.newDiscussion(snapshot: snapshot, range: range),
                  let session = workspace.sessions[id] else { fatalError("missing inline tab fixture") }
            session.body = "Discuss \(passage)"
            guard await session.prepareToClose() else { fatalError("inline tab fixture must save") }
            session.cancelClose()
            guard await session.loadAnchor() else { fatalError("inline tab fixture must load its anchor") }
            sessions.append(session)
        }
        let markers = sessions.map { session -> RenderedDiscussionMarker in
            guard let anchor = session.anchor,
                  case let .attached(_, _, start, end) = anchor.attachment,
                  let spanIndex = snapshot.sourceSpans.indices.first(where: {
                      snapshot.sourceSpans[$0].startUtf8 < end && start < snapshot.sourceSpans[$0].endUtf8
                  }) else { fatalError("inline tab fixture must have a current source span") }
            return RenderedDiscussionMarker(id: session.id, spanIndex: spanIndex)
        }
        guard markers[0].spanIndex == markers[1].spanIndex,
              markers[0].spanIndex != markers[2].spanIndex else {
            fatalError("inline tab fixture must cover two separate source blocks")
        }

        model.focusDiscussion(specificationID: snapshot.specificationId, draftID: sessions[0].id)
        let generation = model.documentGeneration
        model.selectInlineDiscussionTab(markerID: sessions[1].id, markers: markers,
                                        snapshot: snapshot, generation: generation)
        guard model.focusedDiscussionID == sessions[1].id else {
            fatalError("a tab on the open block must select synchronously")
        }
        model.selectInlineDiscussionTab(markerID: sessions[2].id, markers: markers,
                                        snapshot: snapshot, generation: generation)
        model.selectInlineDiscussionTab(markerID: sessions[0].id, markers: markers,
                                        snapshot: snapshot, generation: generation &+ 1)
        guard model.focusedDiscussionID == sessions[1].id else {
            fatalError("other blocks and stale generations must not switch the open tab")
        }

        _ = NSApplication.shared
        let overlay = ReaderDiscussionOverlay(frame: NSRect(x: 0, y: 0, width: 900, height: 650))
        let placement = RenderedDiscussionPlacement(documentX: 20, documentY: 20, width: 600,
            height: 40, viewportWidth: 900, scrollX: 0, scrollY: 0)
        func show(_ session: ConversationSession, block: [ConversationSession]) {
            overlay.update(session: session, placement: placement, generation: generation,
                           dismiss: {}, detach: { _ in }, revealAnchor: nil,
                           requestReattachment: nil, blockSessions: block)
            overlay.layoutSubtreeIfNeeded()
        }
        show(sessions[0], block: Array(sessions.prefix(2)))
        guard let firstCard = overlay.subviews.first else { fatalError("missing first inline card") }
        show(sessions[1], block: Array(sessions.prefix(2)))
        guard overlay.subviews.first === firstCard else {
            fatalError("switching tabs on one block must retain the native card")
        }
        show(sessions[2], block: [sessions[2]])
        guard overlay.subviews.first !== firstCard else {
            fatalError("another source block must receive its own card")
        }
        overlay.update(session: nil, placement: nil, generation: generation,
                       dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
        print("NATIVE_INLINE_TAB_SWITCH=PASS")
    }
}
