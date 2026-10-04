import AppKit
import SwiftUI

/// Presents specification-scoped global and inline discussion navigation beside the active document.
struct DiscussionNavigator: View {
    @ObservedObject var workspace: ConversationWorkspace
    let specificationID: String
    let revealAnchor: (@MainActor (DiscussionAnchor) -> Void)?
    let requestReattachment: (@MainActor (ConversationSession) -> Void)?
    var openInlineDiscussion: (@MainActor (ConversationSession) -> Void)? = nil
    @State private var scope: NavigatorScope = .global
    @State private var filter: DiscussionFilter = .open

    private var sessions: [ConversationSession] {
        (workspace.draftIDs[specificationID] ?? []).compactMap { workspace.sessions[$0] }
            .filter { $0.saved.scope == scope.coreValue }
            .filter { matchesFilter($0) }
    }

    var body: some View {
        HSplitView {
            VStack(alignment: .leading, spacing: 10) {
                Text("Discussions").font(.headline)
                HStack(spacing: 8) {
                    Button {
                        Task {
                            guard let id = await workspace.newGlobalDiscussion(specificationID: specificationID) else { return }
                            scope = .global
                            filter = .open
                            workspace.selectDiscussion(specificationID: specificationID, draftID: id)
                        }
                    } label: {
                        Label("New", systemImage: "square.and.pencil")
                    }
                    .controlSize(.small)
                    .fixedSize()
                    .help("New global discussion")
                    .accessibilityLabel("New global discussion")
                    .accessibilityIdentifier("new-global-discussion")
                    Button {
                        let selectedScope = scope.coreValue
                        Task { await workspace.resolveAll(specificationID: specificationID, scope: selectedScope) }
                    } label: {
                        Label("Resolve all", systemImage: "checkmark.circle")
                    }
                    .controlSize(.small)
                    .fixedSize()
                    .help("Resolve all open \(scope.rawValue.lowercased()) discussions in this specification")
                    .accessibilityLabel("Resolve all \(scope.rawValue.lowercased()) discussions")
                    .accessibilityIdentifier("resolve-all-discussions")
                    .disabled(workspace.resolvingSpecificationIDs.contains(specificationID))
                }
                Picker("Discussion scope", selection: $scope) {
                    ForEach(NavigatorScope.allCases) { Text($0.rawValue).tag($0) }
                }.pickerStyle(.segmented).labelsHidden()
                Picker("Show", selection: $filter) {
                    ForEach(DiscussionFilter.allCases) { Text($0.rawValue).tag($0) }
                }.pickerStyle(.menu)
                if sessions.isEmpty {
                    ContentUnavailableView("No discussions", systemImage: "bubble.left.and.bubble.right")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List(selection: Binding<String?>(
                        get: { workspace.selectedDraftIDs[specificationID] },
                        set: { id in
                            if let id { workspace.selectDiscussion(specificationID: specificationID, draftID: id) }
                        }
                    )) {
                        ForEach(sessions) { session in
                            DiscussionRow(session: session, agent: session.agent, activity: session.editingActivity,
                                conversation: workspace.summary(for: session.saved.conversationId) ?? session.conversation,
                                isSelected: workspace.selectedDraftIDs[specificationID] == session.id)
                                .tag(session.id)
                                .accessibilityIdentifier("discussion-\(session.id)")
                        }
                    }.listStyle(.sidebar)
                }
                if workspace.hasMoreDrafts[specificationID] == true {
                    Button("More discussions") {
                        Task {
                            await workspace.load(specificationID: specificationID, nextPage: true)
                            await workspace.loadDiscussionSummaries(specificationID: specificationID)
                            await workspace.refreshInlineAnchors(specificationID: specificationID)
                        }
                    }
                }
            }
            .padding(12)
            .frame(minWidth: 180, idealWidth: 260, maxHeight: .infinity)
            .background(DiscussionSplitDefaults())

            VStack(alignment: .leading, spacing: 10) {
                if let failure = workspace.failure {
                    InlineNotice(message: failure)
                }
                if let id = workspace.selectedDraftIDs[specificationID],
                   let session = sessions.first(where: { $0.id == id }) {
                    ConversationEditor(session: session, revealAnchor: revealAnchor,
                        requestReattachment: requestReattachment, detach: { workspace.detach(session) },
                        showInDocument: openInlineDiscussion)
                        .id(session.id)
                } else {
                    ContentUnavailableView("Choose a discussion", systemImage: "bubble.left.and.bubble.right")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .padding(16)
            .frame(minWidth: 340, maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(minHeight: 400, maxHeight: .infinity)
        .disabled(workspace.isClosing || workspace.suspendedSpecifications.contains(specificationID))
        .task(id: specificationID) {
            await workspace.load(specificationID: specificationID)
            await workspace.loadDiscussionSummaries(specificationID: specificationID)
            await workspace.refreshInlineAnchors(specificationID: specificationID)
            if let selectedID = workspace.selectedDraftIDs[specificationID], let session = workspace.sessions[selectedID] {
                scope = session.saved.scope == .global ? .global : .inline
            }
        }
        .onChange(of: workspace.selectedDraftIDs[specificationID]) { _, selectedID in
            guard let selectedID, let session = workspace.sessions[selectedID] else { return }
            scope = session.saved.scope == .global ? .global : .inline
        }
    }

    private func matchesFilter(_ session: ConversationSession) -> Bool {
        let conversation = workspace.summary(for: session.saved.conversationId) ?? session.conversation
        switch filter {
        case .all:
            return true
        case .open:
            return conversation?.resolved != true
        case .unread:
            guard let conversation else { return false }
            return conversation.messageVersion > conversation.readMessageVersion
        case .unattached:
            guard case .inline = session.saved.scope,
                  let anchor = session.anchor else { return false }
            switch anchor.attachment {
            case .attached(_, _, _, _): return false
            case .unattached, .sourceUnavailable: return true
            }
        case .resolved:
            return conversation?.resolved == true
        }
    }
}

/// Sets the native split's initial list width without imposing a maximum on divider dragging.
private struct DiscussionSplitDefaults: NSViewRepresentable {
    func makeNSView(context: Context) -> SplitAnchor { SplitAnchor() }
    func updateNSView(_ nsView: SplitAnchor, context: Context) {}

    /// Main-actor attachment hook configures each enclosing split once, after SwiftUI lays it out.
    final class SplitAnchor: NSView {
        private weak var configuredSplit: NSSplitView?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard window != nil else { return }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.window != nil else { return }
                var ancestor = self.superview
                while let view = ancestor {
                    if let split = view as? NSSplitView {
                        guard self.configuredSplit !== split, split.arrangedSubviews.count == 2 else { return }
                        self.configuredSplit = split
                        split.layoutSubtreeIfNeeded()
                        split.setPosition(260, ofDividerAt: 0)
                        return
                    }
                    ancestor = view.superview
                }
            }
        }
    }
}

/// Finite discussion scopes mapped directly to the core-owned values.
private enum NavigatorScope: String, CaseIterable, Identifiable {
    case global = "Global"
    case inline = "Inline"

    var id: Self { self }

    var coreValue: DiscussionScope {
        switch self {
        case .global: .global
        case .inline: .inline
        }
    }
}

/// Limits the navigator to one explicit persisted-state view at a time.
private enum DiscussionFilter: String, CaseIterable, Identifiable {
    case all = "All"
    case open = "Open"
    case unread = "Unread"
    case unattached = "Unattached"
    case resolved = "Resolved"

    var id: Self { self }
}

/// Shows a compact native thread identity with explicit persisted status.
private struct DiscussionRow: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var agent: AgentRunPresentation
    @ObservedObject var activity: EditingActivityPresentation
    @State private var queueObserver = UUID()
    let conversation: Conversation?
    let isSelected: Bool

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol)
                .foregroundStyle(symbolColor)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(session.title.isEmpty ? "Untitled discussion" : session.title)
                    .lineLimit(1)
                Text(status)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            if let position = activity.queuePosition(conversationID: session.saved.conversationId) {
                QueuedSessionBadge(position: position)
            }
            if agent.isStarting || agent.runs.contains(where: { $0.status.isActive }) {
                ProgressView()
                    .controlSize(.small)
                    .frame(width: 16, height: 16)
                    .help("Codex is working")
                    .accessibilityLabel("Codex is working")
                    .accessibilityIdentifier("discussion-agent-working-\(session.id)")
            }
            if conversation.map({ $0.messageVersion > $0.readMessageVersion }) == true {
                Circle().fill(.blue).frame(width: 8, height: 8)
                    .accessibilityLabel("Unread")
            }
        }
        .padding(.vertical, 3)
        .contentShape(Rectangle())
        .background(isSelected ? Color.accentColor.opacity(0.16) : .clear, in: RoundedRectangle(cornerRadius: 5))
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(session.title.isEmpty ? "Untitled discussion" : session.title), \(status)\(activity.queuePosition(conversationID: session.saved.conversationId).map { ", Queued, position \($0)" } ?? "")\(agent.isStarting || agent.runs.contains(where: { $0.status.isActive }) ? ", Codex is working" : "")")
        .onAppear {
            activity.beginObservingQueue(queueObserver)
            agent.observeEditingQueue(conversationID: session.saved.conversationId)
        }
        .onDisappear { activity.endObservingQueue(queueObserver) }
        .onChange(of: activity.snapshot?.revision) { _, _ in
            agent.observeEditingQueue(conversationID: session.saved.conversationId)
        }
    }

    private var symbol: String {
        if session.saved.scope == .global { return "bubble.left.and.bubble.right" }
        guard let anchor = session.anchor else { return "text.bubble" }
        switch anchor.attachment {
        case .attached(_, _, _, _): return "text.bubble"
        case .unattached: return "link.badge.plus"
        case .sourceUnavailable: return "exclamationmark.triangle"
        }
    }

    private var symbolColor: Color {
        if conversation?.resolved == true { return .secondary }
        if let anchor = session.anchor {
            switch anchor.attachment {
            case .attached(_, _, _, _): break
            case .unattached, .sourceUnavailable: return .orange
            }
        }
        return .accentColor
    }

    private var status: String {
        var values: [String] = []
        values.append(conversation?.resolved == true ? "Resolved" : "Open")
        if conversation.map({ $0.messageVersion > $0.readMessageVersion }) == true { values.append("Unread") }
        if let anchor = session.anchor {
            switch anchor.attachment {
            case .attached(_, _, _, _): values.append("Attached")
            case .unattached: values.append("Unattached")
            case .sourceUnavailable: values.append("Source unavailable")
            }
        }
        return values.joined(separator: " · ")
    }
}
