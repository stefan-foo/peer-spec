import AppKit
import SwiftUI

/// A current, core-verified inline attachment projected onto source lines for the document overview.
/// Unattached and stale threads remain in the discussion browser rather than receiving guessed positions.
struct ReaderDiscussionLocation: Identifiable {
    let session: ConversationSession
    let line: Int
    let lastLine: Int
    var id: String { session.id }
    var label: String { line == lastLine ? "Line \(line)" : "Lines \(line)–\(lastLine)" }

    @MainActor
    static func locations(snapshot: DocumentSnapshot, sessions: [ConversationSession]) -> [Self] {
        let bytes = Array(snapshot.source.utf8)
        var lineStarts = [0]
        for (index, byte) in bytes.enumerated() where byte == 10 { lineStarts.append(index + 1) }
        func lineNumber(at offset: Int) -> Int {
            var lower = 0
            var upper = lineStarts.count
            while lower < upper {
                let middle = (lower + upper) / 2
                if lineStarts[middle] <= offset { lower = middle + 1 } else { upper = middle }
            }
            return lower
        }
        return sessions.compactMap { session in
            guard session.saved.scope == .inline,
                  session.saved.specificationId == snapshot.specificationId,
                  let anchor = session.anchor,
                  case let .attached(path, revision, start, end) = anchor.attachment,
                  path == snapshot.relativePath, revision == snapshot.revision,
                  let first = Int(exactly: start), let last = Int(exactly: end),
                  first >= 0, first < last, last <= bytes.count else { return nil }
            let line = lineNumber(at: first)
            return Self(session: session, line: line, lastLine: lineNumber(at: last - 1))
        }.sorted { $0.line == $1.line ? $0.id < $1.id : $0.line < $1.line }
    }
}

/// Window-local status selection for the attached chat list; unposted drafts remain unresolved.
enum InlineChatStatusFilter: String, CaseIterable, Identifiable {
    case all = "All"
    case unresolved = "Unresolved"
    case resolved = "Resolved"

    var id: Self { self }

    func matches(_ conversation: Conversation?) -> Bool {
        switch self {
        case .all: true
        case .unresolved: conversation?.resolved != true
        case .resolved: conversation?.resolved == true
        }
    }
}

/// Native overview, dockable thread list and one floating editor. Only explicit docking reserves
/// reader space; shared sessions retain drafts and runs across presentation changes.
struct ReaderDiscussionRail: View {
    /// The thread list and its adjacent overview occupy one reserved column when docked.
    static let dockedWidth: CGFloat = 254
    @ObservedObject var model: WorkbenchViewModel
    @ObservedObject var workspace: ConversationWorkspace
    let snapshot: DocumentSnapshot
    @Binding var selectedID: String?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var isExpanded: Bool { model.isInlineChatRailExpanded }

    private var locations: [ReaderDiscussionLocation] {
        ReaderDiscussionLocation.locations(snapshot: snapshot,
            sessions: (workspace.draftIDs[snapshot.specificationId] ?? []).compactMap { workspace.sessions[$0] })
    }

