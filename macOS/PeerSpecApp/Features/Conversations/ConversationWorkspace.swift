import SwiftUI

/// One list of a specification's posted discussions as the core serves it: a scope and a filter, always
/// latest activity first.
struct DiscussionListKey: Hashable {
    let specificationID: String
    let scope: DiscussionScope
    let filter: DiscussionListFilter
}

/// The loaded pages of one core discussion list. Order, filtering and paging are the core's; the page size is
/// not known here.
struct DiscussionListing {
    var conversationIDs: [String]
    var hasMore: Bool
    var pageCount: Int
}

extension Conversation {
    /// The persisted state a discussion summary carries, which is the whole of it.
    init(_ summary: DiscussionSummary) {
        self.init(
            scope: summary.scope, readMessageVersion: summary.readMessageVersion, id: summary.id,
            specificationId: summary.specificationId, title: summary.title, ordinal: summary.ordinal,
            messageVersion: summary.messageVersion, resolutionVersion: summary.resolutionVersion,
            resolved: summary.resolved, latestMessageOrdinal: summary.latestMessageOrdinal
        )
    }
}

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
    /// Core-owned group labels retained alongside loaded navigator snapshots.
    @Published private(set) var discussionGroups: [String: DiscussionGroup] = [:]
    /// The core's lists of posted discussions, by specification, scope and filter. A list holds only the pages
    /// shown so far.
    @Published private(set) var discussionListings: [DiscussionListKey: DiscussionListing] = [:]
    /// Discussions with messages beyond the version the person last read, as the core reports them.
    @Published private(set) var unreadConversationIDs: Set<String> = []
    /// Discussions first seen through a session rather than through a core list. They stay among the composers
    /// until the next read of the lists, so a first post does not vanish from the navigator for a moment.
    @Published private(set) var awaitingListing: Set<String> = []
    @Published var failure: String?
    @Published var selectedDraftIDs: [String: String] = [:]
    @Published private(set) var isClosing = false
    @Published private(set) var resolvingSpecificationIDs: Set<String> = []
    private var resolutionTasks: [String: Task<Void, Never>] = [:]
    private var loadedSpecifications: Set<String> = []
    private var loading: Set<String> = []
    private var detachedWindows: [String: DetachedConversationWindow] = [:]
    @Published private(set) var suspendedSpecifications: Set<String> = []
    private var pendingCreations: [UUID: (specificationID: String, task: Task<String?, Never>)] = [:]
    private var loadGenerations: [String: UInt64] = [:]
    private var listingGenerations: [DiscussionListKey: UInt64] = [:]
    private var listingRefreshes: [String: CoalescedRefresh] = [:]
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
        changes.observe(owner: self, ChangeHandlers(
            discussionGroup: { [weak self] _, specificationID in
                guard let self else { return }
                for id in self.loadedSpecifications where specificationID == nil || specificationID == id {
                    self.requestListingRefresh(specificationID: id)
                }
            },
            resync: { [weak self] in
                guard let self else { return }
                for id in self.loadedSpecifications { self.requestListingRefresh(specificationID: id) }
            }
        ))
        agentSettings.openEditingOrigin = { [weak self] id in guard let self else { throw WorkbenchError.unavailable("Originating workspace is closed.") }; try await self.showEditingOrigin(conversationID: id) }
    }

    /// Opens the originating shared chat in its own native window without moving the document reader.
    func showEditingOrigin(conversationID: String) async throws {
        let session = try await retainDiscussion(conversationID: conversationID)
        if let navigateToEditingOrigin { try await navigateToEditingOrigin(session) }
        else { detach(session) }
    }

    /// Retains a posted discussion and its current agent, proposal and anchor evidence without navigation
    /// or a read receipt. Resolved discussions remain available for outstanding proposal review.
    func retainDiscussion(conversationID: String) async throws -> ConversationSession {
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
        return session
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

    /// Loads a specification's composers and the first page of its posted discussions in each scope. The
    /// discussions arrive ordered by the core; other filters and later pages are read with `loadDiscussions`
    /// and `loadMoreDiscussions`.
    func load(specificationID: String) async {
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
        guard !loadedSpecifications.contains(specificationID) else { return }
        guard !loading.contains(specificationID) else { return }
        loading.insert(specificationID)
        let generation = loadGenerations[specificationID, default: 0]
        defer { loading.remove(specificationID) }
        do {
            try await retainUnpostedComposers(specificationID: specificationID, generation: generation)
            for scope in [DiscussionScope.global, .inline] {
                try await readListing(
                    DiscussionListKey(specificationID: specificationID, scope: scope, filter: .all), pages: 1)
            }
            guard isCurrent(specificationID, generation) else { return }
            loadedSpecifications.insert(specificationID)
            if selectedDraftIDs[specificationID] == nil {
                selectedDraftIDs[specificationID] = defaultSelection(specificationID: specificationID)
            }
        } catch {
            guard generation == loadGenerations[specificationID, default: 0] else { return }
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Reads the first page of one core list, replacing what it showed, so a changed scope or filter starts
    /// from the core's current order.
    func loadDiscussions(specificationID: String, scope: DiscussionScope, filter: DiscussionListFilter) async {
        await showListing(DiscussionListKey(specificationID: specificationID, scope: scope, filter: filter), pages: 1)
    }

    /// Reads one more page of a core list, continuing from the pages already shown.
    func loadMoreDiscussions(specificationID: String, scope: DiscussionScope, filter: DiscussionListFilter) async {
        let key = DiscussionListKey(specificationID: specificationID, scope: scope, filter: filter)
        await showListing(key, pages: (discussionListings[key]?.pageCount ?? 0) + 1)
    }

    /// Whether the core has discussions beyond the pages of this list that are shown.
    func hasMoreDiscussions(specificationID: String, scope: DiscussionScope, filter: DiscussionListFilter) -> Bool {
        discussionListings[DiscussionListKey(specificationID: specificationID, scope: scope, filter: filter)]?.hasMore == true
    }

    /// Reads again every list of the specification that is shown, keeping the pages already loaded, so order,
    /// filtering and unread state follow what changed. A list that was never loaded stays unloaded.
    func loadDiscussionSummaries(specificationID: String) async {
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
        for key in discussionListings.keys where key.specificationID == specificationID {
            guard await showListing(key, pages: discussionListings[key]?.pageCount ?? 1) else { return }
        }
        awaitingListing = awaitingListing.filter { discussionSummaries[$0]?.specificationId != specificationID }
    }

    /// Reads the lists of a specification once however many changes arrive while a read runs.
    private func requestListingRefresh(specificationID: String) {
        let refresh = listingRefreshes[specificationID] ?? CoalescedRefresh { [weak self] in
            await self?.loadDiscussionSummaries(specificationID: specificationID)
        }
        listingRefreshes[specificationID] = refresh
        refresh.request()
    }

    /// Whether a read started for `generation` still belongs to a specification that is open and not closing.
    private func isCurrent(_ specificationID: String, _ generation: UInt64) -> Bool {
        generation == loadGenerations[specificationID, default: 0]
            && !isClosing && !suspendedSpecifications.contains(specificationID)
    }

    /// Reads a list and shows a failure instead of throwing it. Returns whether the read completed.
    @discardableResult
    private func showListing(_ key: DiscussionListKey, pages: Int) async -> Bool {
        do {
            try await readListing(key, pages: pages)
            failure = nil
            return true
        } catch {
            failure = WorkbenchErrorPresentation.describe(error)
            return false
        }
    }

    /// Reads `pages` pages of one core list from its start and retains a session for every discussion on them.
    /// A newer read of the same list, a deletion or a closing project supersedes it.
    private func readListing(_ key: DiscussionListKey, pages: Int) async throws {
        let specificationID = key.specificationID
        guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
        listingGenerations[key, default: 0] &+= 1
        let listingGeneration = listingGenerations[key, default: 0]
        let generation = loadGenerations[specificationID, default: 0]
        var items: [DiscussionSummary] = []
        var cursor: String?
        var read = 0
        var hasMore = false
        repeat {
            let page = try await workbench.discussionSummaries(
                specificationId: specificationID, scope: key.scope, filter: key.filter,
                sort: .latestActivity, cursor: cursor)
            read += 1
            items += page.items
            cursor = page.nextCursor
            hasMore = page.hasMore
        } while hasMore && read < pages
        guard isCurrent(specificationID, generation), listingGenerations[key] == listingGeneration else { return }
        for summary in items {
            discussionSummaries[summary.id] = Conversation(summary)
            discussionGroups[summary.id] = summary.group
            if summary.isUnread { unreadConversationIDs.insert(summary.id) } else { unreadConversationIDs.remove(summary.id) }
        }
        try await retainSessions(forConversations: items.map { $0.id }, specificationID: specificationID,
                                 generation: generation)
        guard isCurrent(specificationID, generation), listingGenerations[key] == listingGeneration else { return }
        discussionListings[key] = DiscussionListing(
            conversationIDs: items.map { $0.id }, hasMore: hasMore, pageCount: read)
        applyUnreadState()
    }

    /// Retains a session for each unposted composer. The core's composer list puts them before every posted
    /// discussion, so reading stops at the first page that reaches one.
    private func retainUnpostedComposers(specificationID: String, generation: UInt64) async throws {
        var cursor = ""
        while true {
            let page = try await workbench.listDrafts(specificationId: specificationID, afterId: cursor)
            guard isCurrent(specificationID, generation) else { return }
            guard let last = page.last else { return }
            cursor = last.id
            for draft in page where draft.conversationId == nil && sessions[draft.id] == nil {
                guard await retain(draft, specificationID: specificationID, generation: generation) else { return }
            }
            if last.conversationId != nil { return }
        }
    }

    /// The conversations among `ids` that no retained session shows yet.
    private func unretained(_ ids: Set<String>) -> Set<String> {
        ids.subtracting(sessions.values.compactMap { $0.saved.conversationId })
    }

    /// Retains the composers of the listed discussions that have none yet, with every other saved composer of the
    /// same discussions found beside them, so no saved input stays out of reach. The composer list is read from
    /// its start because activity moves its boundaries. A discussion without any composer gets a reply composer,
    /// as when its chat is opened from Activity.
    private func retainSessions(forConversations conversationIDs: [String], specificationID: String,
                                generation: UInt64) async throws {
        let listed = Set(conversationIDs)
        var cursor = ""
        while !unretained(listed).isEmpty {
            let page = try await workbench.listDrafts(specificationId: specificationID, afterId: cursor)
            guard isCurrent(specificationID, generation) else { return }
            guard let last = page.last else { break }
            cursor = last.id
            for draft in page where sessions[draft.id] == nil {
                if let conversationID = draft.conversationId, !listed.contains(conversationID) { continue }
                guard await retain(draft, specificationID: specificationID, generation: generation) else { return }
            }
        }
        for conversationID in conversationIDs where unretained([conversationID]).contains(conversationID) {
            let draft = try await workbench.startReplyDraft(conversationId: conversationID, draftId: UUID().uuidString)
            guard isCurrent(specificationID, generation) else { return }
            guard await retain(draft, specificationID: specificationID, generation: generation) else { return }
        }
    }

    /// Creates the session of one saved composer and observes its runs even when its discussion has never had a
    /// mounted editor. Returns false when the specification stopped being current while it loaded.
    private func retain(_ draft: Draft, specificationID: String, generation: UInt64) async -> Bool {
        let session = makeSession(draft)
        sessions[draft.id] = session
        if let conversationID = draft.conversationId {
            await session.agent.load(conversationID: conversationID)
            await session.review.load(conversationID: conversationID)
            await session.refreshConversationTitle()
            guard isCurrent(specificationID, generation) else { return false }
        }
        draftIDs[specificationID, default: []].append(draft.id)
        return true
    }

    /// The composer or discussion shown first when nothing is selected: an unposted composer, else the discussion
    /// with the newest message of either scope.
    private func defaultSelection(specificationID: String) -> String? {
        let retained = (draftIDs[specificationID] ?? []).compactMap { sessions[$0] }
        if let composer = retained.first(where: { $0.saved.conversationId == nil }) { return composer.id }
        var newest: ConversationSession?
        var newestOrdinal: Int64?
        for scope in [DiscussionScope.global, .inline] {
            let key = DiscussionListKey(specificationID: specificationID, scope: scope, filter: .all)
            guard let conversationID = discussionListings[key]?.conversationIDs.first,
                  let session = retained.first(where: { $0.saved.conversationId == conversationID }) else { continue }
            let ordinal = discussionSummaries[conversationID]?.latestMessageOrdinal
            if newest == nil || (ordinal ?? 0) > (newestOrdinal ?? 0) {
                newest = session
                newestOrdinal = ordinal
            }
        }
        return (newest ?? retained.first)?.id
    }

    /// The sessions a navigator shows for one core list: composers that are not discussions yet, then the listed
    /// discussions in the core's order. Composers belong to no core list, so only their own state places them.
    func displayedSessions(specificationID: String, scope: DiscussionScope, filter: DiscussionListFilter) -> [ConversationSession] {
        let retained = (draftIDs[specificationID] ?? []).compactMap { sessions[$0] }
        var shown = Set<String>()
        var result: [ConversationSession] = []
        for session in retained where session.saved.scope == scope && isComposerEntry(session, filter: filter) {
            if shown.insert(session.id).inserted { result.append(session) }
        }
        // Every saved composer of a listed discussion is shown, so none of them leaves unsent input out of sight.
        var byConversation: [String: [ConversationSession]] = [:]
        for session in retained {
            if let conversationID = session.saved.conversationId { byConversation[conversationID, default: []].append(session) }
        }
        let key = DiscussionListKey(specificationID: specificationID, scope: scope, filter: filter)
        for conversationID in discussionListings[key]?.conversationIDs ?? [] {
            for session in byConversation[conversationID] ?? [] where shown.insert(session.id).inserted {
                result.append(session)
            }
        }
        return result
    }

    /// Whether a composer with no listed discussion yet appears under a filter: new, so open and unresolved, and
    /// never unread. An inline composer is unattached while its passage has no verified current location.
    private func isComposerEntry(_ session: ConversationSession, filter: DiscussionListFilter) -> Bool {
        let isComposer = session.saved.conversationId.map { awaitingListing.contains($0) } ?? true
        guard isComposer else { return false }
        switch filter {
        case .all, .open:
            return true
        case .unattached:
            guard session.saved.scope == .inline, let anchor = session.anchor else { return false }
            if case .attached = anchor.attachment { return false }
            return true
        case .unread, .resolved:
            return false
        }
    }

    /// Gives every retained session the core's unread state of its discussion.
    private func applyUnreadState() {
        for session in sessions.values {
            session.applyUnread(session.saved.conversationId.map { unreadConversationIDs.contains($0) } ?? false)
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
                var cursor: String?
                var hasMore = false
                repeat {
                    let page = try await workbench.discussionSummaries(
                        specificationId: specificationID, scope: scope, filter: .open,
                        sort: .oldestCreated, cursor: cursor
                    )
                    targets += page.items.map {
                        ResolutionTarget(conversationId: $0.id, messageVersion: $0.messageVersion,
                                         resolutionVersion: $0.resolutionVersion)
                    }
                    cursor = page.nextCursor
                    hasMore = page.hasMore
                } while hasMore
                guard !isClosing, !suspendedSpecifications.contains(specificationID) else { return }
                let resolved = try await workbench.resolveDiscussions(
                    specificationId: specificationID, scope: scope, targets: targets
                )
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
                // Resolved discussions leave the core's open lists and change its unread state.
                await loadDiscussionSummaries(specificationID: specificationID)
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
                // The core decides what is unread, so its lists are read again after the acknowledgement.
                requestListingRefresh(specificationID: specificationID)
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
        loadedSpecifications.remove(specificationID)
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
        if let conversationID = session.saved.conversationId {
            discussionSummaries.removeValue(forKey: conversationID)
            unreadConversationIDs.remove(conversationID)
            awaitingListing.remove(conversationID)
            for key in discussionListings.keys where key.specificationID == specificationID {
                discussionListings[key]?.conversationIDs.removeAll { $0 == conversationID }
            }
        }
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
            if previous == nil { self.awaitingListing.insert(updated.id) }
            if previous?.messageVersion != updated.messageVersion || previous?.resolutionVersion != updated.resolutionVersion {
                self.activityDidChange()
            }
            // Order, filtering and unread state are the core's: read its lists again after a change to the
            // discussion's messages, resolution or read state, or when it was not listed before.
            if previous == nil || previous?.messageVersion != updated.messageVersion
                || previous?.resolutionVersion != updated.resolutionVersion
                || previous?.readMessageVersion != updated.readMessageVersion {
                self.requestListingRefresh(specificationID: updated.specificationId)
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
