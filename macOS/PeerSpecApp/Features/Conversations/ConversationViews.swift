import AppKit
import SwiftUI

/// Native conversation navigation, with one retained composer per saved draft.
struct ConversationsView: View {
    @ObservedObject var workspace: ConversationWorkspace
    let specificationID: String
    private var selection: Binding<String?> {
        Binding(get: { workspace.selectedDraftIDs[specificationID] },
                set: { workspace.selectedDraftIDs[specificationID] = $0 })
    }

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                Picker("Chat", selection: selection) {
                    Text("Select a chat").tag(String?.none)
                    ForEach(workspace.draftIDs[specificationID] ?? [], id: \.self) { id in
                        if let session = workspace.sessions[id] {
                            Text(session.title.isEmpty ? "Untitled draft" : session.title)
                                .tag(Optional(id))
                        }
                    }
                }
                Button("New Chat") {
                    Task { workspace.selectedDraftIDs[specificationID] = await workspace.newChat(specificationID: specificationID) }
                }
                .buttonStyle(.bordered)
            }
            if let failure = workspace.failure {
                Text(failure).foregroundStyle(.red).textSelection(.enabled)
            }
            if workspace.hasMoreDrafts[specificationID] == true {
                Button("More Chats") { Task { await workspace.load(specificationID: specificationID, nextPage: true) } }
            }
            if let selectedID = workspace.selectedDraftIDs[specificationID], let session = workspace.sessions[selectedID] {
                HStack {
                    Spacer()
                    Button("Detach") { workspace.detach(session) }
                        .buttonStyle(.bordered)
                }
                ConversationEditor(session: session).id(session.id)
            } else {
                ContentUnavailableView("Choose a Chat", systemImage: "bubble.left.and.bubble.right")
            }
        }
        .padding()
        .disabled(workspace.isClosing)
        .task(id: specificationID) {
            await workspace.load(specificationID: specificationID)
        }
    }
}

/// Shared native composer surrounding a single contained formatted transcript.
struct ConversationEditor: View {
    @ObservedObject var session: ConversationSession

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                TextField("Chat title", text: $session.title)
                    .textFieldStyle(.roundedBorder)
                    .disabled(session.saved.conversationId != nil || session.isSending || session.isClosing)
                Toggle("Source", isOn: $session.showSource)
                    .toggleStyle(.button)
                if let conversation = session.conversation {
                    Button(conversation.resolved ? "Reopen" : "Resolve") { session.toggleResolution() }
                        .buttonStyle(.bordered)
                }
            }
            if session.messages.isEmpty {
                ContentUnavailableView("No Messages Yet", systemImage: "bubble.left")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if session.showSource {
                ScrollView {
                    Text(session.messages.map { "You · version \($0.version)\n\($0.body)" }.joined(separator: "\n\n---\n\n"))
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
                    documentLink: { _, _, _ in }
                )
            }
            HStack {
                Button("First Messages") { Task { await session.loadMessages(after: 0) } }
                    .disabled(session.pageAfter == 0)
                Spacer()
                Button("Next Messages") {
                    if let last = session.messages.last {
                        Task { await session.loadMessages(after: last.ordinal) }
                    }
                }
                .disabled(!session.hasNextPage)
            }
            if let failure = session.failure {
                HStack {
                    Text(failure).foregroundStyle(.red).textSelection(.enabled)
                    Button("Retry Save") { session.retrySave() }
                }
            }
            HumanMessageComposer(text: $session.body, isEnabled: !session.isSending && !session.isClosing) { session.send() }
                .frame(minHeight: 85, maxHeight: 150)
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color(nsColor: .separatorColor)))
                .accessibilityLabel("Message")
            HStack {
                Text(session.isSaving ? "Saving draft…" : session.hasUnsavedInput ? "Draft not saved" : "Draft saved")
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(session.isSending ? "Sending…" : "Send Message") { session.send() }
                    .buttonStyle(.borderedProminent)
                    .disabled(!session.canSend)
            }
        }
        .task { await session.loadMessages(after: session.pageAfter) }
    }
}

/// AppKit supplies marked-text aware Enter handling. Shift+Enter remains a newline;
/// composing input is handled by NSTextView before any submission is considered.
private struct HumanMessageComposer: NSViewRepresentable {
    @Binding var text: String
    let isEnabled: Bool
    let send: @MainActor () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(text: $text, send: send) }
    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSTextView.scrollableTextView()
        guard let textView = scrollView.documentView as? NSTextView else { return scrollView }
        textView.isRichText = false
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
    }

    /// Main-actor delegate forwards local edits and explicit ready submit actions.
    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var text: Binding<String>
        var send: @MainActor () -> Void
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
    private let didClose: @MainActor () -> Void
    init(session: ConversationSession, didClose: @escaping @MainActor () -> Void) {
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
}
