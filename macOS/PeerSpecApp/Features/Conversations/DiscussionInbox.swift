import SwiftUI

/// Main-actor presentation of core-owned catalog groups and durable replies. A notice during a
/// read requests another snapshot; opening Home never starts a provider or scans source.
@MainActor
final class DiscussionInbox: ObservableObject {
    private let workbench: Workbench
    @Published private(set) var items: [InboxDiscussion] = []
    @Published private(set) var replies: [InboxDiscussion] = []
    @Published private(set) var waitingCount: UInt64 = 0
    @Published private(set) var workingCount: UInt64 = 0
    @Published private(set) var hasMore = false
    @Published private(set) var failure: String?
    private var pages = 1
    private lazy var refresh = CoalescedRefresh { [weak self] in await self?.read() }

    init(workbench: Workbench, changes: WorkbenchChanges) {
        self.workbench = workbench
        changes.observe(owner: self, ChangeHandlers(
            catalog: { [weak self] in self?.requestRefresh() },
            conversation: { [weak self] _ in self?.requestRefresh() },
            run: { [weak self] _ in self?.requestRefresh() },
            editing: { [weak self] _ in self?.requestRefresh() },
            discussionGroup: { [weak self] _, _ in self?.requestRefresh() },
            resync: { [weak self] in self?.requestRefresh() }
        ))
    }

    var waiting: [InboxDiscussion] { items.filter { $0.group == .needsInput || $0.group == .readyForReview } }
    var working: [InboxDiscussion] { items.filter { $0.group == .working } }
    var title: String {
        if waitingCount > 0 { return "\(waitingCount) need you" }
        if workingCount > 0 { return "Working (\(workingCount))" }
        return "Agent status"
    }
    func requestRefresh() { refresh.request() }
    func stop() { refresh.cancel() }
    func loadMore() { pages += 1; requestRefresh() }

    private func read() async {
        do {
            async let bell = workbench.bell(limit: 100)
            var loaded: [InboxDiscussion] = []
            var cursor: String?
            var latest: InboxPage?
            for _ in 0..<pages {
                let page = try await workbench.discussionInbox(cursor: cursor)
                try Task.checkCancellation()
                loaded += page.items
                latest = page
                cursor = page.nextCursor
                if !page.hasMore { break }
            }
            let readBell = try await bell
            try Task.checkCancellation()
            guard let latest else { throw WorkbenchError.unavailable("The discussion inbox returned no page.") }
            items = loaded
            waitingCount = latest.waitingForYouCount
            workingCount = latest.workingCount
            hasMore = latest.hasMore
            replies = readBell.items.filter { $0.hasUnreadAgentReply && $0.group != .needsInput && $0.group != .readyForReview }
            failure = nil
        } catch {
            guard !WorkbenchErrorPresentation.isCancellation(error) else { return }
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    /// Stops the active turns of the explicitly chosen discussion; queued work stays under its
    /// core-owned queue controls. A row moving while this read runs cannot stop another discussion.
    func stopDiscussion(_ row: InboxDiscussion) async {
        do {
            let runs = try await workbench.listAgentRuns(conversationId: row.conversationId)
            for run in runs where run.status.isActive { _ = try await workbench.stopAgent(runId: run.runId) }
            requestRefresh()
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
    }

    /// Captures the versions from the displayed reply rows before awaiting the core.
    func markRepliesRead() async {
        let targets = replies.map { DiscussionReadTarget(conversationId: $0.conversationId, messageVersion: $0.messageVersion) }
        do { try await workbench.markDiscussionsRead(targets: targets); requestRefresh() }
        catch { failure = WorkbenchErrorPresentation.describe(error) }
    }
}

extension InboxDiscussion {
    var statusLabel: String {
        switch group {
        case .needsInput: "Needs you"
        case .readyForReview: "Ready for review"
        case .working: "Working"
        case .unread: "Unread"
        case .recent: "Recent"
        case .none: "Resolved"
        }
    }
}

/// Shared Home and status row wording; navigation occurs only after explicit activation.
struct InboxDiscussionRow: View {
    let row: InboxDiscussion
    let open: @MainActor () -> Void
    var body: some View {
        Button(action: open) {
            HStack(alignment: .top, spacing: 8) {
                Image(systemName: row.scope == .inline ? "text.bubble" : "bubble.left.and.bubble.right")
                VStack(alignment: .leading, spacing: 3) {
                    Text(row.title.isEmpty ? "Untitled discussion" : row.title).lineLimit(1)
                    Text([row.specificationTitle ?? row.projectTitle, row.statusLabel].compactMap { $0 }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    if let preview = row.preview {
                        Text("\(preview.author.attributionLabel(person: preview.person)): \(preview.text)")
                            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    if row.specificationId == nil { Text("Project discussion · Desktop app required").font(.caption).foregroundStyle(.secondary) }
                }
                Spacer(minLength: 0)
                if row.isUnread { Circle().fill(.blue).frame(width: 7, height: 7).accessibilityLabel("Unread") }
            }.contentShape(Rectangle())
        }.buttonStyle(.plain)
        .accessibilityIdentifier("inbox-discussion-\(row.conversationId)")
    }
}

/// A calm native start page driven by the cross-catalog inbox, without a transient composer.
struct WorkbenchHome: View {
    @ObservedObject var model: WorkbenchViewModel
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                Text("Peer Spec").font(.largeTitle)
                Button("New specification…", systemImage: "doc.badge.plus") { model.showCreation() }
                    .disabled(!model.canStartCreation)
                if let inbox = model.discussionInbox { HomeWaiting(inbox: inbox, model: model) }
            }.padding(32).frame(maxWidth: 700, alignment: .leading).frame(maxWidth: .infinity)
        }.accessibilityIdentifier("workbench-home")
    }
}

/// Home expands only on request and continues through core-issued inbox pages.
private struct HomeWaiting: View {
    @ObservedObject var inbox: DiscussionInbox
    @ObservedObject var model: WorkbenchViewModel
    @State private var showAll = false
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let failure = inbox.failure { InlineNotice(message: failure) }
            if inbox.waitingCount > 0 {
                Text("Waiting for you (\(inbox.waitingCount))").font(.headline)
                ForEach(Array((showAll ? inbox.waiting : Array(inbox.waiting.prefix(5)))), id: \.conversationId) { row in
                    InboxDiscussionRow(row: row) { Task { await model.openInboxDiscussion(row) } }
                }
                if !showAll && inbox.waitingCount > 5 {
                    Button("Show all \(inbox.waitingCount)") { showAll = true }
                }
                if showAll && inbox.hasMore && UInt64(inbox.waiting.count) < inbox.waitingCount {
                    Button("More discussions") { inbox.loadMore() }
                }
            }
        }
    }
}

