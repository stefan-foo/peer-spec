import AppKit
import SwiftUI

/// Preserves the prior entry point while the docked navigator presents both discussion scopes.
struct ConversationsView: View {
    @ObservedObject var workspace: ConversationWorkspace
    let specificationID: String

    var body: some View {
        DiscussionNavigator(
            workspace: workspace,
            specificationID: specificationID,
            revealAnchor: nil,
            requestReattachment: nil
        )
    }
}

/// Chooses the amount of thread chrome appropriate for a full navigator or a source-attached review popover.
enum ConversationEditorPresentation {
    case standard
    case inline
}

/// Keeps an alternate window available without presenting it as the next step in a discussion.
struct DiscussionWindowMenu: View {
    var session: ConversationSession? = nil
    let openWindow: @MainActor () -> Void

    var body: some View {
        Menu {
            if let session, !session.messages.isEmpty {
                Menu("Messages") {
                    ForEach(session.messages, id: \.id) { message in
                        Menu(String(message.body.prefix(45))) {
                            Button("Version History…") { session.loadHistory(messageID: message.id) }
                        }
                    }
                }
                if session.pageAfter > 0 {
                    Button("First messages") { Task { await session.loadMessages(after: 0) } }
                }
                if session.hasNextPage, let last = session.messages.last {
                    Button("Next messages") { Task { await session.loadMessages(after: last.ordinal) } }
                }
                Divider()
            }
            if let session { NewAgentContextButton(session: session, agent: session.agent) }
            Button(action: openWindow) {
                Label("Open in Window", systemImage: "arrow.up.forward.app")
            }
        } label: {
            Label("More discussion actions", systemImage: "ellipsis").labelStyle(.iconOnly)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("More discussion actions")
    }
}

/// Shared native composer surrounding a single contained formatted transcript.
struct ConversationEditor: View {
    @ObservedObject var session: ConversationSession
    var revealAnchor: (@MainActor (DiscussionAnchor) -> Void)? = nil
    var requestReattachment: (@MainActor (ConversationSession) -> Void)? = nil
    var presentation: ConversationEditorPresentation = .standard
    var detach: (@MainActor () -> Void)? = nil
    var showsMessageActions = true
    @State private var transcriptHeight: CGFloat = 60

