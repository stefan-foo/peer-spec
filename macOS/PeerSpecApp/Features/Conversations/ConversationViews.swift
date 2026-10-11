import AppKit
import SwiftUI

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
                if session.pageAfter > 0 {
                    Button("First messages") { Task { await session.loadMessages(after: 0) } }
                }
                if session.hasNextPage, let last = session.messages.last {
                    Button("Next messages") { Task { await session.loadMessages(after: last.ordinal) } }
                }
                Divider()
            }
            if let session {
                Button("Copy discussion", action: session.copyDiscussion)
                    .disabled(session.saved.conversationId == nil || session.isCopyingDiscussion)
                NewAgentContextButton(session: session, agent: session.agent)
            }
            Button(action: openWindow) {
                Label("Open in window", systemImage: "arrow.up.forward.app")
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
    @StateObject private var find = ConversationFind()
    @State private var sourceViewID = "native-discussion-\(UUID().uuidString)"
    var revealAnchor: (@MainActor (DiscussionAnchor) -> Void)? = nil
    var requestReattachment: (@MainActor (ConversationSession) -> Void)? = nil
    var presentation: ConversationEditorPresentation = .standard
    var detach: (@MainActor () -> Void)? = nil
    var showInDocument: (@MainActor (ConversationSession) -> Void)? = nil
    var showsMessageActions = true
    var inlineTranscriptHeight: CGFloat? = nil

    var body: some View {
        VStack(spacing: presentation == .inline ? 6 : 8) {
            if presentation == .standard {
                HStack(alignment: .top, spacing: 8) {
                    if session.saved.conversationId == nil {
                        TextField("Title (optional — uses Codex’s name when available)", text: Binding(
                            get: { session.title },
                            set: { if !session.isClosing && !session.isPosting { session.title = $0 } }
                        ))
                            .textFieldStyle(.roundedBorder)
                            .disabled(session.isPosting || session.isClosing)
                    } else if session.isRenamingConversationTitle {
                        TextField("Discussion title", text: $session.renamedConversationTitle)
                            .textFieldStyle(.roundedBorder)
                            .onSubmit(session.renameConversationTitle)
                        Button("Save", action: session.renameConversationTitle)
                            .disabled(session.renamedConversationTitle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        Button("Cancel", action: session.cancelRenamingConversationTitle)
                    } else {
                        Text(session.title.isEmpty ? "Untitled discussion" : session.title)
                            .font(.headline)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .help(session.title)
                            .accessibilityIdentifier("discussion-title")
                        Button(action: session.beginRenamingConversationTitle) {
                            Label("Rename discussion", systemImage: "pencil")
                                .labelStyle(.iconOnly)
                        }
                        .help("Rename discussion")
                        .disabled(session.isPosting || session.isClosing)
                    }
                }
                .controlSize(.small)
                ViewThatFits(in: .horizontal) {
                    HStack {
                        showInDocumentButton
                        Spacer(minLength: 12)
                        headerActions
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        showInDocumentButton
                        HStack { Spacer(minLength: 0); headerActions }
                    }
                }
                .controlSize(.small)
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
                        Label("Unattached: \(reason.explanation)", systemImage: "link.badge.plus")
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
                .font(.callout)
            }
            if presentation == .standard { Divider() }
            if find.isVisible { ConversationFindBar(find: find) }
            if session.messages.isEmpty {
                if presentation == .standard {
                    ContentUnavailableView("No Messages Yet", systemImage: "bubble.left")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    EmptyView()
                }
            } else {
                ConversationTranscript(session: session, compact: presentation == .inline, find: find, compactHeight: inlineTranscriptHeight)
            }
            if !session.messages.isEmpty && showsMessageActions {
                HStack {
                    Menu {
                        NewAgentContextButton(session: session, agent: session.agent)
                    } label: {
                        Label("Discussion actions", systemImage: "ellipsis").labelStyle(.iconOnly)
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help("Discussion actions")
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
                VStack(alignment: .leading, spacing: 6) {
                    InlineNotice(message: failure)
                    if session.hasUnsavedInput {
                        Button("Retry save") { session.retrySave() }.disabled(session.isClosing)
                    }
                }
            }
            AgentComposer(
                session: session,
                settings: session.agentSettings,
                agent: session.agent,
                compact: presentation == .inline
            )
        }
        .textSelection(.enabled)
        .onAppear { session.retainAnchorSource(viewID: sourceViewID); session.editorAppeared() }
        .onDisappear { find.close(); session.releaseAnchorSource(viewID: sourceViewID); session.editorDisappeared() }
        .onChange(of: session.id) { _, _ in find.close() }
        .onChange(of: session.showSource) { _, _ in find.refresh() }
        .onChange(of: session.conversation?.messageVersion) { _, _ in find.refresh() }
        .task { await session.ensureMessagesLoaded(after: session.pageAfter) }
        .sheet(isPresented: Binding(
            get: { session.editingMessage != nil },
            set: { if !$0 && !session.isClosing && !session.isCorrecting { session.editingMessage = nil } }
        )) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Edit message").font(.headline)
                TextEditor(text: Binding(
                    get: { session.correctionText },
                    set: { if !session.isClosing && !session.isCorrecting { session.correctionText = $0 } }
                )).font(.body)
                    .scrollContentBackground(.hidden)
                    .padding(8)
                    .frame(height: 110)
                    .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 8))
                    .overlay { RoundedRectangle(cornerRadius: 8).stroke(Color(nsColor: .separatorColor)) }
                    .disabled(session.isCorrecting || session.isClosing)
                if let failure = session.failure { InlineNotice(message: failure) }
                HStack {
                    Button("Cancel") { session.editingMessage = nil }.disabled(session.isCorrecting || session.isClosing)
                    Spacer()
                    Button("Save") { session.saveCorrection() }
                        .buttonStyle(.borderedProminent).disabled(session.isCorrecting || session.isClosing)
                }
            }
            .padding(16)
            .frame(width: 440)
            .fixedSize(horizontal: false, vertical: true)
            .interactiveDismissDisabled(session.isCorrecting || session.isClosing)
        }
    }

    private func needsReattachment(_ anchor: DiscussionAnchor) -> Bool {
        switch anchor.attachment {
        case .attached(_, _, _, _): false
        case .unattached, .sourceUnavailable: true
        }
    }

    @ViewBuilder
    private var showInDocumentButton: some View {
        if let showInDocument, session.saved.scope == .inline,
           let anchor = session.anchor, case .attached = anchor.attachment {
            Button { showInDocument(session) } label: {
                Label("Show in document", systemImage: "text.viewfinder")
            }
            .fixedSize()
            .help("Open this discussion at its passage in the document")
        }
    }

    private var headerActions: some View {
        HStack(spacing: 8) {
            Toggle(isOn: $session.showSource) {
                Label("Show message source", systemImage: "chevron.left.forwardslash.chevron.right")
                    .labelStyle(.iconOnly)
            }
            .toggleStyle(.button)
            .help("Show message source")
            Button(action: session.copyDiscussion) {
                Label("Copy discussion", systemImage: "doc.on.doc").labelStyle(.iconOnly)
            }
            .help("Copy the complete discussion as Markdown")
            .disabled(session.saved.conversationId == nil || session.isCopyingDiscussion)
            resolutionButton
            Button(role: .destructive, action: session.requestDeletion) {
                Label("Delete discussion", systemImage: "trash").labelStyle(.iconOnly)
            }
            .help(session.agent.hasActiveRun ? "Stop the active Codex Ask before deleting this discussion" : "Delete discussion")
            .disabled(!session.canRequestDeletion)
            if let detach { DiscussionWindowMenu(session: session, openWindow: detach) }
        }
        .fixedSize()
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

/// Supplies dismissal only to composers inside the main discussion browser.
private struct DiscussionDismissActionKey: EnvironmentKey {
    static let defaultValue: (@MainActor @Sendable () -> Void)? = nil
}

extension EnvironmentValues {
    var dismissDiscussion: (@MainActor @Sendable () -> Void)? {
        get { self[DiscussionDismissActionKey.self] }
        set { self[DiscussionDismissActionKey.self] = newValue }
    }
}

/// AppKit supplies marked-text aware Enter handling. Shift+Enter remains a newline;
/// composing input is handled by NSTextView before any submission is considered.
struct HumanMessageComposer: NSViewRepresentable {
    @Environment(\.dismissDiscussion) private var dismissDiscussion
    @Binding var text: String
    let isEnabled: Bool
    var focusRequest: UUID? = nil
    var submitsOnReturn = true
    let send: @MainActor () -> Void
    var steerNow: (@MainActor () -> Void)? = nil
    var emptyUp: (@MainActor () -> Bool)? = nil
    var emptyEscape: (@MainActor () -> Bool)? = nil
    var skills: SkillCompletionSource? = nil
    let completion: SkillCompletionController

    func makeCoordinator() -> Coordinator { Coordinator(text: $text, send: send, skills: completion) }
    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = SkillComposerTextView.scrollableTextView()
        guard let textView = scrollView.documentView as? NSTextView else { return scrollView }
        scrollView.borderType = .noBorder
        scrollView.drawsBackground = false
        textView.isRichText = false
        textView.allowsUndo = true
        textView.drawsBackground = false
        textView.font = .preferredFont(forTextStyle: .body)
        textView.textContainerInset = NSSize(width: 8, height: 8)
        textView.textStorage?.setAttributedString(SkillMentionProjection.display(text, font: .preferredFont(forTextStyle: .body)))
        textView.delegate = context.coordinator
        textView.setAccessibilityLabel("Message")
        return scrollView
    }
    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let textView = scrollView.documentView as? NSTextView else { return }
        context.coordinator.isUpdatingView = true
        defer { context.coordinator.isUpdatingView = false }
        context.coordinator.text = $text
        context.coordinator.send = send
        context.coordinator.steerNow = steerNow
        context.coordinator.emptyUp = emptyUp
        context.coordinator.emptyEscape = emptyEscape
        context.coordinator.submitsOnReturn = submitsOnReturn
        context.coordinator.skills.source = skills
        if !isEnabled, context.coordinator.skills.isVisible {
            Task { @MainActor [weak coordinator = context.coordinator] in coordinator?.skills.dismiss() }
        }
        context.coordinator.dismissDiscussion = dismissDiscussion
        textView.isEditable = isEnabled
        if SkillMentionProjection.source(textView.attributedString()) != text, !textView.hasMarkedText() {
            textView.textStorage?.setAttributedString(SkillMentionProjection.display(text, font: .preferredFont(forTextStyle: .body)))
            Task { @MainActor [weak textView, weak coordinator = context.coordinator] in
                if let textView { coordinator?.skills.update(editor: textView, allowDiscovery: false) }
            }
        }
        if isEnabled, let focusRequest, context.coordinator.focusRequest != focusRequest,
           let window = textView.window {
            context.coordinator.focusRequest = focusRequest
            window.makeFirstResponder(textView)
        }
    }

    static func dismantleNSView(_ view: NSScrollView, coordinator: Coordinator) {
        coordinator.skills.endEditing()
    }

    /// TextKit measures actual wrapping at the proposed width, including a trailing empty line.
    /// The field grows through fifteen visible lines before its native scroller takes over.
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSScrollView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0,
              let view = nsView.documentView as? NSTextView, let font = view.font else { return nil }
        let storage = NSTextStorage(attributedString: SkillMentionProjection.display(text + "\n", font: font))
        let layout = NSLayoutManager()
        let container = NSTextContainer(size: NSSize(width: max(1, width - 16), height: .greatestFiniteMagnitude))
        container.lineFragmentPadding = view.textContainer?.lineFragmentPadding ?? 5
        storage.addLayoutManager(layout)
        layout.addTextContainer(container)
        layout.ensureLayout(for: container)
        let lineHeight = layout.defaultLineHeight(for: font)
        let minimumLines: CGFloat = completion.isVisible ? 1 : 2
        let height = min(lineHeight * 15, max(lineHeight * minimumLines, layout.usedRect(for: container).height)) + 16
        return CGSize(width: width, height: ceil(height))
    }

    /// Main-actor delegate forwards local edits and explicit ready submit actions.
    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        let skills: SkillCompletionController
        var isUpdatingView = false
        var text: Binding<String>
        var send: @MainActor () -> Void
        var steerNow: (@MainActor () -> Void)?
        var emptyUp: (@MainActor () -> Bool)?
        var emptyEscape: (@MainActor () -> Bool)?
        var submitsOnReturn = true
        var focusRequest: UUID?
        var dismissDiscussion: (@MainActor @Sendable () -> Void)?
        init(text: Binding<String>, send: @escaping @MainActor () -> Void, skills: SkillCompletionController) {
            self.text = text
            self.send = send
            self.skills = skills
        }
        func textDidChange(_ notification: Notification) {
            guard !isUpdatingView, let view = notification.object as? NSTextView else { return }
            text.wrappedValue = SkillMentionProjection.source(view.attributedString())
            view.typingAttributes = [.font: view.font ?? NSFont.preferredFont(forTextStyle: .body), .foregroundColor: NSColor.textColor]
            skills.update(editor: view, allowDiscovery: true)
        }
        func textViewDidChangeSelection(_ notification: Notification) {
            guard !isUpdatingView, let view = notification.object as? NSTextView else { return }
            skills.update(editor: view, allowDiscovery: false)
        }
        func textDidEndEditing(_ notification: Notification) { skills.dismiss() }
        func textView(_ textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
            if skills.handle(commandSelector, editor: textView) { return true }
            if !textView.hasMarkedText(), textView.string.isEmpty {
                if commandSelector == #selector(NSResponder.moveUp(_:)), emptyUp?() == true { return true }
                if commandSelector == #selector(NSResponder.cancelOperation(_:)), emptyEscape?() == true { return true }
            }
            if commandSelector == #selector(NSResponder.cancelOperation(_:)),
               !textView.hasMarkedText(), let dismissDiscussion {
                dismissDiscussion()
                return true
            }
            let isReturn = commandSelector == #selector(NSResponder.insertNewline(_:))
                || commandSelector == #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:))
            guard submitsOnReturn, isReturn,
                  !textView.hasMarkedText(),
                  NSApp.currentEvent?.modifierFlags.contains(.shift) != true else { return false }
            if NSApp.currentEvent?.modifierFlags.contains(.command) == true, let steerNow { steerNow() }
            else { send() }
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

/// Explicit continuity replacement keeps posted discussion and run evidence; the next Ask starts the provider.
struct NewAgentContextButton: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var agent: AgentRunPresentation

    var body: some View {
        if let conversationID = session.saved.conversationId {
            VStack(alignment: .leading, spacing: 6) {
                Button("Start new agent context") {
                    agent.resetContext(conversationID: conversationID) {
                        await session.loadMessages(after: session.pageAfter)
                    }
                }
                    .help("Keep posted history for the next Ask in a new Codex conversation. No agent starts now.")
                    .disabled(agent.hasActiveRun || agent.isStarting || session.isAdmittingAgentAction || session.isClosing)
                    .accessibilityIdentifier("new-agent-context")
                if let notice = session.newerContainmentPolicy {
                    Label("This context uses containment policy \(notice.contextVersion). Start a new context to use policy \(notice.currentVersion).", systemImage: "info.circle")
                        .font(.caption).foregroundStyle(.secondary)
                        .accessibilityIdentifier("newer-containment-policy")
                }
            }
        }
    }
}

extension UnattachedReason {
    /// Why the core kept the original evidence without a current attachment.
    var explanation: String {
        switch self {
        case .unverifiedFileIdentity: "the file's identity could not be verified"
        case .differentFileIdentity: "the file is not the one that was discussed"
        case .invalidCurrentSource: "the current source could not be read as valid text"
        case .originalRangeInvalid: "the original range is not valid in the saved source"
        case .removedContent: "the discussed text was removed"
        case let .duplicateMatch(occurrences): "the discussed text now appears \(occurrences) times"
        case .contextMismatch: "the surrounding text changed"
        case .relocationLimit: "the passage could not be relocated within the search limit"
        }
    }
}