/// One durable status replaces session-only notifications; queue history stays reachable here.
struct NativeAgentStatus: View {
    @ObservedObject var inbox: DiscussionInbox
    @ObservedObject var model: WorkbenchViewModel
    @State private var presented = false
    var body: some View {
        Button { presented.toggle() } label: {
            Label(inbox.title, systemImage: inbox.waitingCount > 0 ? "exclamationmark.bubble" : "sparkles")
        }
        .help("Agent status and edit history")
        .accessibilityIdentifier("native-agent-status")
        .popover(isPresented: $presented) {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(inbox.title).font(.headline)
                    if let failure = inbox.failure { InlineNotice(message: failure) }
                    statusRows("Waiting for you", rows: inbox.waiting)
                    statusRows("Working", rows: inbox.working)
                    statusRows("Replies", rows: inbox.replies)
                    if !inbox.replies.isEmpty { Button("Mark replies read") { Task { await inbox.markRepliesRead() } } }
                    if inbox.hasMore { Button("More discussions") { inbox.loadMore() } }
                    if let specification = model.selectedSpecification, let settings = model.conversations?.agentSettings {
                        Divider()
                        HStack {
                            Text("Edit history").font(.headline)
                            EditingActivityButton(activity: settings.editingActivity(for: specification.id))
                        }
                    }
                }.padding(16).frame(width: 340, alignment: .leading)
            }.frame(maxHeight: 520)
        }
    }
    @ViewBuilder private func statusRows(_ title: String, rows: [InboxDiscussion]) -> some View {
        if !rows.isEmpty {
            Text(title).font(.subheadline).foregroundStyle(.secondary)
            ForEach(rows, id: \.conversationId) { row in
                HStack {
                    InboxDiscussionRow(row: row) {
                        presented = false
                        Task { await model.openInboxDiscussion(row) }
                    }
                    if row.group == .working {
                        Button("Stop") { Task { await inbox.stopDiscussion(row) } }
                            .help("Stop this discussion's active agent turn")
                    }
                }
            }
        }
    }
}