    var body: some View {
        VStack(spacing: presentation == .inline ? 6 : 8) {
            if presentation == .standard {
                HStack {
                    if session.saved.conversationId == nil {
                        TextField("Discussion title", text: Binding(
                            get: { session.title },
                            set: { if !session.isClosing && !session.isPosting { session.title = $0 } }
                        ))
                            .textFieldStyle(.roundedBorder)
                            .disabled(session.isPosting || session.isClosing)
                    } else { Spacer() }
                    Toggle(isOn: $session.showSource) {
                        Label("Show message source", systemImage: "chevron.left.forwardslash.chevron.right")
                            .labelStyle(.iconOnly)
                    }
                        .toggleStyle(.button)
                        .help("Show message source")
                    resolutionButton
                    Button(role: .destructive, action: session.requestDeletion) {
                        Label("Delete discussion", systemImage: "trash").labelStyle(.iconOnly)
                    }
                    .help(session.agent.hasActiveRun ? "Stop the active Codex Ask before deleting this discussion" : "Delete discussion")
                    .disabled(!session.canRequestDeletion)
                    if let detach {
                        DiscussionWindowMenu(session: session, openWindow: detach)
                    }
                }
            }
            if let anchor = session.anchor, presentation == .standard {
                DisclosureGroup("Source: \(anchor.relativePath)") {
                    Text(anchor.selectedSource).font(.system(.body, design: .monospaced))
                        .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                    Text("Original revision: \(anchor.originalRevision)")
                        .font(.caption).textSelection(.enabled)
                    switch anchor.attachment {
                    case .attached(_, _, _, _):
                        Label("Attached to current source", systemImage: "link")
                    case let .unattached(reason):
                        Label("Unattached: \(reason)", systemImage: "link.badge.plus")
                    case let .sourceUnavailable(reason):
                        Label("Source unavailable: \(reason)", systemImage: "exclamationmark.triangle")
                    }
                    if let revealAnchor {
                        Button { revealAnchor(anchor) } label: {
                            Label("Reveal source", systemImage: "scope").labelStyle(.iconOnly)
                        }
                            .help("Reveal attached passage in source")
                            .disabled({
                                if case .attached(_, _, _, _) = anchor.attachment { return false }
                                return true
                            }())
                    }
                    if let requestReattachment, needsReattachment(anchor) {
                        Button { requestReattachment(session) } label: {
                            Label("Reattach discussion", systemImage: "link.badge.plus").labelStyle(.iconOnly)
                        }
                            .help("Select a new passage to reattach this discussion")
                            .disabled(session.isClosing || session.isReattaching)
                    }
                }
            }
            if session.messages.isEmpty {
                if presentation == .standard {
                    ContentUnavailableView("No Messages Yet", systemImage: "bubble.left")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    EmptyView()
                }
            } else if presentation == .standard && session.showSource {
                ScrollView {
                    Text(session.messages.map {
                        let timestamp = ConversationSession.messageTimestamp($0.recordedAt)
                        return "\(ConversationSession.actorLabel($0.actor)) · \(timestamp.display) · version \($0.version)\n\($0.body)"
                    }.joined(separator: "\n\n---\n\n"))
                        .font(.system(.body, design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding()
                }
            } else {
                RenderedDocumentView(
                    html: session.transcriptHTML,
                    revision: session.transcriptRevision,
                    requestedOutline: nil,
                    generation: session.transcriptGeneration,
                    position: $session.position,
                    assetLoader: { _, _ in
                        throw WorkbenchError.Unavailable(message: "Message attachments have not been captured.")
                    },
                    documentLink: { _, _, _ in },
                    contentHeightChanged: { transcriptHeight = $0 }
                )
                .frame(height: presentation == .inline ? min(250, max(40, transcriptHeight)) : nil)
                .clipShape(RoundedRectangle(cornerRadius: presentation == .inline ? 8 : 0, style: .continuous))
                .overlay {
                    if presentation == .inline {
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .stroke(Color(nsColor: .separatorColor).opacity(0.55))
                    }
                }
            }
            if presentation == .inline {
                InlineProposalSuggestion(review: session.review, refine: session.refine)
            } else {
                DiscussionProposals(review: session.review)
            }
            MessageCorrectionButton(session: session, agent: session.agent)
            if !session.messages.isEmpty && showsMessageActions {
                HStack {
                    Menu {
                        NewAgentContextButton(session: session, agent: session.agent)
                        Divider()
                        ForEach(session.messages, id: \.id) { message in
                            Menu(String(message.body.prefix(45))) {
                                Button("Version History…") { session.loadHistory(messageID: message.id) }
                            }
                        }
                    } label: {
                        Label("Message actions", systemImage: "ellipsis").labelStyle(.iconOnly)
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help("Message actions and version history")
                    .disabled(session.isClosing)
                    if session.pageAfter > 0 {
                        Button { Task { await session.loadMessages(after: 0) } } label: {
                            Label("First messages", systemImage: "arrow.left.to.line").labelStyle(.iconOnly)
                        }
                        .help("Show the first messages")
                    }
                    Spacer()
                    if session.hasNextPage {
                        Button {
                            if let last = session.messages.last {
                                Task { await session.loadMessages(after: last.ordinal) }
                            }
                        } label: {
                            Label("Next messages", systemImage: "chevron.right").labelStyle(.iconOnly)
                        }
                        .help("Show the next messages")
                    }
                }
            }
            if let failure = session.failure {
                HStack {
                    Text(failure).foregroundStyle(.red).textSelection(.enabled)
                    Button("Retry Save") { session.retrySave() }.disabled(session.isClosing)
                }
            }
            AgentComposer(
                session: session,
                settings: session.agentSettings,
                agent: session.agent,
                compact: presentation == .inline
            )
        }
        .onAppear { session.editorAppeared() }
        .onDisappear { session.editorDisappeared() }
        .task { await session.loadMessages(after: session.pageAfter) }
        .sheet(isPresented: Binding(
            get: { session.editingMessage != nil },
            set: { if !$0 && !session.isClosing && !session.isCorrecting { session.editingMessage = nil } }
        )) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Correct Your Message").font(.headline)
                TextEditor(text: Binding(
                    get: { session.correctionText },
                    set: { if !session.isClosing && !session.isCorrecting { session.correctionText = $0 } }
                )).frame(minWidth: 500, minHeight: 220)
                    .disabled(session.isCorrecting || session.isClosing)
                if let failure = session.failure { Text(failure).foregroundStyle(.red) }
                HStack {
                    Button("Cancel") { session.editingMessage = nil }.disabled(session.isCorrecting || session.isClosing)
                    Spacer()
                    Button("Save Correction") { session.saveCorrection() }
                        .buttonStyle(.borderedProminent).disabled(session.isCorrecting || session.isClosing)
                }
            }.padding().interactiveDismissDisabled(session.isCorrecting || session.isClosing)
        }
        .sheet(isPresented: Binding(get: { session.historyMessageID != nil }, set: { if !$0 { session.historyMessageID = nil } })) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Message Version History").font(.headline)
                List(session.history, id: \.version) { version in
                    VStack(alignment: .leading) {
                        Text("\(ConversationSession.actorLabel(version.actor)) · version \(version.version)").font(.headline)
                        Text(ConversationSession.messageTimestamp(version.recordedAt).detail)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                        Text(version.body).textSelection(.enabled)
                    }
                }.frame(minWidth: 500, minHeight: 300)
                HStack {
                    if session.history.count == 50, let last = session.history.last {
                        Button("Next Versions") { session.loadHistory(messageID: last.id, after: last.version) }
                    }
                    Spacer()
                    Button("Done") { session.historyMessageID = nil }
                }
            }.padding()
        }
    }

