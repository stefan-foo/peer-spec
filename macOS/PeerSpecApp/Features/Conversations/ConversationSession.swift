import SwiftUI

/// Main-actor composer identity shared by docked and detached views. Rust owns
/// persistence; this object retains unsaved input and serializes save acknowledgements.
@MainActor
final class ConversationSession: ObservableObject, Identifiable {
    let id: String
    private let workbench: Workbench
    @Published private(set) var saved: Draft
    @Published var title: String { didSet { scheduleSave() } }
    @Published var body: String { didSet { scheduleSave() } }
    @Published private(set) var messages: [Message] = []
    @Published private(set) var conversation: Conversation?
    @Published private(set) var anchor: DiscussionAnchor?
    @Published private(set) var isSaving = false
    @Published private(set) var isSending = false
    @Published private(set) var isClosing = false
    @Published var failure: String?
    @Published var position = CGPoint.zero
    @Published var showSource = false
    @Published var editingMessage: Message?
    @Published var correctionText = ""
    @Published var history: [Message] = []
    @Published var historyMessageID: String?
    @Published var isCorrecting = false
    @Published private(set) var pageAfter: Int64 = 0
    @Published private(set) var hasNextPage = false
    private var saveTask: Task<Void, Never>?
    private var submissionTask: Task<Void, Never>?
    private var correctionTask: Task<Void, Never>?
    private var pendingSubmission: (id: String, revision: Int64)?
    private var loadGeneration: UInt64 = 0
    @Published private(set) var transcriptGeneration: UInt64 = 0

    init(workbench: Workbench, draft: Draft) {
        self.workbench = workbench
        self.id = draft.id
        self.saved = draft
        self.title = draft.title
        self.body = draft.body
    }

    var hasUnsavedInput: Bool { title != saved.title || body != saved.body }
    var canSend: Bool {
        !isSending && !isClosing && !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
    var transcriptHTML: String {
        messages.map { message in
            "<article><p><strong>You · version \(message.version)</strong></p>\(message.html)</article><hr>"
        }.joined()
    }
    var transcriptRevision: String {
        messages.map { "\($0.id):\($0.version)" }.joined(separator: ",")
    }

    func retrySave() { scheduleSave() }

    /// The application awaits this before termination; no pending debounce or
    /// submission acknowledgement is abandoned while the window is closing.
    func prepareToClose() async -> Bool {
        isClosing = true
        await submissionTask?.value
        await correctionTask?.value
        await saveTask?.value
        await persistInput()
        return !hasUnsavedInput && (editingMessage == nil || editingMessage?.body == correctionText)
    }

    func beginClosing() { isClosing = true }
    func cancelClose() { isClosing = false }

    private func scheduleSave() {
        guard saveTask == nil, hasUnsavedInput, !isSending else { return }
        isSaving = true
        saveTask = Task {
            try? await Task.sleep(for: .milliseconds(200))
            await persistInput()
            isSaving = false
            saveTask = nil
        }
    }

    private func persistInput() async {
        while hasUnsavedInput {
            let capturedTitle = title
            let capturedBody = body
            let expectedRevision = saved.revision
            do {
                saved = try await workbench.saveDraft(
                    draftId: id, expectedRevision: expectedRevision,
                    title: capturedTitle, body: capturedBody
                )
                failure = nil
            } catch {
                let saveFailure = error.localizedDescription
                do {
                    let current = try await workbench.readDraft(draftId: id)
                    if current.revision == expectedRevision + 1,
                       current.title == capturedTitle, current.body == capturedBody {
                        saved = current
                        failure = nil
                        continue
                    }
                    failure = "Draft not saved: \(saveFailure)"
                } catch {
                    failure = "Draft save could not be reconciled: \(error.localizedDescription). Your input is retained."
                }
                return
            }
        }
    }

    /// Submission keeps its retry identity after an uncertain error and leaves
    /// visible input unchanged until Rust confirms the committed captured version.
    func send() {
        guard canSend else { return }
        isSending = true
        submissionTask = Task {
            defer {
                isSending = false
                submissionTask = nil
            }
            await saveTask?.value
            await persistInput()
            guard !hasUnsavedInput else { return }
            let request = pendingSubmission ?? (UUID().uuidString, saved.revision)
            pendingSubmission = request
            do {
                _ = try await workbench.submitMessage(
                    draftId: id, draftRevision: request.revision, submissionId: request.id
                )
                let current = try await workbench.readDraft(draftId: id)
                saved = current
                title = current.title
                body = current.body
                pendingSubmission = nil
                failure = nil
                await loadMessages(after: 0)
            } catch {
                failure = "Message not confirmed: \(error.localizedDescription)"
            }
        }
    }

    func loadMessages(after: Int64) async {
        do { anchor = try await workbench.readDiscussionAnchor(draftId: id, currentPath: nil) }
        catch { failure = error.localizedDescription }
        guard let conversationID = saved.conversationId else { return }
        loadGeneration &+= 1
        let generation = loadGeneration
        do {
            let current = try await workbench.readConversation(conversationId: conversationID)
            let page = try await workbench.listMessages(conversationId: conversationID, after: after)
            guard loadGeneration == generation else { return }
            conversation = current
            messages = page
            transcriptGeneration &+= 1
            pageAfter = after
            hasNextPage = page.count == 50
        } catch {
            guard loadGeneration == generation else { return }
            failure = error.localizedDescription
        }
    }

    func edit(_ message: Message) {
        editingMessage = message
        correctionText = message.body
    }

    func saveCorrection() {
        guard let message = editingMessage, !isCorrecting, !isClosing else { return }
        isCorrecting = true
        let text = correctionText
        correctionTask = Task {
            defer { isCorrecting = false; correctionTask = nil }
            do {
                _ = try await workbench.correctMessage(messageId: message.id, expectedVersion: message.version, body: text)
                editingMessage = nil
                failure = nil
                await loadMessages(after: pageAfter)
            } catch { failure = error.localizedDescription }
        }
    }

    func loadHistory(messageID: String, after: Int64 = 0) {
        historyMessageID = messageID
        history = []
        Task {
            do {
                let page = try await workbench.messageHistory(messageId: messageID, afterVersion: after)
                guard historyMessageID == messageID else { return }
                history = page
            } catch { failure = error.localizedDescription }
        }
    }

    func toggleResolution() {
        guard let observed = conversation else { return }
        Task {
            do {
                conversation = try await workbench.setConversationResolved(
                    conversationId: observed.id,
                    messageVersion: observed.messageVersion,
                    resolutionVersion: observed.resolutionVersion,
                    resolved: !observed.resolved
                )
                failure = nil
            } catch {
                failure = error.localizedDescription
                await loadMessages(after: pageAfter)
            }
        }
    }
}

/// Retains loaded composer sessions for the window lifetime so navigation and
/// detached presentation share input without creating empty conversations.
@MainActor
final class ConversationWorkspace: ObservableObject {
    private let workbench: Workbench
    @Published private(set) var sessions: [String: ConversationSession] = [:]
    @Published private(set) var draftIDs: [String: [String]] = [:]
    @Published var failure: String?
    @Published var selectedDraftIDs: [String: String] = [:]
    @Published private(set) var hasMoreDrafts: [String: Bool] = [:]
    private var draftCursors: [String: String] = [:]
    @Published private(set) var isClosing = false
    private var loadedSpecifications: Set<String> = []
    private var loading: Set<String> = []
    private var detachedWindows: [String: DetachedConversationWindow] = [:]

