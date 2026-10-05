import SwiftUI

/// Retains loaded composer sessions for the window lifetime so navigation and
/// detached presentation share input without creating empty conversations.
@MainActor
final class ConversationWorkspace: ObservableObject {
    var activityDidChange: @MainActor () -> Void = {}
    private let workbench: Workbench
    private let sourceDidChange: @MainActor (String, Set<String>) -> Void
    private let didDelete: @MainActor (ConversationSession) -> Void
    var openReference: @MainActor (String, String) async throws -> Void = { _, _ in
        throw WorkbenchError.unavailable("Reference navigation is unavailable.")
    }
    @Published private(set) var notifications: [AgentCompletionNotification] = []
    private var observedCompletionIDs: Set<String> = []
    let agentSettings: AgentSettings
    @Published private(set) var sessions: [String: ConversationSession] = [:]
    @Published private(set) var draftIDs: [String: [String]] = [:]
    @Published private(set) var discussionSummaries: [String: Conversation] = [:]
    @Published var failure: String?
    @Published var selectedDraftIDs: [String: String] = [:]
    @Published private(set) var hasMoreDrafts: [String: Bool] = [:]
    @Published private(set) var isClosing = false
    @Published private(set) var resolvingSpecificationIDs: Set<String> = []
    private var resolutionTasks: [String: Task<Void, Never>] = [:]
    private var loadedSpecifications: Set<String> = []
    private var loading: Set<String> = []
    private var detachedWindows: [String: DetachedConversationWindow] = [:]
    @Published private(set) var suspendedSpecifications: Set<String> = []
    private var pendingCreations: [UUID: (specificationID: String, task: Task<String?, Never>)] = [:]
    private var loadGenerations: [String: UInt64] = [:]
    private var discussionLoadGenerations: [String: UInt64] = [:]
    private var deletingDraftIDs: Set<String> = []
    /// The last changed mode seeds only newly created discussions during this window's lifetime.
    private var newDiscussionMode: ComposerMode = .note
    var navigateToEditingOrigin: (@MainActor (ConversationSession) async throws -> Void)?

    init(
        workbench: Workbench,
        changes: WorkbenchChanges,
        sourceDidChange: @escaping @MainActor (String, Set<String>) -> Void = { _, _ in },
        didDelete: @escaping @MainActor (ConversationSession) -> Void = { _ in }
    ) {
        self.workbench = workbench
        self.sourceDidChange = sourceDidChange
        self.didDelete = didDelete
        agentSettings = AgentSettings(workbench: workbench, changes: changes)
        agentSettings.sourceDidChange = sourceDidChange
        agentSettings.openEditingOrigin = { [weak self] id in guard let self else { throw WorkbenchError.unavailable("Originating workspace is closed.") }; try await self.showEditingOrigin(conversationID: id) }
    }

    /// Opens the originating shared chat in its own native window without moving the document reader.
    private func showEditingOrigin(conversationID: String) async throws {
        let conversation = try await workbench.readConversation(conversationId: conversationID)
        let session: ConversationSession
        if let existing = sessions.values.first(where: { $0.saved.conversationId == conversationID }) { session = existing }
        else {
            let draft = try await workbench.startReplyDraft(conversationId: conversationID, draftId: UUID().uuidString)
            session = makeSession(draft)
            sessions[draft.id] = session
            draftIDs[conversation.specificationId, default: []].append(draft.id)
        }
        await session.loadMessages(after: session.pageAfter)
        if let navigateToEditingOrigin { try await navigateToEditingOrigin(session) }
        else { detach(session) }
    }

    var unreadNotificationCount: Int { notifications.count }

    /// Records each confirmed completion once for this window's retained discussion sessions.
    func recordCompletion(_ run: AgentRun, outcome: AgentActionOutcome, session: ConversationSession) {
        guard run.status == .completed, run.conversationId == session.saved.conversationId,
              run.specificationId == session.saved.specificationId,
              sessions[session.id] === session, observedCompletionIDs.insert(run.runId).inserted else { return }
        guard session.visibleEditorCount == 0 else { return }
        notifications.insert(AgentCompletionNotification(
            id: run.runId, draftID: session.id, specificationID: session.saved.specificationId,
            title: session.title.isEmpty ? "Untitled discussion" : session.title,
            detail: outcome.action.intent == .prepareWorkerRequest ? "Worker request ready"
                : outcome.action.intent == .answer ? "Agent finished answering"
                : outcome.proposal == nil ? "Agent finished · No changes suggested" : "Solution ready to review"
        ), at: 0)
    }