    private func needsReattachment(_ anchor: DiscussionAnchor) -> Bool {
        switch anchor.attachment {
        case .attached(_, _, _, _): false
        case .unattached, .sourceUnavailable: true
        }
    }

    @ViewBuilder
    private var resolutionButton: some View {
        if let conversation = session.conversation {
            Button { session.toggleResolution() } label: {
                Label(conversation.resolved ? "Reopen" : "Resolve",
                      systemImage: conversation.resolved ? "arrow.uturn.backward" : "checkmark.circle")
                    .labelStyle(.iconOnly)
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityLabel(conversation.resolved ? "Reopen discussion" : "Resolve discussion")
            .help(conversation.resolved ? "Reopen discussion" : "Resolve discussion")
            .disabled(session.isClosing)
        }
    }
}

/// AppKit supplies marked-text aware Enter handling. Shift+Enter remains a newline;
/// composing input is handled by NSTextView before any submission is considered.
struct HumanMessageComposer: NSViewRepresentable {
    @Binding var text: String
    let isEnabled: Bool
    var focusRequest: UUID? = nil
    let send: @MainActor () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(text: $text, send: send) }
    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSTextView.scrollableTextView()
        guard let textView = scrollView.documentView as? NSTextView else { return scrollView }
        scrollView.borderType = .noBorder
        scrollView.drawsBackground = false
        textView.isRichText = false
        textView.drawsBackground = false
        textView.font = .preferredFont(forTextStyle: .body)
        textView.textContainerInset = NSSize(width: 8, height: 8)
        textView.delegate = context.coordinator
        textView.string = text
        textView.setAccessibilityLabel("Message")
        return scrollView
    }
    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let textView = scrollView.documentView as? NSTextView else { return }
        context.coordinator.text = $text
        context.coordinator.send = send
        textView.isEditable = isEnabled
        if textView.string != text, !textView.hasMarkedText() { textView.string = text }
        if isEnabled, let focusRequest, context.coordinator.focusRequest != focusRequest,
           let window = textView.window {
            context.coordinator.focusRequest = focusRequest
            window.makeFirstResponder(textView)
        }
    }

    /// TextKit measures actual wrapping at the proposed width, including a trailing empty line.
    /// The field grows through fifteen visible lines before its native scroller takes over.
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSScrollView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0,
              let view = nsView.documentView as? NSTextView, let font = view.font else { return nil }
        let storage = NSTextStorage(string: text + "\n", attributes: [.font: font])
        let layout = NSLayoutManager()
        let container = NSTextContainer(size: NSSize(width: max(1, width - 16), height: .greatestFiniteMagnitude))
        container.lineFragmentPadding = view.textContainer?.lineFragmentPadding ?? 5
        storage.addLayoutManager(layout)
        layout.addTextContainer(container)
        layout.ensureLayout(for: container)
        let lineHeight = layout.defaultLineHeight(for: font)
        let height = min(lineHeight * 15, max(lineHeight * 2, layout.usedRect(for: container).height)) + 16
        return CGSize(width: width, height: ceil(height))
    }

    /// Main-actor delegate forwards local edits and explicit ready submit actions.
    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var text: Binding<String>
        var send: @MainActor () -> Void
        var focusRequest: UUID?
        init(text: Binding<String>, send: @escaping @MainActor () -> Void) {
            self.text = text
            self.send = send
        }
        func textDidChange(_ notification: Notification) {
            guard let view = notification.object as? NSTextView else { return }
            text.wrappedValue = view.string
        }
        func textView(_ textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
            guard commandSelector == #selector(NSResponder.insertNewline(_:)),
                  !textView.hasMarkedText(),
                  NSApp.currentEvent?.modifierFlags.contains(.shift) != true else { return false }
            send()
            return true
        }
    }
}

