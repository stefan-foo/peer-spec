import SwiftUI

/// Isolated interaction study: real native controls with local sample state, no source or provider operations.
@main
struct InlineReviewStudy: App {
    var body: some Scene {
        Window("Inline Review — Layout Study", id: "inline-review-study") {
            InlineReviewDocument()
                .frame(minWidth: 640, minHeight: 620)
        }
        .defaultSize(width: 920, height: 820)
        .commands { CommandGroup(replacing: .newItem) {} }
    }
}

/// Demonstrates one continuous document with independent suggestion and discussion visibility.
private struct InlineReviewDocument: View {
    @State private var discussionExpanded = true
    @State private var secondDiscussionExpanded = false
    @State private var reply = ""
    @State private var replies: [String] = []
    @State private var decision: StudyDecision = .pending
    @State private var isRefining = false
    @State private var resolved = false
    @State private var request: StudyRequest?
    @FocusState private var replyFocused: Bool

    private let original = "When saving a suggestion, replace the file with the proposed contents."
    private let proposed = "Before saving a suggestion, verify that the file still matches the reviewed revision. If it changed, keep the external edit and request a fresh review."

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 25) {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Source safety").font(.largeTitle.weight(.semibold))
                    Text("Specification · Local workbench")
                        .font(.subheadline).foregroundStyle(.secondary)
                }.padding(.leading, 36)

                Text("Review proposed changes where they affect the specification. The document remains the main reading surface.")
                    .padding(.leading, 36)

                VStack(alignment: .leading, spacing: 10) {
                    Text("Saving a suggestion").font(.title2.weight(.semibold)).padding(.leading, 36)
                    HStack(alignment: .top, spacing: 10) {
                        Button {
                            discussionExpanded.toggle()
                        } label: {
                            Image(systemName: discussionExpanded ? "bubble.left.fill" : "bubble.left")
                                .frame(width: 26, height: 26)
                        }
                        .buttonStyle(.borderless)
                        .help(discussionExpanded ? "Collapse discussion" : "Expand discussion")
                        .accessibilityLabel(discussionExpanded ? "Collapse discussion" : "Expand discussion")
                        .accessibilityIdentifier("study-discussion-toggle")

                        VStack(alignment: .leading, spacing: 0) {
                            if decision == .pending {
                                HStack(spacing: 10) {
                                    Text("Suggested change").font(.caption).foregroundStyle(.secondary)
                                    Spacer()
                                    Button("Refine") {
                                        discussionExpanded = true
                                        isRefining = true
                                        replyFocused = true
                                    }
                                    Button("Reject") { decision = .rejected }
                                    Button("Accept") { decision = .accepted }
                                        .buttonStyle(.borderedProminent)
                                }
                                .controlSize(.small)
                                .padding(.bottom, 8)
                                changedParagraph(original, added: false)
                                changedParagraph(proposed, added: true)
                            } else {
                                Text(decision == .accepted ? proposed : original)
                                    .textSelection(.enabled)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                HStack(spacing: 5) {
                                    Label(decision == .accepted ? "Applied" : "Rejected",
                                          systemImage: decision == .accepted ? "checkmark" : "xmark")
                                        .font(.caption).foregroundStyle(.secondary)
                                    Spacer()
                                }.padding(.top, 8)
                            }

                            if discussionExpanded { discussion.padding(.top, 14) }
                        }
                    }
                }

                VStack(alignment: .leading, spacing: 10) {
                    Text("Discussion history").font(.title2.weight(.semibold)).padding(.leading, 36)
                    HStack(alignment: .top, spacing: 10) {
                        Button { secondDiscussionExpanded.toggle() } label: {
                            Image(systemName: secondDiscussionExpanded ? "bubble.left.fill" : "bubble.left")
                                .frame(width: 26, height: 26)
                        }
                        .buttonStyle(.borderless)
                        .help("Expand or collapse discussion")
                        .accessibilityLabel("Toggle history discussion")
                        VStack(alignment: .leading, spacing: 12) {
                            Text("Accepting a suggestion and resolving its discussion are separate actions. Earlier proposals and replies remain available.")
                            if secondDiscussionExpanded {
                                VStack(alignment: .leading, spacing: 8) {
                                    Text("You").font(.callout.weight(.semibold))
                                    Text("Keep this thread available after accepting the edit.")
                                    TextField("Reply…", text: .constant(""))
                                        .textFieldStyle(.roundedBorder)
                                        .disabled(true)
                                }
                                .padding(.leading, 14)
                                .overlay(alignment: .leading) { Rectangle().fill(.separator).frame(width: 1) }
                            }
                        }
                    }
                }

                VStack(alignment: .leading, spacing: 10) {
                    Text("Recovery").font(.title2.weight(.semibold))
                    Text("If saving cannot be confirmed, retain the before and proposed contents. Show the current file so the reviewer can decide how to continue.")
                }.padding(.leading, 36)
            }
            .font(.body)
            .lineSpacing(3)
            .frame(maxWidth: 790, alignment: .leading)
            .padding(.horizontal, 30)
            .padding(.vertical, 30)
            .frame(maxWidth: .infinity)
        }
        .background(Color(nsColor: .textBackgroundColor))
        .toolbar {
            ToolbarItem(placement: .navigation) {
                Label("requirements.md", systemImage: "doc.text")
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    decision = .pending
                    discussionExpanded = true
                    secondDiscussionExpanded = false
                    reply = ""
                    replies = []
                    isRefining = false
                    resolved = false
                    request = nil
                } label: {
                    Label("Reset study", systemImage: "arrow.counterclockwise")
                }.help("Reset the sample layout")
            }
        }
    }

    private var discussion: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text(resolved ? "Resolved" : "Discussion").font(.callout.weight(.medium))
                Text("\(2 + replies.count)").font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button {
                    resolved.toggle()
                } label: {
                    Label(resolved ? "Reopen discussion" : "Resolve discussion",
                          systemImage: resolved ? "arrow.uturn.backward" : "checkmark.circle")
                        .labelStyle(.iconOnly)
                }
                .buttonStyle(.borderless)
                .help(resolved ? "Reopen discussion" : "Resolve discussion")
                Menu {
                    Button("Collapse Discussion") { discussionExpanded = false }
                    Button(resolved ? "Reopen Discussion" : "Resolve Discussion") { resolved.toggle() }
                } label: {
                    Image(systemName: "ellipsis")
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .help("Discussion actions")
            }
            message(author: "You", text: "What happens if someone edits this file while the suggestion is open?")
            message(author: "Codex", text: "Check the reviewed revision before writing. The proposed wording above makes that condition explicit.")
            ForEach(replies.indices, id: \.self) { index in message(author: "You", text: replies[index]) }
            HStack(spacing: 10) {
                Button {
                    request = StudyRequest(intent: "Answer", commentCount: 2 + replies.count)
                } label: {
                    Label("Ask agent", systemImage: "bubble.left.and.text.bubble.right")
                }
                .help("Request an answer using the posted discussion")
                Button {
                    request = StudyRequest(intent: isRefining ? "Refinement" : "Suggested edit",
                                           commentCount: 2 + replies.count)
                    isRefining = false
                } label: {
                    Label("Request edit", systemImage: "pencil.line")
                }
                .help("Request suggested changes using posted comments; files change only after Accept")
                Spacer()
            }
            .controlSize(.small)
            .disabled(request != nil)
            if let request {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Sample request · \(request.intent) · \(request.commentCount) posted comments")
                        .font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    Button { self.request = nil } label: {
                        Label("Stop sample request", systemImage: "stop.fill").labelStyle(.iconOnly)
                    }
                    .help("Stop sample request")
                    .controlSize(.small)
                }
            }
            if isRefining {
                HStack {
                    Text("Post your guidance, then request an edit")
                        .font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    Button { isRefining = false } label: { Image(systemName: "xmark") }
                        .buttonStyle(.borderless).help("Cancel refinement")
                }
            }
            TextField(isRefining ? "How should this change be refined?" : "Reply…", text: $reply, axis: .vertical)
                .textFieldStyle(.roundedBorder)
                .lineLimit(2...5)
                .focused($replyFocused)
            HStack {
                Spacer()
                Button("Post comment") {
                    replies.append(reply)
                    reply = ""
                    resolved = false
                }
                .controlSize(.small)
                .disabled(reply.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(.leading, 14)
        .overlay(alignment: .leading) { Rectangle().fill(.separator).frame(width: 1) }
    }

    private func message(author: String, text: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(author).font(.callout.weight(.semibold))
            Text(text).textSelection(.enabled)
        }
    }

    private func changedParagraph(_ text: String, added: Bool) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Text(added ? "+" : "−").font(.body.monospaced()).foregroundStyle(added ? .green : .red)
                .frame(width: 12)
            Text(text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 9)
        .background((added ? Color.green : Color.red).opacity(0.10))
    }
}

/// Local study outcome only; this executable does not apply edits to specification files.
private enum StudyDecision {
    case pending, accepted, rejected
}

/// Frozen sample input only; no provider starts and later comments do not change this request.
private struct StudyRequest {
    let intent: String
    let commentCount: Int
}
