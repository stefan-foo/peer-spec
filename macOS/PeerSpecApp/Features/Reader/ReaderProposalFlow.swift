import Combine
import SwiftUI

/// Retained presentation of one immutable suggestion; its review session owns all source decisions.
/// `passages` are the core's placements over the displayed document; when empty, `diagnostic` says why.
struct ReaderProposalEntry {
    let session: ConversationSession
    let presentation: ProposalPresentation
    let relativePath: String
    let passages: [InlinePassage]
    let diagnostic: String?

    var detail: ProposalDetail { presentation.detail }
}

/// Reads the core's presentation of each discussion's latest suggestion for the open document, independently of
/// expanded discussion state. The core decides which suggestions are outstanding, which source span each changed
/// passage belongs to and its inert markup; this flow only keeps the placement that matches the displayed revision.
@MainActor
final class ReaderProposalFlow {
    var didChange: (() -> Void)?
    private(set) var entries: [ReaderProposalEntry] = []
    private var snapshot: DocumentSnapshot?
    private var sessions: [ConversationSession] = []
    private var outstanding: [ProposalSummary]?
    private var subscriptions: Set<AnyCancellable> = []
    private var loadTask: Task<Void, Never>?
    private var refreshTask: Task<Void, Never>?
    private var requestVersion: UInt64 = 0
    private var contentKey = ""

    func update(snapshot: DocumentSnapshot?, sessions: [ConversationSession], outstanding: [ProposalSummary]? = nil) {
        let documentChanged = self.snapshot?.revision != snapshot?.revision
            || self.snapshot?.relativePath != snapshot?.relativePath
            || self.snapshot?.specificationId != snapshot?.specificationId
        let sessionsChanged = self.sessions.map(ObjectIdentifier.init) != sessions.map(ObjectIdentifier.init)
        let proposalsChanged = self.outstanding != outstanding
        guard documentChanged || sessionsChanged || proposalsChanged else { return }
        requestVersion &+= 1
        refreshTask?.cancel()
        self.snapshot = snapshot
        self.sessions = sessions
        self.outstanding = outstanding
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
        outstanding = nil
    }

    private func refresh() {
        guard let snapshot else { return }
        // Only an outstanding suggestion is placed in the document, so a decided one is never read.
        let candidates: [(ConversationSession, ProposalSummary)]
        if let outstanding {
            candidates = outstanding.compactMap { summary in
                guard let session = sessions.first(where: { $0.saved.conversationId == summary.conversationId }) else { return nil }
                return (session, summary)
            }
        } else {
            candidates = sessions.compactMap { session in
                guard let latest = session.review.latestProposal, latest.isOutstanding else { return nil }
                return (session, latest)
            }
        }
        // The review session advances `presentationRevision` whenever the core may place or decide differently.
        let key = candidates.map {
            "\($0.1.proposalId)/\($0.1.status)/\(String(describing: $0.1.operationStatus))/\($0.0.review.presentationRevision)"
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
                    let presentation = try await session.review.readPresentation(summary)
                    guard !Task.isCancelled, version == requestVersion else { return }
                    guard let file = presentation.files.first(where: { $0.relativePath == snapshot.relativePath }) else { continue }
                    func entry(passages: [InlinePassage], diagnostic: String?) -> ReaderProposalEntry {
                        ReaderProposalEntry(session: session, presentation: presentation,
                            relativePath: snapshot.relativePath, passages: passages, diagnostic: diagnostic)
                    }
                    switch file.placement {
                    case let .placed(documentRevision, passages):
                        // Span indexes are valid only for the revision the core placed them against.
                        if documentRevision == snapshot.revision {
                            loaded.append(entry(passages: passages, diagnostic: nil))
                        } else {
                            loaded.append(entry(passages: [],
                                diagnostic: "The displayed document is out of date. Reload it to place this suggestion inline."))
                        }
                    case let .unplaced(reason):
                        // A suggestion decided since the list was read is not placed; the discussion's own row shows it.
                        if case .notOutstanding = reason { continue }
                        loaded.append(entry(passages: [], diagnostic: reason.explanation))
                    }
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
    let presentation: ProposalPresentation
    let relativePath: String
    let blockID: String
    private var detail: ProposalDetail { presentation.detail }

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
                Button { review.decide(displayed: presentation, accept: false) } label: {
                    Label("Reject", systemImage: "xmark")
                }
                if !presentation.isDecided {
                    Button("Accept all") { review.decide(displayed: presentation, accept: true) }
                        .help(presentation.decisions.acceptAll.help(
                            available: "Accept all remaining changes in this proposal, across all files"))
                        .disabled(!presentation.decisions.acceptAll.isAvailable)
                    Button { review.decide(displayed: presentation, accept: true, block: (relativePath, blockID)) } label: {
                        Label("Accept", systemImage: "checkmark")
                    }.buttonStyle(.borderedProminent).disabled(!presentation.decisions.acceptBlock.isAvailable)
                        .help(presentation.decisions.acceptBlock.help(available: "Accept only this changed block"))
                }
            }
            ProposalResolutionAction(session: session)
            ProposalSourceNotice(detail: detail)
            if let diagnostic = detail.summary.diagnostic { InlineNotice(message: diagnostic, severity: .warning) }
            if let failure = session.failure { InlineNotice(message: failure) }
            if let failure = review.failure { InlineNotice(message: failure) }
        }
        .controlSize(.small).padding(.vertical, 8)
        // A source operation in flight or awaiting recovery blocks every decision, including Reject.
        .disabled(review.isClosing || review.isDeciding
            || (!presentation.isDecided && !presentation.decisions.reject.isAvailable))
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
            if review.failure != nil {
                InlineNotice(message: message)
            } else {
                InlineNotice(message: message, severity: .information)
            }
            Spacer()
            Button { review.show(entry.detail.summary) } label: {
                Label("Full review", systemImage: "arrow.up.left.and.arrow.down.right")
            }.controlSize(.small)
        }.padding(.horizontal, 12).frame(height: 72)
    }
}
