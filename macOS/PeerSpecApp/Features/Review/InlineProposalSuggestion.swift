import SwiftUI

/// A suggestion stays at its publication point. Continuing the discussion or deciding collapses it.
struct InlineProposalSuggestion: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var review: ProposalReviewSession
    let proposal: ProposalSummary
    let hasFollowingMessage: Bool
    @State private var detail: ProposalDetail?
    @State private var failure: String?
    @State private var isExpanded = true

    private var displayed: ProposalDetail? {
        if let updated = review.detail, updated.summary.proposalId == proposal.proposalId { return updated }
        return detail
    }
    private var isOutstanding: Bool { proposal.status == .pending || proposal.status == .conflicted }
    private var title: String { proposal.status == .accepted ? "Applied changes" : "Suggestion" }
    private var canDecide: Bool {
        isOutstanding && !hasFollowingMessage && !review.isDeciding && !review.isClosing
            && proposal.operationStatus == nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Button { isExpanded.toggle() } label: {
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
                if let displayed, displayed.summary.proposalId == proposal.proposalId {
                    Text(displayed.summary.rationale).font(.callout).textSelection(.enabled)
                    ProposalSourceNotice(detail: displayed)
                    ForEach(displayed.files, id: \.relativePath) { file in
                        InlineProposalFile(file: file, review: review, detail: displayed, canDecide: canDecide)
                    }
                    if canDecide {
                        HStack {
                            Button("Refresh") { review.refresh(proposal) }
                                .help("Check current files and recalculate non-conflicting changes")
                            Spacer()
                            Button("Reject", systemImage: "xmark") { review.decide(displayed: displayed, accept: false) }
                            Button("Accept all", systemImage: "checkmark") { review.decide(displayed: displayed, accept: true) }
                                .buttonStyle(.borderedProminent).disabled(displayed.acceptanceDigest == nil)
                        }.controlSize(.small)
                    }
                    ProposalResolutionAction(session: session)
                    if let diagnostic = proposal.diagnostic {
                        Text(diagnostic).font(.caption).foregroundStyle(.orange)
                    }
                } else if let failure {
                    Text(failure).font(.caption).foregroundStyle(.red)
                } else { ProgressView().controlSize(.small) }
                if let failure = review.failure {
                    Text(failure).font(.caption).foregroundStyle(.red).textSelection(.enabled)
                }
            }
        }
        .padding(8)
        .background(Color.primary.opacity(0.025), in: RoundedRectangle(cornerRadius: 7))
        .overlay(RoundedRectangle(cornerRadius: 7).stroke(Color(nsColor: .separatorColor)))
        .padding(.vertical, 4)
        .onChange(of: proposal.status, initial: true) { _, _ in
            if !isOutstanding { isExpanded = false }
        }
        .onChange(of: hasFollowingMessage, initial: true) { _, continued in
            if continued { isExpanded = false }
        }
        .task(id: "\(proposal.proposalId)/\(proposal.status)/\(isExpanded)") {
            guard isExpanded else { return }
            detail = nil; failure = nil
            do {
                let loaded = try await review.readInlineSuggestion(proposal)
                guard !Task.isCancelled else { return }
                detail = loaded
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
            Label(diagnostic, systemImage: "exclamationmark.triangle")
                .font(.caption).foregroundStyle(.orange).textSelection(.enabled)
        } else if !detail.changedPaths.isEmpty {
            Label("Changed since this suggestion: \(detail.changedPaths.joined(separator: ", ")). The diff shows non-conflicting changes at their current lines.",
                  systemImage: "exclamationmark.triangle")
                .font(.caption).foregroundStyle(.orange).textSelection(.enabled)
        }
    }
}

/// Starts at actual changes, keeping distant passages visibly separate with source line numbers.
struct InlineProposalFile: View {
    let file: ProposalFile
    @ObservedObject var review: ProposalReviewSession
    let detail: ProposalDetail
    let canDecide: Bool

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 4) {
            Label(file.relativePath, systemImage: "doc.text")
                .font(.caption).textSelection(.enabled)
            ForEach(file.blocks, id: \.id) { block in
                ProposalTextView(source: "", lines: block.rows.map(ProposalDiffLine.init), fontSize: 12)
                    .frame(height: min(180, max(56, CGFloat(block.rows.count) * 18 + 24)))
                if canDecide {
                    HStack {
                        Spacer()
                        Button("Accept", systemImage: "checkmark") {
                            review.decide(displayed: detail, accept: true, block: (file.relativePath, block.id))
                        }.controlSize(.small).disabled(detail.acceptanceDigest == nil || review.isDeciding || review.isClosing)
                            .help("Accept only this changed block")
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