    init(workbench: Workbench) { self.workbench = workbench }

    func prepareToClose() async -> Bool {
        isClosing = true
        for session in sessions.values { session.beginClosing() }
        var savedAll = true
        for session in sessions.values {
            if !(await session.prepareToClose()) { savedAll = false }
        }
        return savedAll
    }

    func cancelClose() {
        isClosing = false
        for session in sessions.values { session.cancelClose() }
    }

    func detach(_ session: ConversationSession) {
        if detachedWindows[session.id] == nil {
            detachedWindows[session.id] = DetachedConversationWindow(session: session) { [weak self] in
                self?.detachedWindows.removeValue(forKey: session.id)
            }
        }
        detachedWindows[session.id]?.window.makeKeyAndOrderFront(nil)
    }

    func load(specificationID: String, nextPage: Bool = false) async {
        guard nextPage || !loadedSpecifications.contains(specificationID) else { return }
        guard !loading.contains(specificationID) else { return }
        loading.insert(specificationID)
        defer { loading.remove(specificationID) }
        do {
            let page = try await workbench.listDrafts(
                specificationId: specificationID, afterId: nextPage ? draftCursors[specificationID] ?? "" : ""
            )
            for draft in page where sessions[draft.id] == nil {
                sessions[draft.id] = ConversationSession(workbench: workbench, draft: draft)
            }
            let existing = draftIDs[specificationID] ?? []
            loadedSpecifications.insert(specificationID)
            draftIDs[specificationID] = existing + page.map(\.id).filter { !existing.contains($0) }
            hasMoreDrafts[specificationID] = page.count == 50
            if let last = page.last { draftCursors[specificationID] = last.id }
            if selectedDraftIDs[specificationID] == nil { selectedDraftIDs[specificationID] = page.first?.id }
        } catch { failure = error.localizedDescription }
    }

    func newDiscussion(snapshot: DocumentSnapshot, range: NSRange) async -> String? {
        guard !isClosing else { return nil }
        do {
            let draft = try await workbench.startDiscussionDraft(
                specificationId: snapshot.specificationId, draftId: UUID().uuidString,
                relativePath: snapshot.relativePath, expectedRevision: snapshot.revision,
                startUtf16: UInt64(range.location), endUtf16: UInt64(NSMaxRange(range))
            )
            sessions[draft.id] = ConversationSession(workbench: workbench, draft: draft)
            draftIDs[snapshot.specificationId, default: []].append(draft.id)
            return draft.id
        } catch {
            failure = error.localizedDescription
            return nil
        }
    }

    func newChat(specificationID: String) async -> String? {
        guard !isClosing else { return nil }
        do {
            let draft = try await workbench.startChatDraft(
                specificationId: specificationID, draftId: UUID().uuidString
            )
            sessions[draft.id] = ConversationSession(workbench: workbench, draft: draft)
            draftIDs[specificationID, default: []].append(draft.id)
            return draft.id
        } catch {
            failure = error.localizedDescription
            return nil
        }
    }
}
