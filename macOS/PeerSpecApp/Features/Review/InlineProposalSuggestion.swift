import SwiftUI

/// A suggestion stays at its publication point. Continuing the discussion or deciding collapses it.
struct InlineProposalSuggestion: View {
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
                        Text("Suggestion")
                        Text(proposal.status.label).foregroundStyle(.secondary)
                        Text("· \(proposal.affectedPaths.count) \(proposal.affectedPaths.count == 1 ? "file" : "files")")
                            .foregroundStyle(.secondary)
                    }.font(.caption)
                }.buttonStyle(.plain)
                    .accessibilityLabel("\(isExpanded ? "Collapse" : "Expand") suggestion, \(proposal.status.label)")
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
                    ForEach(displayed.files, id: \.relativePath) { file in InlineProposalFile(file: file) }
                    if canDecide {
                        HStack {
                            Button("Refresh") { review.refresh(proposal) }
                                .help("Check current files and recalculate non-conflicting changes")
                            Spacer()
                            Button("Reject", systemImage: "xmark") { review.decide(displayed: displayed, accept: false) }
                            Button("Accept", systemImage: "checkmark") { review.decide(displayed: displayed, accept: true) }
                                .buttonStyle(.borderedProminent).disabled(displayed.acceptanceDigest == nil)
                        }.controlSize(.small)
                    }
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
                failure = error.localizedDescription
            }
        }
    }
}

/// Warns only about affected documents; the displayed diff already includes safely relocated edits.
struct ProposalSourceNotice: View {
    let detail: ProposalDetail
    var body: some View {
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
private struct InlineProposalFile: View {
    let file: ProposalFile
    @State private var diff: ProposalDiffResult?

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 4) {
            Label(file.relativePath, systemImage: "doc.text")
                .font(.caption).textSelection(.enabled)
            if let rows = diff?.rows {
                ForEach(ProposalDiff.hunks(rows: rows)) { hunk in
                    if hunk.id > 0 {
                        Text("···").font(.caption.monospaced()).foregroundStyle(.secondary)
                            .accessibilityLabel("Unchanged lines omitted")
                    }
                    ProposalTextView(source: "", lines: hunk.rows, fontSize: 12)
                        .frame(height: min(180, max(56, CGFloat(hunk.rows.count) * 18 + 24)))
                }
            } else if let diagnostic = diff?.diagnostic {
                Text(diagnostic).font(.caption).foregroundStyle(.secondary)
            } else { ProgressView().controlSize(.small) }
        }
        .task(id: "\(file.beforeRevision)/\(file.afterRevision)") {
            diff = nil
            let result = await ProposalDiff.compute(before: file.beforeSource, after: file.afterSource)
            guard !Task.isCancelled else { return }
            diff = result
        }
    }
}
