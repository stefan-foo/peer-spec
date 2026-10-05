import SwiftUI

/// A suggestion stays at its publication point. Continuing the discussion or deciding collapses it.
/// The core's presentation decides when it starts collapsed and which decisions it offers; the row reads it once
/// when shown and again when the review session reports that the core may answer differently. A decided suggestion
/// is always collapsed and is read only when the person expands it, so a long history costs no presentation reads.
struct InlineProposalSuggestion: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var review: ProposalReviewSession
    let proposal: ProposalSummary
    @State private var loaded: ProposalPresentation?
    @State private var failure: String?
    /// The reader's own choice; nil follows the core's `startsCollapsed`, which is always true for a decided
    /// suggestion, so a decided one needs no read to start collapsed.
    @State private var userExpansion: Bool?

    private var displayed: ProposalPresentation? {
        if let updated = review.presentation, updated.detail.summary.proposalId == proposal.proposalId { return updated }
        return loaded
    }
    private var isExpanded: Bool {
        userExpansion ?? displayed.map { !$0.transcript.startsCollapsed } ?? proposal.isOutstanding
    }
    /// Only an outstanding suggestion, or a decided one the person opened, needs the core's presentation. Expanding
    /// or collapsing an outstanding one does not change this, so it never re-reads the presentation.
    private var needsPresentation: Bool { proposal.isOutstanding || isExpanded }
    private var title: String { proposal.status == .accepted ? "Applied changes" : "Suggestion" }
    private var offersDecisions: Bool {
        displayed?.transcript.offersInlineDecisions == true && !review.isDeciding && !review.isClosing
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Button { userExpansion = !isExpanded } label: {
                    HStack(spacing: 6) {
                        Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                        Text(title)
                        Text(proposal.status.label).foregroundStyle(.secondary)
                        Text("· \(proposal.affectedPaths.count) \(proposal.affectedPaths.count == 1 ? "file" : "files")")
                            .foregroundStyle(.secondary)
                    }.font(.caption)
                }.buttonStyle(.plain)
                    .accessibilityLabel("\(isExpanded ? "Collapse" : "Expand") \(title.lowercased()), \(proposal.status.label)")
                    .accessibilityIdentifier("suggestion-toggle-\(proposal.proposalId)")
                Spacer()
                Button { review.show(proposal) } label: {
                    Label("Full review", systemImage: "arrow.up.left.and.arrow.down.right").labelStyle(.iconOnly)
                }.buttonStyle(.borderless).help("Full diff, source and preview")
            }
            if isExpanded {
                if let displayed {
                    Text(displayed.detail.summary.rationale).font(.callout).textSelection(.enabled)
                    ProposalSourceNotice(detail: displayed.detail)
                    ForEach(displayed.detail.files, id: \.relativePath) { file in
                        InlineProposalFile(file: file, review: review, presentation: displayed, showsDecisions: offersDecisions)
                    }
                    if offersDecisions {
                        HStack {
                            Button("Refresh") { review.refresh(proposal) }
                                .disabled(!displayed.decisions.refresh.isAvailable)
                                .help(displayed.decisions.refresh.help(available: "Check current files and recalculate non-conflicting changes"))
                            Spacer()
                            Button("Reject", systemImage: "xmark") { review.decide(displayed: displayed, accept: false) }
                                .disabled(!displayed.decisions.reject.isAvailable)
                                .help(displayed.decisions.reject.help(available: "Reject this suggestion without changing source files"))
                            Button("Accept all", systemImage: "checkmark") { review.decide(displayed: displayed, accept: true) }
                                .buttonStyle(.borderedProminent).disabled(!displayed.decisions.acceptAll.isAvailable)
                                .help(displayed.decisions.acceptAll.help(available: "Accept all remaining changes in this suggestion, across all files"))
                        }.controlSize(.small)
                    }
                    ProposalResolutionAction(session: session)
                    if let diagnostic = proposal.diagnostic {
                        InlineNotice(message: diagnostic, severity: .warning)
                    }
                } else if let failure {
                    InlineNotice(message: failure)
                } else { ProgressView().controlSize(.small) }
                if let failure = review.failure {
                    InlineNotice(message: failure)
                }
            }
        }
        .padding(8)
        .background(Color.primary.opacity(0.025), in: RoundedRectangle(cornerRadius: 7))
        .overlay(RoundedRectangle(cornerRadius: 7).stroke(Color(nsColor: .separatorColor)))
        .padding(.vertical, 4)
        .onChange(of: displayed?.transcript.startsCollapsed) { previous, collapsed in
            // Deciding or continuing the discussion collapses the suggestion; the reader may expand it again. The
            // first read of a decided suggestion the person just expanded is no such change and keeps it open.
            if previous == false, collapsed == true { userExpansion = nil }
        }
        .task(id: "\(proposal.proposalId)/\(proposal.status)/\(String(describing: proposal.operationStatus))/\(review.presentationRevision)/\(needsPresentation)") {
            guard needsPresentation else { return }
            // A decided version is retained evidence; it needs no second read unless its recorded state changed.
            if let current = loaded, current.isDecided, current.detail.summary.status == proposal.status,
               current.detail.summary.operationStatus == proposal.operationStatus { return }
            failure = nil
            do {
                let fresh = try await review.readPresentation(proposal)
                guard !Task.isCancelled else { return }
                loaded = fresh
            } catch {
                guard !Task.isCancelled else { return }
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }
}

