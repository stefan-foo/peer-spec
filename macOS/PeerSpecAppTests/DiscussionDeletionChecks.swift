import AppKit
import Combine
import Foundation

/// Exercises stale native editors against real retirement records in disposable local storage.
@MainActor
enum DiscussionDeletionChecks {
    static func run() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-spec-delete-\(UUID().uuidString)")
        let specification = root.appendingPathComponent("spec")
        try FileManager.default.createDirectory(at: specification, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Delete regression\n\nA passage to discuss.\n".utf8)
            .write(to: specification.appendingPathComponent("README.md"))
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "DiscussionDeletionChecks")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let opened = try await workbench.openSpecification(path: specification.path)
        let snapshot = try await workbench.readDocument(operationId: UUID().uuidString, specificationId: opened.id, relativePath: "README.md")
        try await checkAbandonedInlineMarker(specification: specification, root: root)

        for inline in [false, true] {
            for unsavedInput in [false, true] {
                var removed: [String] = []
                let workspace = ConversationWorkspace(workbench: workbench, changes: changes, didDelete: { removed.append($0.id) })
                let draftID = if inline {
                    await workspace.newDiscussion(snapshot: snapshot, range: NSRange(location: 2, length: 6))
                } else {
                    await workspace.newGlobalDiscussion(specificationID: opened.id)
                }
                guard let draftID, let session = workspace.sessions[draftID] else {
                    fatalError("deletion fixture must open a native session")
                }
                session.body = "Saved text still visible in a stale editor"
                guard await session.prepareToClose() else { fatalError("fixture draft must save") }
                session.cancelClose()
                let other = ConversationWorkspace(workbench: workbench, changes: changes)
                await other.load(specificationID: opened.id)
                guard let otherSession = other.sessions[draftID] else { fatalError("missing second editor") }
                var confirmations = 0
                await other.delete(otherSession) { request in
                    guard case .draft = request else { fatalError("first deletion requires an exact draft preview") }
                    confirmations += 1
                    return true
                }
                guard confirmations == 1, other.sessions[draftID] == nil,
                      try await workbench.isDraftDeleted(draftId: draftID) else {
                    fatalError("first confirmed deletion must retire storage and remove its native editor")
                }
                if unsavedInput { session.body = "New local input after the draft was deleted" }
                let retainedBody = session.body
                if unsavedInput {
                    await workspace.delete(session) { request in
                        guard case let .alreadyDeleted(draft) = request, draft.id == draftID else {
                            fatalError("a stale editor must reconcile confirmed deletion, not report a preview conflict")
                        }
                        return false
                    }
                    guard workspace.sessions[draftID] === session, session.body == retainedBody,
                          !session.isClosing, removed.isEmpty else {
                        fatalError("cancelling stale-editor cleanup must preserve visible input")
                    }
                }
                await workspace.delete(session) { request in
                    guard unsavedInput, case .alreadyDeleted = request else {
                        fatalError("closing an already-deleted saved draft must not ask to delete it again")
                    }
                    return true
                }
                guard workspace.sessions[draftID] == nil, removed == [draftID],
                      workspace.draftIDs[opened.id]?.contains(draftID) != true,
                      workspace.failure == nil, session.failure == nil else {
                    fatalError("confirmed cleanup must remove the stale composer without an error")
                }
                session.cancelClose()
                session.body = "Delayed view callback"
                await session.loadMessages(after: 0)
                _ = await session.loadAnchor()
                _ = await session.refreshConversationTitle()
                guard session.isClosing, !session.isSaving,
                      session.failure == nil,
                      try await workbench.isDraftDeleted(draftId: draftID),
                      (try? await workbench.readDraft(draftId: draftID)) == nil else {
                    fatalError("late callbacks cannot reopen or autosave a deleted session")
                }
            }
        }
        let workspace = ConversationWorkspace(workbench: workbench, changes: changes)
        guard let draftID = await workspace.newGlobalDiscussion(specificationID: opened.id),
              let session = workspace.sessions[draftID] else { fatalError("missing conflict fixture") }
        session.body = "Preserve this live draft"
        await workspace.delete(session) { request in
            guard case let .draft(preview) = request else { fatalError("a live draft needs a fresh preview") }
            do {
                _ = try await workbench.saveDraft(draftId: draftID, expectedRevision: preview.revision,
                                                 title: "", body: "Changed after confirmation preview")
            } catch { fatalError("could not arrange a changed deletion scope: \(error)") }
            return true
        }
        guard workspace.sessions[draftID] === session, !session.isClosing,
              workspace.failure?.contains("The deletion scope changed") == true,
              workspace.failure?.contains("WorkbenchError") == false,
              try await !workbench.isDraftDeleted(draftId: draftID),
              try await workbench.readDraft(draftId: draftID).body == "Changed after confirmation preview" else {
            fatalError("an actual revision conflict must retain the live draft and report a readable error")
        }
        let postedDraft = try await workbench.startChatDraft(specificationId: opened.id, draftId: UUID().uuidString)
        let postedInput = try await workbench.saveDraft(draftId: postedDraft.id, expectedRevision: postedDraft.revision,
                                                       title: "Posted discussion", body: "Original comment")
        let receipt = try await workbench.submitAndAct(request: SubmitRequest(draftId: postedDraft.id, draftRevision: postedInput.revision,
            submissionId: UUID().uuidString, contentDigest: "fixture", mode: .post, targetRun: nil, choice: nil, refinementId: nil))
        let postedWorkspace = ConversationWorkspace(workbench: workbench, changes: changes)
        await postedWorkspace.load(specificationID: opened.id)
        guard let postedSession = postedWorkspace.sessions[postedDraft.id] else { fatalError("missing posted editor") }
        await postedSession.loadMessages(after: 0)
        postedSession.editingMessage = postedSession.messages.first
        postedSession.correctionText = "An unsaved correction"
        let preview = try await workbench.previewDiscussionDeletion(conversationId: receipt.conversationId)
        try await workbench.deleteDiscussion(conversationId: receipt.conversationId, expectedRevisionToken: preview.revisionToken)
        var confirmedCorrection = false
        await postedWorkspace.delete(postedSession) { request in
            guard case .alreadyDeleted = request else { fatalError("retired discussion must protect its local correction") }
            confirmedCorrection = true
            return false
        }
        guard confirmedCorrection, postedWorkspace.sessions[postedDraft.id] === postedSession,
              postedSession.editingMessage != nil, postedSession.correctionText == "An unsaved correction" else {
            fatalError("unsaved message corrections need confirmation even with an unchanged composer")
        }
        print("NATIVE_DISCUSSION_DELETION_RECONCILIATION=PASS")
    }

    /// The reader must receive a new render after asynchronous empty-draft removal, even after focus is gone.
    private static func checkAbandonedInlineMarker(specification: URL, root: URL) async throws {
        let model = WorkbenchViewModel(arguments: ["discussion-deletion-check",
            "--data-directory", root.appendingPathComponent("reader-state").path])
        await model.start()
        await model.openSpecification(path: specification.path)
        guard let workspace = model.conversations, let core = model.workbench,
              let specificationID = model.selectedSpecification?.id else {
            fatalError("abandoned marker fixture must open its specification")
        }
        let snapshot = try await core.readDocument(operationId: UUID().uuidString, specificationId: specificationID, relativePath: "README.md")
        guard let id = await workspace.newDiscussion(snapshot: snapshot, range: NSRange(location: 2, length: 6)),
              let session = workspace.sessions[id] else { fatalError("missing inline composer") }
        await session.loadAnchor()
        let overlay = ReaderDiscussionOverlay(frame: NSRect(x: 0, y: 0, width: 900, height: 650))
        let window = NSWindow(contentRect: overlay.frame, styleMask: [.titled, .closable, .resizable],
                              backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = overlay
        window.orderFront(nil)
        defer { window.close() }
        overlay.update(session: session, placement: RenderedDiscussionPlacement(
            documentX: 20, documentY: 20, width: 600, height: 40, viewportWidth: 900, scrollX: 0, scrollY: 0
        ), generation: 1, dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
        overlay.layoutSubtreeIfNeeded()
        for _ in 0..<100 where session.visibleEditorCount == 0 {
            try await Task.sleep(for: .milliseconds(20))
        }
        guard session.visibleEditorCount == 1 else { fatalError("inline editor must register exactly once") }
        model.focusDiscussion(specificationID: specificationID, draftID: id)
        model.dismissFocusedDiscussion()
        var readerObservedRemoval = false
        let observation = model.objectWillChange.sink {
            if workspace.sessions[id] == nil,
               workspace.draftIDs[specificationID]?.contains(id) != true {
                readerObservedRemoval = true
            }
        }
        overlay.update(session: nil, placement: nil, generation: 1,
                       dismiss: {}, detach: { _ in }, revealAnchor: nil, requestReattachment: nil)
        for _ in 0..<100 where !readerObservedRemoval {
            try await Task.sleep(for: .milliseconds(20))
        }
        guard readerObservedRemoval, session.visibleEditorCount == 0, model.focusedDiscussion == nil else {
            fatalError("discarding an unfocused empty inline draft must invalidate reader markers without navigation")
        }
        observation.cancel()
        print("NATIVE_ABANDONED_INLINE_MARKER=PASS")
    }
}
