import AppKit
import SwiftUI

/// Main-actor review state shared by one discussion's inline and detached presentations.
/// Rust owns immutable versions, source operations and every decision rule (`proposalPresentation`); this session
/// holds the presentation a window shows and sends the displayed evidence. Navigation never admits a decision.
@MainActor
final class ProposalReviewSession: ObservableObject {
    private let workbench: Workbench
    private let sourceDidChange: @MainActor (String, Set<String>) -> Void
    private let decisionDidFinish: @MainActor (String) async -> Void
    @Published private(set) var proposals: [ProposalSummary] = []
    @Published private(set) var latestProposal: ProposalSummary?
    /// The version the review window shows: the core's presentation of one proposal, replaced as a whole.
    @Published private(set) var presentation: ProposalPresentation?
    /// Advances whenever the core may answer a presentation differently, so shown suggestions read it again.
    @Published private(set) var presentationRevision: UInt64 = 0
    @Published private(set) var isLoading = false
    @Published private(set) var isDeciding = false
    @Published private(set) var isClosing = false
    @Published private(set) var hasMore = false
    @Published private(set) var failure: String?
    private var conversationID: String?
    private var loadGeneration: UInt64 = 0
    private var selectionGeneration: UInt64 = 0
    private var decisionTask: Task<Void, Never>?
    private var pendingReload: String?
    private var reviewWindow: ProposalReviewWindow?

    /// The exact evidence of the version the review window shows.
    var detail: ProposalDetail? { presentation?.detail }

    init(workbench: Workbench, sourceDidChange: @escaping @MainActor (String, Set<String>) -> Void,
         decisionDidFinish: @escaping @MainActor (String) async -> Void = { _ in }) {
        self.workbench = workbench
        self.sourceDidChange = sourceDidChange
        self.decisionDidFinish = decisionDidFinish
    }

