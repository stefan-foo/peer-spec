import SwiftUI

/// Presents specification-scoped global and inline discussion navigation beside the active document.
struct DiscussionNavigator: View {
    @ObservedObject var workspace: ConversationWorkspace
    let specificationID: String
    let revealAnchor: (@MainActor (DiscussionAnchor) -> Void)?
    let requestReattachment: (@MainActor (ConversationSession) -> Void)?
    var openInlineDiscussion: (@MainActor (ConversationSession) -> Void)? = nil
    var close: (@MainActor () -> Void)? = nil
    @State private var scope: NavigatorScope = .global
    @State private var filter: DiscussionFilter = .open

    private var sessions: [ConversationSession] {
        (workspace.draftIDs[specificationID] ?? []).compactMap { workspace.sessions[$0] }
            .filter { $0.saved.scope == scope.coreValue }
            .filter { matchesFilter($0) }
    }

    private var showsInlineEditor: Bool {
        guard scope == .inline, let selectedID = workspace.selectedDraftIDs[specificationID],
              let session = workspace.sessions[selectedID], session.saved.scope == .inline else { return false }
        return !opensInDocument(session)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                if let close { NativeCloseButton(label: "Close discussions", action: close) }
                Text("Discussions").font(.headline)
                Spacer()
                Picker("Discussion scope", selection: $scope) {
                    ForEach(NavigatorScope.allCases) { scope in
                        Text(scope.rawValue).tag(scope)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .frame(maxWidth: 190)

            }

            HStack {
                Picker("Show", selection: $filter) {
                    ForEach(DiscussionFilter.allCases) { filter in
                        Text(filter.rawValue).tag(filter)
                    }
                }
                .pickerStyle(.menu)
                .labelsHidden()
                .frame(width: 140)

                Spacer()

                if scope == .global {
                    Button {
                        Task {
                            guard let draftID = await workspace.newGlobalDiscussion(specificationID: specificationID) else { return }
                            workspace.selectDiscussion(specificationID: specificationID, draftID: draftID)
                        }
                    } label: {
                        Label("New Global Discussion", systemImage: "square.and.pencil")
                            .labelStyle(.iconOnly)
                    }
                    .buttonStyle(.bordered)
                    .help("New global discussion")
                    .accessibilityIdentifier("new-global-discussion")
                }
            }

            if scope == .inline {
                Label("Select a passage or diagram in the document to start an inline discussion.", systemImage: "text.badge.plus")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            if let failure = workspace.failure {
                Text(failure)
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
            }

            if sessions.isEmpty {
                ContentUnavailableView(
                    scope == .global ? "No Global Discussions" : "No Inline Discussions",
                    systemImage: scope == .global ? "bubble.left.and.bubble.right" : "text.bubble"
                )
                .frame(maxWidth: .infinity, minHeight: 120)
            } else {
                List(sessions) { session in
                    Button {
                        workspace.selectDiscussion(specificationID: specificationID, draftID: session.id)
                        if session.saved.scope == .inline { openInlineDiscussion?(session) }
                    } label: {
                        DiscussionRow(
                            session: session,
                            conversation: workspace.summary(for: session.saved.conversationId) ?? session.conversation,
                            isSelected: workspace.selectedDraftIDs[specificationID] == session.id
                        )
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("discussion-\(session.id)")
                }
                .listStyle(.inset)
                .frame(height: min(176, max(52, CGFloat(sessions.count) * 52)))
            }

            if workspace.hasMoreDrafts[specificationID] == true {
                Button("More Discussions") {
                    Task {
                        await workspace.load(specificationID: specificationID, nextPage: true)
                        await workspace.loadDiscussionSummaries(specificationID: specificationID)
                        await workspace.refreshInlineAnchors(specificationID: specificationID)
                    }
                }
            }

            if let selectedID = workspace.selectedDraftIDs[specificationID],
               let session = workspace.sessions[selectedID],
               session.saved.scope == scope.coreValue,
               !opensInDocument(session) {
                ConversationEditor(
                    session: session,
                    revealAnchor: revealAnchor,
                    requestReattachment: requestReattachment,
                    detach: { workspace.detach(session) }
                )
                    .id(session.id)
            } else if scope == .global {
                ContentUnavailableView("Choose a Discussion", systemImage: "bubble.left.and.bubble.right")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Spacer(minLength: 0)
            }
        }
        .padding()
        .frame(height: scope == .inline && !showsInlineEditor ? 320 : 680)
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

    /// Located inline threads have one full presentation, at their source block.
    private func opensInDocument(_ session: ConversationSession) -> Bool {
        guard openInlineDiscussion != nil, session.saved.scope == .inline, session.failure == nil,
              let anchor = session.anchor else { return false }
        if case .attached = anchor.attachment { return true }
        return false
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
            if conversation.map({ $0.messageVersion > $0.readMessageVersion }) == true {
                Circle().fill(.blue).frame(width: 8, height: 8)
                    .accessibilityLabel("Unread")
            }
        }
        .padding(.vertical, 3)
        .contentShape(Rectangle())
        .background(isSelected ? Color.accentColor.opacity(0.16) : .clear, in: RoundedRectangle(cornerRadius: 5))
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(session.title.isEmpty ? "Untitled discussion" : session.title), \(status)")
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