    var body: some View {
        GeometryReader { geometry in
            let entries = locations
            let selected = entries.first { $0.id == selectedID && $0.id == model.focusedDiscussionID }
            // A floating list yields at compact widths; the explicitly docked list keeps its column.
            let showsList = isExpanded && (model.isInlineChatRailDocked || selected == nil || geometry.size.width >= 800)
            let listWidth: CGFloat = showsList ? 220 : 0
            let availableSize = CGSize(width: max(0, geometry.size.width - listWidth - 54),
                                       height: max(0, geometry.size.height - 24))
            let cardWidth = min(model.inlineChatRailSize?.width ?? 440, availableSize.width)
            ZStack(alignment: .topTrailing) {
                if isExpanded && model.isInlineChatRailDocked {
                    Color(nsColor: .windowBackgroundColor)
                        .frame(width: Self.dockedWidth)
                        .overlay(alignment: .leading) { Divider() }
                        .allowsHitTesting(false)
                }
                if let selected {
                    ReaderRailConversation(session: selected.session, agent: selected.session.agent,
                        heading: selected.label,
                        maximumHeight: availableSize.height,
                        preferredHeight: model.inlineChatRailSize?.height,
                        resize: { delta, height in
                            model.inlineChatRailSize = CGSize(
                                width: min(availableSize.width, max(min(420, availableSize.width), cardWidth + delta.width)),
                                height: min(availableSize.height, max(min(320, availableSize.height), height + delta.height)))
                        },
                        dismiss: closeConversation,
                        detach: { workspace.detach(selected.session) },
                        revealAnchor: { model.revealDiscussionAnchor($0) },
                        requestReattachment: { model.beginReattachingDiscussion($0) })
                        .frame(width: cardWidth)
                        .padding(.trailing, listWidth + 42)
                        .padding(.top, 12)
                        .transition(reduceMotion ? .opacity : .move(edge: .trailing).combined(with: .opacity))
                        .zIndex(1)
                }
                if showsList {
                    threadList(entries.filter {
                        model.inlineChatStatusFilter.matches(workspace.summary(for: $0.session.saved.conversationId)
                            ?? $0.session.conversation)
                    })
                        .frame(width: listWidth)
                        .frame(maxHeight: max(0, geometry.size.height - (model.isInlineChatRailDocked ? 0 : 24)),
                               alignment: .top)
                        .padding(.top, model.isInlineChatRailDocked ? 0 : 12)
                        .padding(.trailing, 34)
                        .transition(reduceMotion ? .opacity : .move(edge: .trailing).combined(with: .opacity))
                        .zIndex(2)
                }
                overview(entries)
                    .frame(width: 28)
                    .padding(.trailing, 4)
                    .padding(.vertical, 12)
                    .zIndex(3)
            }
            .frame(width: geometry.size.width, height: geometry.size.height, alignment: .topTrailing)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.18), value: isExpanded)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.18), value: model.isInlineChatRailDocked)
            .animation(reduceMotion ? nil : .easeOut(duration: 0.18), value: selected?.id)
        }
        .onChange(of: model.focusedDiscussionID) { _, id in
            if id != selectedID { selectedID = nil }
        }
        .onChange(of: locations.map(\.id)) { _, ids in
            if let selectedID, !ids.contains(selectedID) { closeConversation() }
        }
        .onExitCommand {
            if selectedID != nil { closeConversation() }
            else if isExpanded { model.savePreferences(inlineChatRailExpanded: false) }
        }
    }

    private func overview(_ entries: [ReaderDiscussionLocation]) -> some View {
        let unresolved = entries.filter { $0.session.conversation?.resolved != true }
        return VStack(spacing: 8) {
            Button {
                if isExpanded { closeConversation() }
                model.savePreferences(inlineChatRailExpanded: !isExpanded)
            } label: {
                Image(systemName: isExpanded ? "sidebar.right" : "text.bubble")
                    .frame(width: 28, height: 28)
            }
            .buttonStyle(.borderless)
            .help(isExpanded ? "Collapse inline chats" : "Show inline chats (\(entries.count))")
            .accessibilityLabel(isExpanded ? "Collapse inline chats" : "Show inline chats, \(entries.count) discussions")
            .accessibilityIdentifier("toggle-inline-chat-rail")
            .disabled(!model.preferencesLoaded || model.isSavingPreferences)
            ReaderRailTrack(overview: model.readerScrollOverview, entries: unresolved,
                            selectedID: selectedID, open: open, reveal: reveal)
            Text("\(unresolved.count)").font(.caption2).foregroundStyle(.secondary)
                .accessibilityLabel("\(unresolved.count) unresolved inline discussions in this document")
        }
        .padding(.vertical, 5)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8))
        .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(Color.primary.opacity(0.08)) }
    }

    private func threadList(_ entries: [ReaderDiscussionLocation]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Picker("Filter inline chats", selection: $model.inlineChatStatusFilter) {
                    ForEach(InlineChatStatusFilter.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.menu)
                .controlSize(.small)
                .labelsHidden()
                .frame(width: 100)
                .accessibilityIdentifier("inline-chat-status-filter")
                Spacer()
                Text("\(entries.count)").font(.caption).foregroundStyle(.secondary)
                Button {
                    model.savePreferences(inlineChatRailDocked: !model.isInlineChatRailDocked)
                } label: {
                    Image(systemName: model.isInlineChatRailDocked ? "pin.fill" : "pin")
                        .foregroundStyle(model.isInlineChatRailDocked ? Color.accentColor : .secondary)
                        .frame(width: 24, height: 24)
                }
                .buttonStyle(.borderless)
                .help(model.isInlineChatRailDocked ? "Float inline chats" : "Dock inline chats")
                .accessibilityLabel(model.isInlineChatRailDocked ? "Float inline chats" : "Dock inline chats")
                .accessibilityValue(model.isInlineChatRailDocked ? "Docked" : "Floating")
                .accessibilityIdentifier("dock-inline-chat-rail")
                .disabled(!model.preferencesLoaded || model.isSavingPreferences)
            }.padding(12)
            Divider()
            if entries.isEmpty {
                Text(model.inlineChatStatusFilter == .all ? "No inline chats in this document"
                    : "No \(model.inlineChatStatusFilter.rawValue.lowercased()) inline chats")
                    .font(.callout).foregroundStyle(.secondary).padding(12)
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(spacing: 4) {
                            ForEach(entries) { entry in
                                ReaderRailRow(session: entry.session, agent: entry.session.agent, activity: entry.session.editingActivity,
                                    location: entry.label, isSelected: entry.id == selectedID,
                                    action: { open(entry) }, reveal: { reveal(entry) })
                                    .id(entry.id)
                            }
                        }.padding(6)
                    }
                    .onAppear { if let selectedID { proxy.scrollTo(selectedID, anchor: .center) } }
                    .onChange(of: selectedID) { _, id in if let id { proxy.scrollTo(id, anchor: .center) } }
                }
            }
            if workspace.hasMoreDrafts[snapshot.specificationId] == true {
                Divider()
                Button("More discussions") {
                    Task {
                        await workspace.load(specificationID: snapshot.specificationId, nextPage: true)
                        await workspace.loadDiscussionSummaries(specificationID: snapshot.specificationId)
                        await workspace.refreshInlineAnchors(specificationID: snapshot.specificationId)
                    }
                }.controlSize(.small).padding(10)
            }
        }
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: model.isInlineChatRailDocked ? 0 : 12))
        .overlay {
            if !model.isInlineChatRailDocked {
                RoundedRectangle(cornerRadius: 12).strokeBorder(Color.primary.opacity(0.12))
            }
        }
        .shadow(color: model.isInlineChatRailDocked ? .clear : .black.opacity(0.1), radius: 8, y: 3)
    }

    private func open(_ location: ReaderDiscussionLocation) {
        let event = NSApp.currentEvent
        let doubleClick = (event?.type == .leftMouseUp || event?.type == .leftMouseDown)
            && (event?.clickCount ?? 0) > 1
        model.openInlineChatRailDiscussion(location.id, snapshot: snapshot,
                                          reveal: doubleClick || NSEvent.modifierFlags.contains(.shift),
                                          toggleIfOpen: true)
    }

    private func reveal(_ location: ReaderDiscussionLocation) {
        model.openInlineChatRailDiscussion(location.id, snapshot: snapshot, reveal: true)
    }

    private func closeConversation() {
        if selectedID == model.focusedDiscussionID { model.dismissFocusedDiscussion() }
        selectedID = nil
    }
}