/// Owns one detached native window and releases its renderer when it closes.
@MainActor
final class DetachedConversationWindow: NSObject, NSWindowDelegate {
    let window: NSWindow
    private let session: ConversationSession
    private let didClose: @MainActor () -> Void
    private var closesForDeletion = false
    init(session: ConversationSession, didClose: @escaping @MainActor () -> Void) {
        self.session = session
        self.didClose = didClose
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 680, height: 700),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        super.init()
        window.title = session.title.isEmpty ? "Chat Draft" : session.title
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: ConversationEditor(session: session).padding())
        window.delegate = self
        window.center()
    }
    func windowWillClose(_ notification: Notification) {
        window.contentView = nil
        didClose()
    }
    func closeForDeletion() {
        closesForDeletion = true
        window.close()
    }
    func windowShouldClose(_ sender: NSWindow) -> Bool { closesForDeletion || !session.isClosing }
}

/// Observes admission changes so a posted comment stops offering edits as soon as its agent starts.
private struct MessageCorrectionButton: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var agent: AgentRunPresentation

    var body: some View {
        if let message = session.editableMessage {
            Button("Edit last message", systemImage: "pencil") { session.edit(message) }
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// Explicit continuity replacement keeps posted discussion and run evidence; the next Ask starts the provider.
struct NewAgentContextButton: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var agent: AgentRunPresentation

    var body: some View {
        if let conversationID = session.saved.conversationId {
            Button("Start new agent context") { agent.resetContext(conversationID: conversationID) }
                .help("Keep posted history for the next Ask in a new Codex conversation. No agent starts now.")
                .disabled(agent.hasActiveRun || agent.isStarting || session.isAdmittingAgentAction || session.isClosing)
                .accessibilityIdentifier("new-agent-context")
        }
    }
}
