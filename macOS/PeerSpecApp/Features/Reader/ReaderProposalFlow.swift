import Combine
import SwiftUI

/// Retained presentation of one immutable suggestion; its review session owns all source decisions.
struct ReaderProposalEntry {
    let session: ConversationSession
    let detail: ProposalDetail
    let placements: [ProposalFlowPlacement]
    let diagnostic: String?
}

/// Loads bounded suggestion content for the open document independently of expanded discussion state.
@MainActor
final class ReaderProposalFlow {
    var didChange: (() -> Void)?
    private(set) var entries: [ReaderProposalEntry] = []
    private var snapshot: DocumentSnapshot?
    private var sessions: [ConversationSession] = []
    private var subscriptions: Set<AnyCancellable> = []
    private var loadTask: Task<Void, Never>?
    private var refreshTask: Task<Void, Never>?
    private var requestVersion: UInt64 = 0
    private var contentKey = ""

    func update(snapshot: DocumentSnapshot?, sessions: [ConversationSession]) {
        let documentChanged = self.snapshot?.revision != snapshot?.revision
            || self.snapshot?.relativePath != snapshot?.relativePath
            || self.snapshot?.specificationId != snapshot?.specificationId
        let sessionsChanged = self.sessions.map(ObjectIdentifier.init) != sessions.map(ObjectIdentifier.init)
        guard documentChanged || sessionsChanged else { return }
        requestVersion &+= 1
        refreshTask?.cancel()
        self.snapshot = snapshot
        self.sessions = sessions
        if sessionsChanged {
            subscriptions.removeAll()
            for session in sessions {
                session.review.objectWillChange.sink { [weak self] _ in
                    Task { @MainActor [weak self] in self?.refresh() }
                }.store(in: &subscriptions)
            }
            loadTask?.cancel()
            loadTask = Task {
                for session in sessions {
                    guard !Task.isCancelled else { return }
                    if let id = session.saved.conversationId { await session.review.load(conversationID: id) }
                }
            }
        }
        contentKey = ""
        entries = []
        refresh()
    }

    func cancel() {
        requestVersion &+= 1
        loadTask?.cancel()
        refreshTask?.cancel()
        subscriptions.removeAll()
        entries = []
        sessions = []
        snapshot = nil
    }

    private func refresh() {
        guard let snapshot else { return }
        let candidates = sessions.compactMap { session -> (ConversationSession, ProposalSummary)? in
            guard let summary = session.review.latestProposal,
                  summary.status == .pending || summary.status == .conflicted else { return nil }
            return (session, summary)
        }
        let key = candidates.map {
            "\($0.1.proposalId)/\($0.1.status)/\(String(describing: $0.1.operationStatus))/\($0.0.review.detail?.acceptanceDigest ?? "")"
        }.joined(separator: ";")
        guard key != contentKey else { return }
        contentKey = key
        requestVersion &+= 1
        let version = requestVersion
        refreshTask?.cancel()
        entries = []
        didChange?()
        refreshTask = Task {
            var loaded: [ReaderProposalEntry] = []
            for (session, summary) in candidates {
                do {
                    let detail = try await session.review.readInlineSuggestion(summary)
                    guard !Task.isCancelled, version == requestVersion else { return }
                    guard let file = detail.files.first(where: { $0.relativePath == snapshot.relativePath }) else { continue }
                    let content = await ProposalFlowContent.compute(file: file, snapshot: snapshot)
                    guard !Task.isCancelled, version == requestVersion else { return }
                    let exceedsMarkupLimit = content.placements.contains { $0.markup.utf16.count > 1_000_000 }
                    loaded.append(ReaderProposalEntry(session: session, detail: detail,
                        placements: exceedsMarkupLimit ? [] : content.placements,
                        diagnostic: exceedsMarkupLimit
                            ? "This suggestion exceeds the inline content limit. Review its exact source in full review."
                            : content.diagnostic))
                } catch {
                    guard !Task.isCancelled, version == requestVersion else { return }
                    // The shared review exposes failures and retained evidence in its full native review.
                    session.failure = "Suggestion unavailable: \(WorkbenchErrorPresentation.describe(error))"
                }
            }
            guard version == requestVersion else { return }
            entries = loaded
            didChange?()
        }
    }
}

/// Native block and whole-proposal decisions share the exact preview; resolution remains separate.
struct ReaderProposalActions: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var review: ProposalReviewSession
    let detail: ProposalDetail
    let relativePath: String
    let blockID: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Text("Suggestion")
                    .font(.caption).foregroundStyle(.secondary)
                Button { review.show(detail.summary) } label: {
                    Label("Full review", systemImage: "arrow.up.left.and.arrow.down.right").labelStyle(.iconOnly)
                }.help("Review all changed files")
                Spacer()
                if review.isDeciding { ProgressView().controlSize(.small) }
                Button { review.decide(displayed: detail, accept: false) } label: {
                    Label("Reject", systemImage: "xmark")
                }
                if detail.summary.status == .pending || detail.summary.status == .conflicted {
                    Button("Accept all") { review.decide(displayed: detail, accept: true) }
                        .help("Accept all remaining changes in this proposal, across all files")
                        .disabled(detail.acceptanceDigest == nil)
                    Button { review.decide(displayed: detail, accept: true, block: (relativePath, blockID)) } label: {
                        Label("Accept", systemImage: "checkmark")
                    }.buttonStyle(.borderedProminent).disabled(detail.acceptanceDigest == nil)
                        .help("Accept only this changed block")
                }
            }
            ProposalResolutionAction(session: session)
            ProposalSourceNotice(detail: detail)
            if let diagnostic = detail.summary.diagnostic { Text(diagnostic).font(.caption).foregroundStyle(.orange) }
            if let failure = session.failure { Text(failure).font(.caption).foregroundStyle(.red).textSelection(.enabled) }
            if let failure = review.failure { Text(failure).font(.caption).foregroundStyle(.red).textSelection(.enabled) }
        }
        .controlSize(.small).padding(.vertical, 8)
        .disabled(review.isClosing || review.isDeciding
            || detail.summary.operationStatus == .preparing || detail.summary.operationStatus == .recoveryRequired)
    }
}

/// Unplaceable suggestions remain discoverable without assigning them to an unrelated source block.
struct ReaderUnplacedProposals: View {
    let entries: [ReaderProposalEntry]
    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                ForEach(entries, id: \.detail.summary.proposalId) { entry in
                    ReaderUnplacedProposal(entry: entry, review: entry.session.review)
                }
            }
        }.background(.bar)
    }
}


/// Keeps application failures readable when changed source prevents inline placement.
private struct ReaderUnplacedProposal: View {
    let entry: ReaderProposalEntry
    @ObservedObject var review: ProposalReviewSession
    private var message: String {
        review.failure ?? entry.detail.acceptanceDiagnostic ?? entry.diagnostic
            ?? "This suggestion cannot be shown inline."
    }
    var body: some View {
        HStack(spacing: 12) {
            Label(message, systemImage: review.failure == nil ? "text.badge.magnifyingglass" : "exclamationmark.triangle")
                .font(.caption).foregroundStyle(review.failure == nil ? Color.primary : Color.red)
                .lineLimit(3).help(message).textSelection(.enabled)
            Spacer()
            Button { review.show(entry.detail.summary) } label: {
                Label("Full review", systemImage: "arrow.up.left.and.arrow.down.right")
            }.controlSize(.small)
        }.padding(.horizontal, 12).frame(height: 72)
    }
}