/// Observes each retained session and its independently published run, including background activity.
private struct ReaderRailRow: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var agent: AgentRunPresentation
    @ObservedObject var activity: EditingActivityPresentation
    @State private var queueObserver = UUID()
    let location: String
    let isSelected: Bool
    let action: () -> Void
    let reveal: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(session.title.isEmpty ? "Untitled discussion" : session.title).lineLimit(2)
                    Text("\(location) · \(session.conversation?.resolved == true ? "Resolved" : "Open")")
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 0)
                if let position = activity.queuePosition(conversationID: session.saved.conversationId) {
                    QueuedSessionBadge(position: position)
                }
                if agent.isStarting || agent.runs.contains(where: { $0.status.isActive }) {
                    ProgressView().controlSize(.small).frame(width: 16, height: 16)
                        .accessibilityLabel("Codex is working")
                }
                if let conversation = session.conversation, conversation.messageVersion > conversation.readMessageVersion {
                    Circle().fill(Color.accentColor).frame(width: 6, height: 6).accessibilityLabel("Unread")
                }
            }
            .padding(8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .background(isSelected ? Color.accentColor.opacity(0.14) : .clear, in: RoundedRectangle(cornerRadius: 7))
        }
        .buttonStyle(.plain)
        .help("Click to open or close. Double-click or Shift-click to show in document.")
        .accessibilityElement(children: .ignore)
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel(accessibilityDescription)
        .accessibilityIdentifier("inline-chat-row-\(session.id)")
        .accessibilityAction(named: "Show in document", reveal)
        .onAppear {
            activity.beginObservingQueue(queueObserver)
            agent.observeEditingQueue(conversationID: session.saved.conversationId)
        }
        .onDisappear { activity.endObservingQueue(queueObserver) }
        .onChange(of: activity.snapshot?.revision) { _, _ in
            agent.observeEditingQueue(conversationID: session.saved.conversationId)
        }
    }

    private var accessibilityDescription: String {
        var values = [session.title.isEmpty ? "Untitled discussion" : session.title, location,
                      session.conversation?.resolved == true ? "Resolved" : "Open"]
        if let position = activity.queuePosition(conversationID: session.saved.conversationId) {
            values.append("Queued, position \(position)")
        }
        if agent.isStarting || agent.runs.contains(where: { $0.status.isActive }) { values.append("Codex is working") }
        if let conversation = session.conversation, conversation.messageVersion > conversation.readMessageVersion {
            values.append("Unread")
        }
        return values.joined(separator: ", ")
    }
}

