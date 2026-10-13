import AppKit
import Foundation

/// Exercises correction eligibility and delivery presentation through real stored message versions.
@MainActor
enum MessageProvenanceChecks {
    static func run(retainUIFixture: Bool = false) async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-spec-provenance-\(UUID().uuidString)")
        let specification = root.appendingPathComponent("spec")
        try FileManager.default.createDirectory(at: specification, withIntermediateDirectories: true)
        defer { if !retainUIFixture { try? FileManager.default.removeItem(at: root) } }
        try Data("# Message provenance\n".utf8).write(to: specification.appendingPathComponent("README.md"))
        let state = root.appendingPathComponent("state")
        let workbench = try await Workbench(dataDirectory: state.path, interface: "MessageProvenanceChecks")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let opened = try await workbench.openSpecification(path: specification.path)
        let draft = try await workbench.startChatDraft(specificationId: opened.id, draftId: UUID().uuidString)
        let input = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision,
            title: "Authorship", body: "A comment with durable attribution")
        let receipt = try await workbench.submitAndAct(request: SubmitRequest(draftId: draft.id, draftRevision: input.revision,
            submissionId: UUID().uuidString, contentDigest: "provenance", mode: .post, targetRun: nil, choice: nil, refinementId: nil))
        let saved = try await workbench.readDraft(draftId: draft.id)
        let session = ConversationSession(workbench: workbench, draft: saved,
            agentSettings: AgentSettings(workbench: workbench, changes: changes))
        await session.loadMessages(after: 0)
        guard let own = session.messages.first, own.isOwn, own.person.isSelf,
              own.attributionLabel == "You", own.deliveryStatus == nil,
              session.editableMessage?.id == own.id else {
            fatalError("own committed human comments must retain correction eligibility and local attribution")
        }

        // This replica fixture never starts LAN discovery or a listener.
        let database = state.appendingPathComponent("workbench.sqlite")
        try sql(database, """
            PRAGMA foreign_keys=ON;
            INSERT INTO people(id,pin,label,is_self) VALUES('remote-fixture', '\(String(repeating: "a", count: 64))', 'Alex', 0);
            UPDATE messages SET person_id='remote-fixture' WHERE id='\(own.id)';
            UPDATE message_versions SET person_id='remote-fixture' WHERE message_id='\(own.id)';
            """
        )
        await session.loadMessages(after: 0)
        guard let remote = session.messages.first, !remote.isOwn, !remote.person.isSelf,
              remote.attributionLabel == "Alex", session.editableMessage == nil else {
            fatalError("another person's human comment must not be presented as You or offered for correction")
        }
        session.edit(remote)
        guard session.editingMessage == nil else { fatalError("remote comments cannot open a correction sheet") }
        session.editingMessage = remote
        session.correctionText = "A stale editor must not correct someone else's message"
        session.saveCorrection()
        guard !session.isCorrecting,
              try await workbench.listMessages(conversationId: receipt.conversationId, after: 0).first?.body == own.body else {
            fatalError("a stale correction target cannot submit another person's comment")
        }
        session.editingMessage = nil

        try sql(database, "UPDATE message_versions SET actor='codex:fixture' WHERE message_id='\(own.id)';")
        await session.loadMessages(after: 0)
        guard session.messages.first?.attributionLabel == "Codex · Alex", session.messages.first?.isOwn == false else {
            fatalError("remote agent messages must name the agent's person without claiming human ownership")
        }

        session.editorAppeared()
        defer { session.editorDisappeared() }
        var title = "Authorship"
        for (stored, label) in [("pending", "Sending…"), ("rejected", "Not sent"), ("committed", "")] {
            try sql(database, """
                UPDATE messages SET person_id='self', sync='\(stored)' WHERE id='\(own.id)';
                UPDATE message_versions SET actor='local-human', person_id='self' WHERE message_id='\(own.id)';
                """
            )
            // Publish a core conversation notice without advancing the message version. A title notice also
            // tests coalescing metadata and delivery updates, as a received batch may do.
            let nextTitle = "Authorship \(stored)"
            _ = try await workbench.renameConversation(conversationId: receipt.conversationId, expectedTitle: title, title: nextTitle)
            title = nextTitle
            let deadline = ContinuousClock.now.advanced(by: .seconds(5))
            while session.messages.first?.deliveryStatus?.label != (label.isEmpty ? nil : label)
                || session.title != nextTitle {
                guard ContinuousClock.now < deadline else { fatalError("delivery notice did not refresh the visible message") }
                try await Task.sleep(for: .milliseconds(10))
            }
            guard let message = session.messages.first, message.isOwn,
                  message.version == own.version,
                  (message.deliveryStatus?.label ?? "") == label else {
                fatalError("delivery transitions must retain the same own message and expose the host-confirmed state")
            }
        }
        print("NATIVE_MESSAGE_PROVENANCE=PASS")
        if retainUIFixture {
            // The production app can open this isolated state after the driver exits. Each delivery state is
            // visible together; no fabricated row is inserted into a personal database.
            for (actor, person, sync, body) in [
                ("local-human", "remote-fixture", "committed", "Alex wrote this shared comment."),
                ("codex:fixture", "remote-fixture", "committed", "This agent answer belongs to Alex."),
                ("local-human", "self", "pending", "This own message is waiting for confirmation."),
                ("local-human", "self", "rejected", "This own message was not accepted by the host.")
            ] {
                let id = UUID().uuidString
                try sql(database, """
                    INSERT INTO messages(id,conversation_id,version,actor,person_id,sync)
                      VALUES('\(id)','\(receipt.conversationId)',1,'\(actor)','\(person)','\(sync)');
                    INSERT INTO message_versions(message_id,version,body,actor,person_id)
                      VALUES('\(id)',1,'\(body)','\(actor)','\(person)');
                    UPDATE conversations SET message_version=message_version+1 WHERE id='\(receipt.conversationId)';
                    """
                )
            }
            let metadata = root.appendingPathComponent("message-provenance-ui.json")
            try JSONSerialization.data(withJSONObject: ["state": state.path, "specification": specification.path,
                "specificationID": opened.id, "discussionID": receipt.conversationId], options: .prettyPrinted).write(to: metadata)
            print("NATIVE_MESSAGE_PROVENANCE_UI_FIXTURE=\(metadata.path)")
        }
    }

    /// Mutates only this disposable store to reproduce received versions without network activity.
    private static func sql(_ database: URL, _ statement: String) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        process.arguments = [database.path, statement]
        try process.run()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { throw CocoaError(.fileWriteUnknown) }
    }
}