    /// Opening any shared editor dismisses all results belonging to that discussion.
    func clearNotifications(for draftID: String) {
        notifications.removeAll { $0.draftID == draftID }
    }

    /// Clears the inbox without forgetting which completions were already observed.
    func clearAllNotifications() {
        notifications.removeAll()
    }

    /// Reports live runs already represented by retained native discussions for project-close presentation.
    func hasActiveAgentRuns(specificationIDs: Set<String>) -> Bool {
        sessions.values.contains {
            specificationIDs.contains($0.saved.specificationId) && $0.agent.hasActiveRun
        }
    }

    /// Quitting is the only lifecycle path that deliberately stops active providers before draft flushing.
    func stopActiveAgentRuns() async {
        for session in sessions.values where session.agent.hasActiveRun {
            await session.agent.stopAll()
        }
    }

    func prepareToClose() async -> Bool {
        isClosing = true
        for session in sessions.values { session.beginClosing() }
        let creations = Array(pendingCreations.values)
        for creation in creations { _ = await creation.task.value }
        for task in Array(resolutionTasks.values) { await task.value }
        var savedAll = await agentSettings.prepareEditingActivitiesToClose()
        for session in sessions.values {
            if !(await session.prepareToClose()) { savedAll = false }
        }
        return savedAll
    }

    func cancelClose() {
        agentSettings.cancelEditingActivitiesClosing()
        isClosing = false
        for session in sessions.values where !suspendedSpecifications.contains(session.saved.specificationId) {
            session.cancelClose()
        }
    }