/// Warns only about affected documents; the displayed diff already includes safely relocated edits.
struct ProposalSourceNotice: View {
    let detail: ProposalDetail
    var body: some View {
        if detail.acceptedBlockCount > 0 {
            Text("\(detail.acceptedBlockCount) \(detail.acceptedBlockCount == 1 ? "block accepted" : "blocks accepted")")
                .font(.caption).foregroundStyle(.secondary)
        }
        if let diagnostic = detail.acceptanceDiagnostic {
            InlineNotice(message: diagnostic, severity: .warning)
        } else if !detail.changedPaths.isEmpty {
            InlineNotice(message: "Changed since this suggestion: \(detail.changedPaths.joined(separator: ", ")). The diff shows non-conflicting changes at their current lines.", severity: .warning)
        }
    }
}

/// Starts at actual changes, keeping distant passages visibly separate with source line numbers.
struct InlineProposalFile: View {
    let file: ProposalFile
    @ObservedObject var review: ProposalReviewSession
    let presentation: ProposalPresentation
    /// Whether the surface offers per-block decisions; the core's decisions say whether each can be made.
    let showsDecisions: Bool

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 4) {
            Label(file.relativePath, systemImage: "doc.text")
                .font(.caption).textSelection(.enabled)
            ForEach(file.blocks, id: \.id) { block in
                ProposalTextView(source: "", lines: block.rows.map(ProposalDiffLine.init), fontSize: 12)
                    .frame(height: min(180, max(56, CGFloat(block.rows.count) * 18 + 24)))
                if showsDecisions {
                    HStack {
                        Spacer()
                        Button("Accept", systemImage: "checkmark") {
                            review.decide(displayed: presentation, accept: true, block: (file.relativePath, block.id))
                        }.controlSize(.small)
                            .disabled(!presentation.decisions.acceptBlock.isAvailable || review.isDeciding || review.isClosing)
                            .help(presentation.decisions.acceptBlock.help(available: "Accept only this changed block"))
                            .accessibilityIdentifier("accept-block-\(block.id)")
                    }
                }
            }
        }
    }
}

/// Explicit discussion resolution shared by proposal controls in the reader and transcript.
struct ProposalResolutionAction: View {
    @ObservedObject var session: ConversationSession
    var body: some View {
        if let conversation = session.conversation {
            Button(conversation.resolved ? "Reopen" : "Resolve", systemImage: conversation.resolved ? "arrow.uturn.backward" : "checkmark.circle") {
                session.toggleResolution()
            }.controlSize(.small).disabled(session.isClosing || session.isResolving)
                .help("Change discussion status without accepting or rejecting source changes")
        }
    }
}