/// Bounded, persistent-in-use conversation card with genuine indeterminate agent progress.
/// Its outer scroll surface keeps questions and errors reachable even in short windows.
private struct ReaderRailConversation: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var agent: AgentRunPresentation
    let heading: String
    let maximumHeight: CGFloat
    let preferredHeight: CGFloat?
    let resize: @MainActor (CGSize, CGFloat) -> Void
    let dismiss: @MainActor () -> Void
    let detach: @MainActor () -> Void
    let revealAnchor: @MainActor (DiscussionAnchor) -> Void
    let requestReattachment: @MainActor (ConversationSession) -> Void
    @State private var contentHeight: CGFloat = 440
    @State private var chromeHeight: CGFloat = 190

    var body: some View {
        let height = min(maximumHeight, preferredHeight ?? min(600, contentHeight))
        let transcriptHeight = preferredHeight.map { _ in max(80, height - chromeHeight) }
        ScrollView {
            VStack(spacing: 0) {
                if agent.isStarting || agent.hasActiveRun {
                    ProgressView().progressViewStyle(.linear)
                        .accessibilityLabel("Agent response in progress")
                        .accessibilityIdentifier("inline-chat-progress")
                }
                InlineDiscussionPopover(session: session, dismiss: dismiss, detach: detach,
                    revealAnchor: revealAnchor, requestReattachment: requestReattachment,
                    heading: heading, transcriptHeight: transcriptHeight)
            }
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { measured in
                guard measured.isFinite, measured > 0 else { return }
                contentHeight = measured
                if let transcriptHeight, !session.messages.isEmpty {
                    let chrome = measured - transcriptHeight
                    if abs(chromeHeight - chrome) > 0.5 { chromeHeight = chrome }
                }
            }
        }
        .frame(height: height)
        .scrollBounceBehavior(.basedOnSize)
        .background(Color(nsColor: .windowBackgroundColor), in: RoundedRectangle(cornerRadius: 12))
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(Color(nsColor: .separatorColor)) }
        .overlay(alignment: .leading) {
            ReaderRailResizeGrip(axis: .width) { resize($0, height) }
                .frame(width: 10).padding(.vertical, 16)
        }
        .overlay(alignment: .bottom) {
            ReaderRailResizeGrip(axis: .height) { resize($0, height) }
                .frame(height: 10).padding(.horizontal, 16)
        }
        .overlay(alignment: .bottomLeading) {
            ReaderRailResizeGrip(axis: .both) { resize($0, height) }.frame(width: 16, height: 16)
        }
        .shadow(color: .black.opacity(0.16), radius: 12, y: 4)
        .environment(\.dismissDiscussion, dismiss)
    }
}