    func load(conversationID: String, nextPage: Bool = false) async {
        guard !isClosing else { return }
        guard !isDeciding else { pendingReload = conversationID; return }
        self.conversationID = conversationID
        loadGeneration &+= 1
        let generation = loadGeneration
        let cursor = nextPage ? proposals.last?.ordinal ?? 0 : 0
        do {
            let page = try await workbench.listProposals(conversationId: conversationID, afterOrdinal: cursor)
            let latest = try await workbench.latestProposal(conversationId: conversationID)
            guard loadGeneration == generation, !isClosing, !isDeciding else { return }
            proposals = nextPage ? proposals + page : page
            latestProposal = latest
            if let selected = detail {
                let selection = selectionGeneration
                // A detached review can show a version outside the loaded history page.
                let retained = try await workbench.proposalPresentation(proposalId: selected.summary.proposalId)
                guard loadGeneration == generation, !isClosing, !isDeciding else { return }
                if selectionGeneration == selection,
                   detail?.summary.proposalId == selected.summary.proposalId,
                   (retained.detail.summary.status != selected.summary.status
                    || retained.detail.summary.operationStatus != selected.summary.operationStatus
                    || retained.detail.acceptanceDigest != selected.acceptanceDigest) {
                    presentation = retained
                }
            }
            hasMore = page.count == 50
            failure = nil
            presentationRevision &+= 1
        } catch {
            guard loadGeneration == generation else { return }
            failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    func nextPage() {
        guard hasMore, let conversationID else { return }
        Task { await load(conversationID: conversationID, nextPage: true) }
    }

    /// Reads the core's presentation of one suggestion: a current preview for an outstanding version and retained
    /// evidence for a decided one, with the decisions it offers and where it sits in the discussion and document.
    /// It renders one document per affected file, so callers read it once per shown suggestion and keep the result
    /// until `presentationRevision` advances.
    func readPresentation(_ proposal: ProposalSummary) async throws -> ProposalPresentation {
        guard proposal.conversationId == conversationID else {
            throw WorkbenchError.conflict("The suggestion belongs to a different discussion.")
        }
        return try await workbench.proposalPresentation(proposalId: proposal.proposalId)
    }

    /// Opens retained evidence in its own native window so the document remains visible beside it.
    func show(_ proposal: ProposalSummary) {
        guard !isDeciding, !isClosing, proposal.conversationId == conversationID else { return }
        selectionGeneration &+= 1
        let generation = selectionGeneration
        presentation = nil
        failure = nil
        isLoading = true
        if reviewWindow == nil {
            reviewWindow = ProposalReviewWindow(session: self) { [weak self] in self?.reviewWindow = nil }
        }
        reviewWindow?.window.makeKeyAndOrderFront(nil)
        Task {
            defer { if selectionGeneration == generation { isLoading = false } }
            do {
                let loaded = try await workbench.proposalPresentation(proposalId: proposal.proposalId)
                guard selectionGeneration == generation, !isClosing else { return }
                presentation = loaded
            } catch {
                guard selectionGeneration == generation else { return }
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }

    /// Sends only the currently displayed immutable identity, group digest and captured base.
    func decide(accept: Bool) {
        guard !isLoading, let presentation else { return }
        decide(displayed: presentation, accept: accept)
    }

    /// Inline and window decisions carry the exact evidence displayed by that presentation. They are sent only when
    /// the core's decisions for that evidence allow them; the decision commands revalidate every rule.
    func decide(displayed presented: ProposalPresentation, accept: Bool, block: (path: String, id: String)? = nil) {
        let displayed = presented.detail
        let availability = accept
            ? (block == nil ? presented.decisions.acceptAll : presented.decisions.acceptBlock)
            : presented.decisions.reject
        guard !isDeciding, !isClosing, displayed.summary.conversationId == conversationID,
              availability.isAvailable, !accept || displayed.acceptanceDigest != nil else { return }
        isDeciding = true
        loadGeneration &+= 1
        selectionGeneration &+= 1
        isLoading = false
        failure = nil
        decisionTask = Task {
            defer {
                isDeciding = false
                decisionTask = nil
                if let conversationID = pendingReload {
                    pendingReload = nil
                    Task { await load(conversationID: conversationID) }
                }
            }
            do {
                let result: ProposalDetail
                if accept, let acceptanceDigest = displayed.acceptanceDigest {
                    if let block {
                        result = try await workbench.acceptProposalBlock(proposalId: displayed.summary.proposalId,
                            groupDigest: displayed.summary.groupDigest, expectedBaseRevision: displayed.summary.baseRevision,
                            acceptanceDigest: acceptanceDigest, relativePath: block.path, blockId: block.id)
                    } else {
                        result = try await workbench.acceptReviewedProposal(proposalId: displayed.summary.proposalId,
                            groupDigest: displayed.summary.groupDigest, expectedBaseRevision: displayed.summary.baseRevision,
                            acceptanceDigest: acceptanceDigest)
                    }
                } else {
                    result = try await workbench.rejectProposal(proposalId: displayed.summary.proposalId,
                        groupDigest: displayed.summary.groupDigest, expectedBaseRevision: displayed.summary.baseRevision)
                }
                await settle(result)
                if accept {
                    sourceDidChange(result.summary.specificationId, block.map { Set([$0.path]) }
                        ?? Set(displayed.files.map(\.relativePath)))
                }
            } catch {
                failure = "Decision not confirmed: \(WorkbenchErrorPresentation.describe(error))"
                do {
                    let retained = try await workbench.proposalPresentation(proposalId: displayed.summary.proposalId)
                    adopt(retained)
                    if retained.detail.summary.status == (accept ? .accepted : .rejected) { failure = nil }
                    if accept && (retained.detail.summary.status == .accepted
                                  || retained.detail.acceptedBlockCount > displayed.acceptedBlockCount) {
                        sourceDidChange(retained.detail.summary.specificationId, Set(displayed.files.map(\.relativePath)))
                    }
                } catch {
                    failure = "Decision could not be reconciled: \(WorkbenchErrorPresentation.describe(error)). Review this version again before retrying."
                }
            }
            await decisionDidFinish(displayed.summary.specificationId)
        }
    }

    /// Shows a freshly read presentation and keeps the loaded summaries in step with it.
    private func adopt(_ fresh: ProposalPresentation) {
        presentation = fresh
        updateSummaries(fresh.detail.summary)
        presentationRevision &+= 1
    }

    /// A decision command returns only evidence, so the decisions that now apply are read from the core again.
    /// The decision itself is already recorded when that read fails.
    private func settle(_ result: ProposalDetail) async {
        updateSummaries(result.summary)
        do {
            presentation = try await workbench.proposalPresentation(proposalId: result.summary.proposalId)
        } catch {
            presentation = nil
            failure = "The decision was recorded, but the suggestion could not be read again: \(WorkbenchErrorPresentation.describe(error)). Review this version again."
        }
        presentationRevision &+= 1
    }

    private func updateSummaries(_ summary: ProposalSummary) {
        if latestProposal?.proposalId == summary.proposalId { latestProposal = summary }
        if let index = proposals.firstIndex(where: { $0.proposalId == summary.proposalId }) {
            proposals[index] = summary
        }
    }

    /// Refreshes explicit review after a source change without accepting any recalculated content.
    func refresh(_ proposal: ProposalSummary) {
        guard !isDeciding, !isClosing else { return }
        selectionGeneration &+= 1
        let generation = selectionGeneration
        Task {
            do {
                let updated = try await workbench.proposalPresentation(proposalId: proposal.proposalId)
                guard generation == selectionGeneration, !isClosing else { return }
                presentation = updated
                presentationRevision &+= 1
                failure = nil
            } catch {
                guard generation == selectionGeneration, !isClosing else { return }
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }

    /// Groups loaded versions under the message they follow: the committed answer, else the last message at
    /// publication, else the run. It must agree with `ProposalTranscriptPlacement.afterMessageId`, which the core
    /// answers per proposal; grouping needs the key for every loaded version before any presentation is read.
    func suggestions(after messageID: String) -> [ProposalSummary] {
        var all = proposals
        if let latestProposal, !all.contains(where: { $0.proposalId == latestProposal.proposalId }) {
            all.append(latestProposal)
        }
        return all.filter { ($0.afterMessageId ?? $0.runId) == messageID }
    }

    func beginClosing() { isClosing = true }
    func cancelClose() { isClosing = false }
    func prepareToClose() async { isClosing = true; await decisionTask?.value }
    func closeWindow() { if !isDeciding { reviewWindow?.window.close() } }
}

/// Owns a resizable review window; an admitted source operation must settle before it can close.
@MainActor
private final class ProposalReviewWindow: NSObject, NSWindowDelegate {
    let window: NSWindow
    private let session: ProposalReviewSession
    private let didClose: @MainActor () -> Void

    init(session: ProposalReviewSession, didClose: @escaping @MainActor () -> Void) {
        self.session = session
        self.didClose = didClose
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 880, height: 680),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        super.init()
        window.title = "Suggested changes"
        window.minSize = NSSize(width: 620, height: 420)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: ProposalReviewView(session: session))
        window.delegate = self
        window.center()
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool { !session.isDeciding }
    func windowWillClose(_ notification: Notification) { window.contentView = nil; didClose() }
}
