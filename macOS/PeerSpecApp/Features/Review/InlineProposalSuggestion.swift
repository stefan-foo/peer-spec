import SwiftUI

/// Shows exact changed passages and group decisions beside their originating discussion.
struct InlineProposalSuggestion: View {
    @ObservedObject var review: ProposalReviewSession
    let refine: (ProposalSummary) -> Void
    @State private var detail: ProposalDetail?
    @State private var failure: String?

    var body: some View {
        if let proposal = review.latestProposal {
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Label("Suggestion", systemImage: "text.badge.checkmark").font(.callout.weight(.medium))
                    Spacer()
                    Label(proposal.status.label, systemImage: proposal.status.symbol)
                        .font(.caption).foregroundStyle(.secondary)
                    Button { review.show(proposal) } label: {
                        Label("Full review", systemImage: "arrow.up.left.and.arrow.down.right").labelStyle(.iconOnly)
                    }.buttonStyle(.borderless).help("Full diff, source and preview")
                }.padding(8)
                Divider()
                if let detail, detail.summary.proposalId == proposal.proposalId {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 8) {
                            Text(detail.summary.rationale).font(.callout).textSelection(.enabled)
                            if detail.files.count > 1 {
                                Text("\(detail.files.count) files · accepted together")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                            ForEach(detail.files, id: \.relativePath) { file in
                                InlineProposalFile(file: file)
                            }
                        }.padding(8)
                    }.frame(minHeight: 90, idealHeight: 180, maxHeight: 230)
                    Divider()
                    HStack {
                        if review.proposals.contains(where: { $0.proposalId != proposal.proposalId }) || review.hasMore {
                            Menu {
                                ForEach(review.proposals.filter { $0.proposalId != proposal.proposalId }, id: \.proposalId) { prior in
                                    Button("\(prior.status.label) · \(prior.proposalId.prefix(8))") { review.show(prior) }
                                }
                                if review.hasMore { Button("More versions") { review.nextPage() } }
                            } label: {
                                Label("Other versions", systemImage: "clock.arrow.circlepath").labelStyle(.iconOnly)
                            }.menuStyle(.borderlessButton).fixedSize().help("Other suggestion versions")
                        }
                        Button { refine(proposal) } label: { Label("Refine", systemImage: "bubble.left") }
                            .help("Write a follow-up to Codex in this discussion")
                        Spacer()
                        if review.isDeciding { ProgressView().controlSize(.small) }
                        if proposal.status == .pending || proposal.status == .conflicted {
                            Button { review.decide(displayed: detail, accept: false) } label: {
                                Label("Reject", systemImage: "xmark")
                            }.disabled(requiresRecovery(proposal))
                        }
                        if proposal.status == .pending {
                            Button { review.decide(displayed: detail, accept: true) } label: {
                                Label("Accept", systemImage: "checkmark")
                            }.buttonStyle(.borderedProminent).disabled(requiresRecovery(proposal))
                        }
                    }.controlSize(.small).padding(8)
                    if let diagnostic = proposal.diagnostic {
                        Label(diagnostic, systemImage: "exclamationmark.triangle")
                            .font(.caption).foregroundStyle(.orange).padding(8)
                    }
                } else if let failure {
                    Text(failure).font(.caption).foregroundStyle(.red).padding(8)
                } else { ProgressView().controlSize(.small).padding(8) }
                if let failure = review.failure {
                    Text(failure).font(.caption).foregroundStyle(.red).textSelection(.enabled).padding(8)
                }
            }
            .background(Color.primary.opacity(0.025))
            .clipShape(RoundedRectangle(cornerRadius: 7))
            .overlay(RoundedRectangle(cornerRadius: 7).stroke(Color(nsColor: .separatorColor)))
            .disabled(review.isClosing || review.isDeciding)
            .task(id: "\(proposal.proposalId)/\(proposal.status)") {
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

    private func requiresRecovery(_ summary: ProposalSummary) -> Bool {
        summary.operationStatus == .preparing || summary.operationStatus == .recoveryRequired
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