    /// Freezes every presentation before awaiting work that was already admitted.
    /// Failure leaves input intact; the caller restores editing with cancelRemoval.
    func prepareToRemove(specificationIDs: Set<String>) async -> Bool {
        guard !hasActiveAgentRuns(specificationIDs: specificationIDs) else {
            failure = "Stop this project's active Codex Ask before closing it."
            return false
        }
        suspendedSpecifications.formUnion(specificationIDs)
        for id in specificationIDs { loadGenerations[id, default: 0] &+= 1 }
        for session in sessions.values where specificationIDs.contains(session.saved.specificationId) {
            session.beginClosing()
        }
        let creations = pendingCreations.values.filter { specificationIDs.contains($0.specificationID) }
        for creation in creations { _ = await creation.task.value }
        for id in specificationIDs { await resolutionTasks[id]?.value }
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
        for id in affectedIDs {
            detachedWindows[id]?.window.close()
            sessions[id]?.review.closeWindow()
        }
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
            // Activity can move a previous cursor. Rescan to the first page with unseen
            // drafts so a reply or first submission cannot skip an older discussion.
            var cursor = ""
            var page: [Draft]
            repeat {
                page = try await workbench.listDrafts(specificationId: specificationID, afterId: cursor)
                guard generation == loadGenerations[specificationID, default: 0],
                      !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
                if let last = page.last { cursor = last.id }
            } while nextPage && page.count == 50 && page.allSatisfy({ sessions[$0.id] != nil })
            guard generation == loadGenerations[specificationID, default: 0],
                  !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
            for draft in page where sessions[draft.id] == nil {
                let session = makeSession(draft)
                sessions[draft.id] = session
                // Observe active runs even when their discussion has never had a mounted editor.
                if let conversationID = draft.conversationId {
                    await session.agent.load(conversationID: conversationID)
                    await session.review.load(conversationID: conversationID)
                    await session.refreshConversationTitle()
                    guard generation == loadGenerations[specificationID, default: 0],
                          !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
                }
            }
            let existing = draftIDs[specificationID] ?? []
            loadedSpecifications.insert(specificationID)
            draftIDs[specificationID] = existing + page.map(\.id).filter { !existing.contains($0) }
            hasMoreDrafts[specificationID] = page.count == 50
            reorderDiscussions(specificationID: specificationID)
            if selectedDraftIDs[specificationID] == nil { selectedDraftIDs[specificationID] = page.first?.id }
        } catch {
            guard generation == loadGenerations[specificationID, default: 0] else { return }
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Loads the bounded persisted thread summaries used for scope and state filtering.
    func loadDiscussionSummaries(specificationID: String) async {
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
        discussionLoadGenerations[specificationID, default: 0] &+= 1
        let generation = discussionLoadGenerations[specificationID, default: 0]
        do {
            async let globals = workbench.listDiscussions(
                specificationId: specificationID, scope: .global, after: 0
            )
            async let inlines = workbench.listDiscussions(
                specificationId: specificationID, scope: .inline, after: 0
            )
            let (globalSummaries, inlineSummaries) = try await (globals, inlines)
            let summaries = globalSummaries + inlineSummaries
            guard generation == discussionLoadGenerations[specificationID, default: 0],
                  !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
            for summary in summaries { discussionSummaries[summary.id] = summary }
            reorderDiscussions(specificationID: specificationID)
            failure = nil
        } catch {
            guard generation == discussionLoadGenerations[specificationID, default: 0] else { return }
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Resolves all posted open discussions in the selected scope, including unloaded pages.
    /// Captured versions commit together; concurrent changes leave the entire set unchanged.
    func resolveAll(specificationID: String, scope: DiscussionScope) async {
        guard !isClosing, !suspendedSpecifications.contains(specificationID),
              resolutionTasks[specificationID] == nil else { return }
        resolvingSpecificationIDs.insert(specificationID)
        let task = Task { [self] in
            defer {
                resolvingSpecificationIDs.remove(specificationID)
                resolutionTasks[specificationID] = nil
            }
            do {
                var targets: [ResolutionTarget] = []
                var cursor: Int64 = 0
                var page: [Conversation]
                repeat {
                    page = try await workbench.listDiscussions(
                        specificationId: specificationID, scope: scope, after: cursor
                    )
                    targets += page.filter { !$0.resolved }.map {
                        ResolutionTarget(conversationId: $0.id, messageVersion: $0.messageVersion,
                                         resolutionVersion: $0.resolutionVersion)
                    }
                    if let last = page.last { cursor = last.ordinal }
                } while page.count == 50
                guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
                let resolved = try await workbench.resolveDiscussions(
                    specificationId: specificationID, scope: scope, targets: targets
                )
                discussionLoadGenerations[specificationID, default: 0] &+= 1
                for updated in resolved {
                    if let current = discussionSummaries[updated.id] {
                        if current.messageVersion <= updated.messageVersion,
                           current.resolutionVersion <= updated.resolutionVersion {
                            var receipt = updated
                            receipt.readMessageVersion = max(current.readMessageVersion, updated.readMessageVersion)
                            discussionSummaries[updated.id] = receipt
                        }
                    } else {
                        discussionSummaries[updated.id] = updated
                    }
                    for session in sessions.values where session.saved.conversationId == updated.id {
                        session.applyResolutionReceipt(updated)
                    }
                }
                activityDidChange()
                failure = nil
            } catch {
                failure = "Discussions were not resolved: \(WorkbenchErrorPresentation.describe(error))"
            }
        }
        resolutionTasks[specificationID] = task
        await task.value
    }

    /// Refreshes only immutable/current anchor metadata for loaded inline sessions.
    func refreshInlineAnchors(specificationID: String) async {
        for id in draftIDs[specificationID] ?? [] {
            guard let session = sessions[id], session.saved.scope == .inline else { continue }
            await session.loadAnchor()
        }
    }

    func summary(for conversationID: String?) -> Conversation? {
        guard let conversationID else { return nil }
        return discussionSummaries[conversationID]
    }

    /// Sorts posted discussions by core-owned message order while retaining new composers
    /// above them and preserving stable ties. Selection and transcript state use draft IDs.
    private func reorderDiscussions(specificationID: String) {
        let ids = draftIDs[specificationID] ?? []
        let ordered = ids.enumerated().sorted { left, right in
            guard let lhs = sessions[left.element], let rhs = sessions[right.element] else {
                return left.offset < right.offset
            }
            let leftUnposted = lhs.saved.conversationId == nil
            let rightUnposted = rhs.saved.conversationId == nil
            if leftUnposted != rightUnposted { return leftUnposted }
            let leftActivity = summary(for: lhs.saved.conversationId)?.latestMessageOrdinal
            let rightActivity = summary(for: rhs.saved.conversationId)?.latestMessageOrdinal
            if leftActivity != rightActivity {
                if let leftActivity, let rightActivity { return leftActivity > rightActivity }
                return leftActivity != nil
            }
            return left.offset < right.offset
        }.map(\.element)
        if ordered != ids { draftIDs[specificationID] = ordered }
    }

    /// Selects one retained composer then acknowledges only its observed message version as read.
    func selectDiscussion(specificationID: String, draftID: String, refreshMessages: Bool = true) {
        guard let session = sessions[draftID], session.saved.specificationId == specificationID else { return }
        selectedDraftIDs[specificationID] = draftID
        Task {
            if refreshMessages {
                await session.loadMessages(after: session.pageAfter)
            } else {
                await session.ensureMessagesLoaded(after: session.pageAfter)
            }
            guard sessions[session.id] === session, let observed = session.conversation else { return }
            do {
                let updated = try await workbench.markConversationRead(
                    conversationId: observed.id, observedMessageVersion: observed.messageVersion
                )
                guard sessions[session.id] === session else { return }
                session.applyReadReceipt(updated)
                discussionSummaries[updated.id] = updated
                failure = nil
            } catch {
                guard sessions[session.id] === session else { return }
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }

    func newDiscussion(
        snapshot: DocumentSnapshot,
        range: NSRange,
        kind: DiscussionAnchorKind = .passage
    ) async -> String? {
        await createDraft(specificationID: snapshot.specificationId) { [workbench] in
            try await workbench.startInlineDiscussionDraft(
                request: InlineDiscussionDraftRequest(
                    specificationId: snapshot.specificationId,
                    draftId: UUID().uuidString,
                    relativePath: snapshot.relativePath,
                    expectedRevision: snapshot.revision,
                    startUtf16: UInt64(range.location),
                    endUtf16: UInt64(NSMaxRange(range)),
                    kind: kind
                )
            )
        }
    }

    /// Creates an unsubmitted specification-wide discussion that gains its durable conversation on first message.
    func newGlobalDiscussion(specificationID: String) async -> String? {
        await createDraft(specificationID: specificationID) { [workbench] in
            try await workbench.startChatDraft(
                specificationId: specificationID, draftId: UUID().uuidString
            )
        }
    }

    /// Drains one shared session before the core previews and token-checks its exact deletion scope.
    func requestDeletion(of session: ConversationSession) {
        Task { [weak self, weak session] in
            guard let self, let session else { return }
            await self.delete(session)
        }
    }

    /// Reconciles retired drafts; discarding any newer unsaved input still requires confirmation.
    func delete(_ session: ConversationSession,
                confirm: @MainActor (DiscussionDeletion) async -> Bool = { await $0.confirm() }) async {
        guard sessions[session.id] === session,
              !deletingDraftIDs.contains(session.id),
              !isClosing,
              !suspendedSpecifications.contains(session.saved.specificationId) else { return }
        deletingDraftIDs.insert(session.id)
        defer { deletingDraftIDs.remove(session.id) }
        let specificationID = session.saved.specificationId
        let affected = deletionSessions(for: session)
        guard !affected.contains(where: { $0.agent.hasActiveRun }) else {
            reportDeletionFailure("Stop this discussion's active Codex Ask before deleting it.", to: session)
            return
        }
        affected.forEach { $0.beginClosing() }
        var savedAll = true
        for affectedSession in affected {
            if !(await affectedSession.prepareToClose()) { savedAll = false }
        }
        guard sessions[session.id] === session else { return }
        guard !affected.contains(where: { $0.agent.hasActiveRun }) else {
            affected.forEach { $0.cancelClose() }
            reportDeletionFailure("Stop this discussion's active Codex Ask before deleting it.", to: session)
            return
        }
        do {
            guard savedAll else {
                throw WorkbenchError.conflict("Discussion changes could not be saved. Delete was cancelled.")
            }
            if let conversationID = session.saved.conversationId {
                let preview = try await workbench.previewDiscussionDeletion(conversationId: conversationID)
                guard preview.specificationId == specificationID else {
                    affected.forEach { $0.cancelClose() }
                    reportDeletionFailure("Deletion preview did not match this specification.", to: session)
                    return
                }
                guard await confirm(.discussion(preview)) else {
                    affected.forEach { $0.cancelClose() }
                    return
                }
                try await deleteConfirmedDiscussion(of: session, preview: preview)
            } else {
                let preview = try await workbench.previewDraftDeletion(draftId: session.id)
                guard preview.specificationId == specificationID, preview.draftId == session.id else {
                    affected.forEach { $0.cancelClose() }
                    reportDeletionFailure("Deletion preview did not match this draft.", to: session)
                    return
                }
                guard await confirm(.draft(preview)) else {
                    affected.forEach { $0.cancelClose() }
                    return
                }
                try await deleteConfirmedDraft(of: session, preview: preview)
            }
        } catch {
            guard sessions[session.id] === session else { return }
            let deletionFailure = WorkbenchErrorPresentation.describe(error)
            do {
                if try await workbench.isDraftDeleted(draftId: session.id) {
                    if !savedAll || affected.contains(where: { $0.hasUnsavedInput }),
                       !(await confirm(.alreadyDeleted(session.saved))) {
                        affected.forEach { $0.cancelClose() }
                        return
                    }
                    completeDeletion(of: session)
                    return
                }
            } catch {
                affected.forEach { $0.cancelClose() }
                reportDeletionFailure("Deletion state could not be verified: \(WorkbenchErrorPresentation.describe(error))", to: session)
                return
            }
            affected.forEach { $0.cancelClose() }
            reportDeletionFailure("Discussion was not deleted: \(deletionFailure)", to: session)
        }
    }

    private func deletionSessions(for session: ConversationSession) -> [ConversationSession] {
        sessions.values.filter {
            $0.id == session.id || ($0.saved.conversationId != nil && $0.saved.conversationId == session.saved.conversationId)
        }
    }

    private func reportDeletionFailure(_ message: String, to session: ConversationSession) {
        failure = message
        session.failure = message
    }

    /// Completes an already confirmed conversation deletion using the exact core-issued optimistic token.
    func deleteConfirmedDiscussion(of session: ConversationSession, preview: DiscussionDeletionPreview) async throws {
        guard sessions[session.id] === session,
              preview.specificationId == session.saved.specificationId,
              preview.conversationId == session.saved.conversationId else {
            throw WorkbenchError.conflict("Deletion preview no longer matches this discussion.")
        }
        try await workbench.deleteDiscussion(
            conversationId: preview.conversationId,
            expectedRevisionToken: preview.revisionToken
        )
        completeDeletion(of: session)
    }

    /// Completes an already confirmed unposted-draft deletion using the exact core-issued optimistic token.
    func deleteConfirmedDraft(of session: ConversationSession, preview: DraftDeletionPreview) async throws {
        guard sessions[session.id] === session,
              session.saved.conversationId == nil,
              preview.specificationId == session.saved.specificationId,
              preview.draftId == session.id else {
            throw WorkbenchError.conflict("Deletion preview no longer matches this draft.")
        }
        try await workbench.deleteDraft(draftId: preview.draftId, expectedRevisionToken: preview.revisionToken)
        completeDeletion(of: session)
    }

    private func completeDeletion(of session: ConversationSession) {
        let specificationID = session.saved.specificationId
        let deletedSessions = deletionSessions(for: session)
        let deletedIDs = deletedSessions.map(\.id)
        loadGenerations[specificationID, default: 0] &+= 1
        discussionLoadGenerations[specificationID, default: 0] &+= 1
        loadedSpecifications.remove(specificationID)
        hasMoreDrafts[specificationID] = false
        for id in deletedIDs {
            sessions[id]?.completeDeletion()
            detachedWindows[id]?.closeForDeletion()
            detachedWindows.removeValue(forKey: id)
            sessions[id]?.review.closeWindow()
            sessions.removeValue(forKey: id)
        }
        notifications.removeAll { deletedIDs.contains($0.draftID) }
        draftIDs[specificationID]?.removeAll { deletedIDs.contains($0) }
        if let selectedID = selectedDraftIDs[specificationID], deletedIDs.contains(selectedID) {
            selectedDraftIDs[specificationID] = nil
        }
        if let conversationID = session.saved.conversationId { discussionSummaries.removeValue(forKey: conversationID) }
        for deletedSession in deletedSessions { didDelete(deletedSession) }
        failure = nil
    }

    private func createDraft(specificationID: String, create: @escaping @MainActor () async throws -> Draft) async -> String? {
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return nil }
        let requestID = UUID()
        let task = Task { () -> String? in
            do {
                let draft = try await create()
                let session = makeSession(draft)
                if session.composerMode != newDiscussionMode { session.composerMode = newDiscussionMode }
                if isClosing || suspendedSpecifications.contains(specificationID) { session.beginClosing() }
                sessions[draft.id] = session
                draftIDs[specificationID, default: []].insert(draft.id, at: 0)
                return draft.id
            } catch {
                failure = WorkbenchErrorPresentation.describe(error)
                return nil
            }
        }
        pendingCreations[requestID] = (specificationID, task)
        let draftID = await task.value
        pendingCreations[requestID] = nil
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return nil }
        return draftID
    }

    /// Flushes an abandoned empty composer before removing its checked live identity.
    /// Posted discussions and drafts still displayed in another editor remain available.
    func discardEmptyDraft(_ session: ConversationSession) async {
        guard sessions[session.id] === session, session.visibleEditorCount == 0,
              session.isEmptyUnpostedDraft, !session.isClosing,
              !deletingDraftIDs.contains(session.id) else { return }
        deletingDraftIDs.insert(session.id)
        defer { deletingDraftIDs.remove(session.id) }
        guard await session.prepareToClose() else {
            session.cancelClose()
            return
        }
        guard session.visibleEditorCount == 0, session.isEmptyUnpostedDraft else {
            session.cancelClose()
            return
        }
        do {
            let preview = try await workbench.previewDraftDeletion(draftId: session.id)
            guard session.visibleEditorCount == 0 else {
                session.cancelClose()
                return
            }
            try await deleteConfirmedDraft(of: session, preview: preview)
        } catch {
            session.cancelClose()
            reportDeletionFailure("Empty draft was not removed: \(WorkbenchErrorPresentation.describe(error))", to: session)
        }
    }

    private func makeSession(_ draft: Draft) -> ConversationSession {
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: agentSettings,
                                          sourceDidChange: sourceDidChange)
        session.composerModeDidChange = { [weak self] mode in
            self?.newDiscussionMode = mode
        }
        session.conversationDidChange = { [weak self] updated in
            guard let self else { return }
            let previous = self.discussionSummaries[updated.id]
            self.discussionSummaries[updated.id] = updated
            self.reorderDiscussions(specificationID: updated.specificationId)
            if previous?.messageVersion != updated.messageVersion || previous?.resolutionVersion != updated.resolutionVersion {
                self.activityDidChange()
            }
        }
        session.openReference = { [weak self] specificationID, reference in
            guard let self else { throw CancellationError() }
            try await self.openReference(specificationID, reference)
        }
        session.agent.didComplete = { [weak self, weak session] run, outcome in
            guard let self, let session else { return }
            Task { @MainActor in
                await session.loadMessages(after: session.pageAfter)
                if let proposal = outcome.proposal, proposal.status == .accepted {
                    self.sourceDidChange(proposal.specificationId, Set(proposal.affectedPaths))
                }
                if let updated = session.conversation {
                    self.discussionSummaries[updated.id] = updated
                }
                self.recordCompletion(run, outcome: outcome, session: session)
            }
        }
        session.deletionRequested = { [weak self, weak session] in
            guard let self, let session else { return }
            self.requestDeletion(of: session)
        }
        session.editorOpened = { [weak self, weak session] in
            guard let self, let session else { return }
            self.clearNotifications(for: session.id)
        }
        session.lastEditorClosed = { [weak self, weak session] in
            Task { @MainActor in
                // Allow a replacement presentation to register before retiring the shared draft.
                await Task.yield()
                guard let self, let session else { return }
                await self.discardEmptyDraft(session)
            }
        }
        return session
    }
}