/// Keeps rapidly changing scroll geometry local to the overview, without rebuilding the document view.
private struct ReaderRailTrack: View {
    @ObservedObject var overview: ReaderScrollOverview
    let entries: [ReaderDiscussionLocation]
    let selectedID: String?
    let open: (ReaderDiscussionLocation) -> Void
    let reveal: (ReaderDiscussionLocation) -> Void

    var body: some View {
        GeometryReader { geometry in
            ZStack(alignment: .topLeading) {
                ReaderOverviewScroller(overview: overview).frame(width: 14)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
                ForEach(marks(height: geometry.size.height)) { mark in
                    Button { if let first = mark.entries.first { open(first) } } label: {
                        Capsule().fill(mark.entries.contains { $0.id == selectedID } ? Color.accentColor : Color.secondary)
                            .frame(width: 8, height: mark.end - mark.start)
                            .frame(width: 14, height: max(16, mark.end - mark.start))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .position(x: 7, y: (mark.start + mark.end) / 2)
                    .help(mark.entries.map { "\($0.label): \($0.session.title)" }.joined(separator: "\n")
                        + "\nClick to open. Double-click or Shift-click to show in document.")
                    .accessibilityLabel("\(mark.entries.first?.label ?? ""), \(mark.entries.count) inline \(mark.entries.count == 1 ? "discussion" : "discussions")")
                    .accessibilityIdentifier("inline-chat-marker-\(mark.id)")
                    .accessibilityAction(named: "Show in document") {
                        if let first = mark.entries.first { reveal(first) }
                    }
                }
            }
        }
    }

    /// Combines only visually overlapping passage ranges; width never encodes a thread count.
    private func marks(height: CGFloat) -> [ReaderRailMark] {
        guard height > 0, let geometry = overview.geometry else { return [] }
        let measured = entries.compactMap { entry -> ReaderRailMark? in
            guard let range = geometry.markers[entry.id] else { return nil }
            let start = min(max(0, height - 4), range.lowerBound * height)
            let end = min(height, max(start + 4, range.upperBound * height))
            return ReaderRailMark(entries: [entry], start: start, end: end)
        }.sorted { $0.start == $1.start ? $0.id < $1.id : $0.start < $1.start }
        var groups: [ReaderRailMark] = []
        for mark in measured {
            if let last = groups.last, mark.start <= last.end + 2 {
                groups[groups.count - 1].entries.append(contentsOf: mark.entries)
                groups[groups.count - 1].end = max(last.end, mark.end)
            } else { groups.append(mark) }
        }
        return groups
    }
}

/// One visible extent, with all overlapping discussions available through the expanded list.
private struct ReaderRailMark: Identifiable {
    var entries: [ReaderDiscussionLocation]
    let start: CGFloat
    var end: CGFloat
    var id: String { entries[0].id }
}
