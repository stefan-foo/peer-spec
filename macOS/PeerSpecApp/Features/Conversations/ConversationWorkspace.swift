import SwiftUI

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
    @Published private(set) var suspendedSpecifications: Set<String> = []
    private var pendingCreations: [UUID: (specificationID: String, task: Task<String?, Never>)] = [:]
    private var loadGenerations: [String: UInt64] = [:]

    init(workbench: Workbench) { self.workbench = workbench }

    func prepareToClose() async -> Bool {
        isClosing = true
        for session in sessions.values { session.beginClosing() }
        let creations = Array(pendingCreations.values)
        for creation in creations { _ = await creation.task.value }
        var savedAll = true
        for session in sessions.values {
            if !(await session.prepareToClose()) { savedAll = false }
        }
        return savedAll
    }

    func cancelClose() {
        isClosing = false
        for session in sessions.values where !suspendedSpecifications.contains(session.saved.specificationId) {
            session.cancelClose()
        }
    }

    /// Freezes every presentation before awaiting work that was already admitted.
    /// Failure leaves input intact; the caller restores editing with cancelRemoval.
    func prepareToRemove(specificationIDs: Set<String>) async -> Bool {
        suspendedSpecifications.formUnion(specificationIDs)
        for id in specificationIDs { loadGenerations[id, default: 0] &+= 1 }
        for session in sessions.values where specificationIDs.contains(session.saved.specificationId) {
            session.beginClosing()
        }
        let creations = pendingCreations.values.filter { specificationIDs.contains($0.specificationID) }
        for creation in creations { _ = await creation.task.value }
        var savedAll = true
        for session in sessions.values where specificationIDs.contains(session.saved.specificationId) {
            if !(await session.prepareToClose()) { savedAll = false }
        }
        return savedAll
    }

    func cancelRemoval(specificationIDs: Set<String>) {
        suspendedSpecifications.subtract(specificationIDs)
        guard !isClosing else { return }
        for session in sessions.values where specificationIDs.contains(session.saved.specificationId) {
            session.cancelClose()
        }
    }

    /// Retains draft and reading state while releasing affected native windows.
    func completeRemoval(specificationIDs: Set<String>) {
        let affectedIDs = sessions.values.filter { specificationIDs.contains($0.saved.specificationId) }.map(\.id)
        for id in affectedIDs { detachedWindows[id]?.window.close() }
    }

    func resumeOpenedSpecifications(_ specificationIDs: Set<String>) {
        cancelRemoval(specificationIDs: suspendedSpecifications.intersection(specificationIDs))
    }

    func detach(_ session: ConversationSession) {
        guard !isClosing, !suspendedSpecifications.contains(session.saved.specificationId) else { return }
        if detachedWindows[session.id] == nil {
            detachedWindows[session.id] = DetachedConversationWindow(session: session) { [weak self] in
                self?.detachedWindows.removeValue(forKey: session.id)
            }
        }
        detachedWindows[session.id]?.window.makeKeyAndOrderFront(nil)
    }

    func load(specificationID: String, nextPage: Bool = false) async {
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
        guard nextPage || !loadedSpecifications.contains(specificationID) else { return }
        guard !loading.contains(specificationID) else { return }
        loading.insert(specificationID)
        let generation = loadGenerations[specificationID, default: 0]
        defer { loading.remove(specificationID) }
        do {
            let page = try await workbench.listDrafts(
                specificationId: specificationID, afterId: nextPage ? draftCursors[specificationID] ?? "" : ""
            )
            guard generation == loadGenerations[specificationID, default: 0],
                  !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
            for draft in page where sessions[draft.id] == nil {
                sessions[draft.id] = ConversationSession(workbench: workbench, draft: draft)
            }
            let existing = draftIDs[specificationID] ?? []
            loadedSpecifications.insert(specificationID)
            draftIDs[specificationID] = existing + page.map(\.id).filter { !existing.contains($0) }
            hasMoreDrafts[specificationID] = page.count == 50
            if let last = page.last { draftCursors[specificationID] = last.id }
            if selectedDraftIDs[specificationID] == nil { selectedDraftIDs[specificationID] = page.first?.id }
        } catch {
            guard generation == loadGenerations[specificationID, default: 0] else { return }
            failure = error.localizedDescription
        }
    }

    func newDiscussion(snapshot: DocumentSnapshot, range: NSRange) async -> String? {
        await createDraft(specificationID: snapshot.specificationId) { [workbench] in
            try await workbench.startDiscussionDraft(
                specificationId: snapshot.specificationId, draftId: UUID().uuidString,
                relativePath: snapshot.relativePath, expectedRevision: snapshot.revision,
                startUtf16: UInt64(range.location), endUtf16: UInt64(NSMaxRange(range))
            )
        }
    }

    func newChat(specificationID: String) async -> String? {
        await createDraft(specificationID: specificationID) { [workbench] in
            try await workbench.startChatDraft(
                specificationId: specificationID, draftId: UUID().uuidString
            )
        }
    }

    private func createDraft(specificationID: String, create: @escaping @MainActor () async throws -> Draft) async -> String? {
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return nil }
        let requestID = UUID()
        let task = Task { () -> String? in
            do {
                let draft = try await create()
                let session = ConversationSession(workbench: workbench, draft: draft)
                if isClosing || suspendedSpecifications.contains(specificationID) { session.beginClosing() }
                sessions[draft.id] = session
                draftIDs[specificationID, default: []].append(draft.id)
                return draft.id
            } catch {
                failure = error.localizedDescription
                return nil
            }
        }
        pendingCreations[requestID] = (specificationID, task)
        let draftID = await task.value
        pendingCreations[requestID] = nil
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return nil }
        return draftID
    }
}
