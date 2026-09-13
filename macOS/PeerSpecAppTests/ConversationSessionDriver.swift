import AppKit
import Foundation

/// Uses the production native session and generated async bridge against disposable SQLite.
/// This validates state/persistence behavior, not Accessibility or keyboard interaction.
@main
struct ConversationSessionDriver {
    @MainActor
    static func main() async throws {
        let fixture = FileManager.default.temporaryDirectory.appendingPathComponent("peer-spec-native-chat-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: fixture.appendingPathComponent("spec"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: fixture) }
        try Data("# Native chat\n".utf8).write(to: fixture.appendingPathComponent("spec/README.md"))
        let workbench = try await Workbench(dataDirectory: fixture.appendingPathComponent("state").path)
        let specification = try await workbench.openSpecification(path: fixture.appendingPathComponent("spec").path)
        let draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        let session = ConversationSession(workbench: workbench, draft: draft)
        session.title = "Durable native chat"
        session.body = "First text"
        session.body = "@ask remains a human message\n\n**Formatted** 🚀"
        try await waitUntil { !session.isSaving }
        guard !session.hasUnsavedInput, session.failure == nil else { fatalError("native autosave failed") }
        session.send()
        session.send()
        try await waitUntil { !session.isSending }
        guard session.failure == nil, session.body.isEmpty, session.messages.count == 1 else {
            fatalError("native first-submit must create exactly one message and clear only acknowledged input")
        }
        session.body = "Retain this unsent reply"
        try await waitUntil { !session.isSaving }
        let reopened = try await Workbench(dataDirectory: fixture.appendingPathComponent("state").path)
        let stored = try await reopened.readDraft(draftId: draft.id)
        guard stored.body == session.body, stored.conversationId == session.saved.conversationId else {
            fatalError("restart must retain the native draft and conversation binding")
        }
        let workspace = ConversationWorkspace(workbench: reopened)
        await workspace.load(specificationID: specification.id)
        guard workspace.sessions[draft.id]?.body == stored.body else {
            fatalError("restart discovery must recover the existing composer identity")
        }
        for _ in 0..<10 {
            let concurrentWorkspace = ConversationWorkspace(workbench: reopened)
            async let initialLoad: Void = concurrentWorkspace.load(specificationID: specification.id)
            let newID = await concurrentWorkspace.newChat(specificationID: specification.id)
            await initialLoad
            guard let newID,
                  concurrentWorkspace.draftIDs[specification.id]?.contains(newID) == true,
                  concurrentWorkspace.draftIDs[specification.id]?.contains(draft.id) == true else {
                fatalError("concurrent initial listing must retain both existing and newly created chats")
            }
        }
        let snapshot = try await reopened.readDocument(specificationId: specification.id, relativePath: "README.md")
        guard let discussionID = await workspace.newDiscussion(snapshot: snapshot, range: NSRange(location: 2, length: 6)),
              let discussion = workspace.sessions[discussionID] else {
            fatalError("source selection must create an anchored shared composer")
        }
        await discussion.loadMessages(after: 0)
        guard discussion.anchor?.selectedSource == "Native" else { fatalError("source evidence must use exact selected bytes") }
        discussion.body = "An anchored question"
        try await waitUntil { !discussion.isSaving }
        discussion.send()
        try await waitUntil { !discussion.isSending }
        guard discussion.messages.count == 1 else { fatalError("anchored first submit failed") }
        discussion.edit(discussion.messages[0])
        discussion.correctionText = "A corrected anchored question"
        discussion.saveCorrection()
        try await waitUntil { !discussion.isCorrecting }
        guard discussion.messages.first?.version == 2,
              discussion.messages.first?.body == "A corrected anchored question" else {
            fatalError("native correction must refresh the current version")
        }
        discussion.loadHistory(messageID: discussion.messages[0].id)
        try await waitUntil { discussion.history.count == 2 }
        guard discussion.history[0].body == "An anchored question" else { fatalError("correction history lost original text") }
        discussion.historyMessageID = nil
        let retainedAnchor = try await reopened.readDiscussionAnchor(draftId: discussionID, currentPath: nil)
        guard retainedAnchor?.selectedSource == "Native" else { fatalError("anchored submission lost evidence") }
        session.body = "Last keystroke immediately before quit"
        guard await session.prepareToClose() else { fatalError("termination must await unsaved input") }
        let afterClose = try await reopened.readDraft(draftId: draft.id)
        guard afterClose.body == session.body else { fatalError("immediate termination must retain the last edit") }
        print("NATIVE_CHAT_AUTOSAVE_SUBMIT_RESTART=PASS IMMEDIATE_CLOSE_FLUSH=PASS CONCURRENT_CHAT_LIST=PASS SOURCE_DISCUSSION=PASS CORRECTION_HISTORY=PASS")
    }

    @MainActor
    private static func waitUntil(_ predicate: @MainActor () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(10))
        while !predicate() {
            guard ContinuousClock.now < deadline else { fatalError("native conversation command timed out") }
            try await Task.sleep(for: .milliseconds(10))
        }
    }
}
