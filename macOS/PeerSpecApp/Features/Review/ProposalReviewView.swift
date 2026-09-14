import SwiftUI

extension ProposalStatus {
    var label: String {
        switch self {
        case .pending: "Pending"
        case .accepted: "Accepted"
        case .rejected: "Rejected"
        case .conflicted: "Conflict"
        }
    }
    var symbol: String {
        switch self {
        case .pending: "doc.badge.ellipsis"
        case .accepted: "checkmark.circle"
        case .rejected: "xmark.circle"
        case .conflicted: "exclamationmark.triangle"
        }
    }
}

/// Small thread-local entry points open immutable versions without granting file writes.
struct DiscussionProposals: View {
    @ObservedObject var review: ProposalReviewSession

    var body: some View {
        if !review.proposals.isEmpty {
            ScrollView {
                VStack(spacing: 4) {
                    ForEach(review.proposals, id: \.proposalId) { proposal in
                        Button { review.show(proposal) } label: {
                            HStack {
                                Image(systemName: "doc.text.magnifyingglass")
                                Text(proposal.affectedPaths.count == 1 ? proposal.affectedPaths[0] : "\(proposal.affectedPaths.count) files")
                                    .lineLimit(1).truncationMode(.middle)
                                Spacer()
                                Label(proposal.status.label, systemImage: proposal.status.symbol).font(.caption)
                                Image(systemName: "arrow.up.forward")
                            }
                        }
                        .buttonStyle(.bordered)
                        .help("Review this version’s additions and removals")
                        .disabled(review.isClosing || review.isDeciding)
                    }
                    if review.hasMore {
                        Button { review.nextPage() } label: {
                            Label("More versions", systemImage: "ellipsis").labelStyle(.iconOnly)
                        }.help("Load older proposal versions")
                    }
                }
            }
            .frame(height: min(110, CGFloat(review.proposals.count * 30 + (review.hasMore ? 28 : 0))))
        }
        if let failure = review.failure, review.detail == nil {
            Text(failure).font(.caption).foregroundStyle(.red).textSelection(.enabled)
        }
    }
}

/// Display modes never change the immutable source passed to a review decision.
private enum ProposalDisplay: String, CaseIterable {
    case changes = "Changes"
    case before = "Before"
    case after = "After"
    case current = "Current"
    case preview = "Preview"
}

/// Native decisions surround a read-only exact diff. Large comparisons retain full Before/After access.
struct ProposalReviewView: View {
    @ObservedObject var session: ProposalReviewSession
    @State private var selectedPath = ""
    @State private var mode: ProposalDisplay = .changes
    @State private var fontSize: CGFloat = 13

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if session.isLoading {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let detail = session.detail {
                HStack {
                    Label(detail.summary.status.label, systemImage: detail.summary.status.symbol).font(.headline)
                    if detail.files.count > 1 {
                        Text("\(detail.files.count) files · one group").font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if detail.summary.predecessorId != nil { Text("Revised suggestion").font(.caption).foregroundStyle(.secondary) }
                    Text(String(detail.summary.proposalId.prefix(8))).font(.caption.monospaced()).textSelection(.enabled)
                }
                Text(detail.summary.rationale).textSelection(.enabled).lineLimit(4)
                    .help(detail.summary.rationale)
                HStack {
                    Picker("File", selection: $selectedPath) {
                        ForEach(detail.files, id: \.relativePath) { file in
                            Text(file.relativePath).tag(file.relativePath)
                        }
                    }.labelsHidden()
                    Picker("View", selection: $mode) {
                        ForEach(ProposalDisplay.allCases.filter {
                            ($0 != .current || detail.currentFiles.contains { $0.relativePath == selectedPath })
                                && ($0 != .preview || detail.files.first { $0.relativePath == selectedPath }?.afterHtml != nil)
                        }, id: \.self) {
                            Text($0.rawValue).tag($0)
                        }
                    }.pickerStyle(.segmented).labelsHidden().frame(maxWidth: 360)
                    ControlGroup {
                        Button { fontSize = max(10, fontSize - 1) } label: {
                            Label("Zoom out", systemImage: "minus.magnifyingglass").labelStyle(.iconOnly)
                        }.help("Zoom out").keyboardShortcut("-", modifiers: .command)
                        Button { fontSize = min(28, fontSize + 1) } label: {
                            Label("Zoom in", systemImage: "plus.magnifyingglass").labelStyle(.iconOnly)
                        }.help("Zoom in").keyboardShortcut("+", modifiers: .command)
                    }.fixedSize()
                }
                if let file = detail.files.first(where: { $0.relativePath == selectedPath }) {
                    ProposalFileContent(file: file, current: detail.currentFiles.first { $0.relativePath == selectedPath },
                                        mode: mode, fontSize: fontSize)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                if let diagnostic = detail.summary.diagnostic {
                    Label(diagnostic, systemImage: "exclamationmark.triangle")
                        .font(.callout).foregroundStyle(.orange).textSelection(.enabled)
                }
                HStack {
                    if session.isDeciding { ProgressView().controlSize(.small) }
                    Spacer()
                    if detail.summary.status == .pending || detail.summary.status == .conflicted {
                        Button { session.decide(accept: false) } label: { Label("Reject", systemImage: "xmark") }
                            .disabled(session.isDeciding || session.isClosing || requiresRecovery(detail.summary))
                    }
                    if detail.summary.status == .pending {
                        Button { session.decide(accept: true) } label: { Label("Accept", systemImage: "checkmark") }
                            .buttonStyle(.borderedProminent)
                            .disabled(session.isDeciding || session.isClosing)
                    }
                }
            }
            if let failure = session.failure { Text(failure).foregroundStyle(.red).textSelection(.enabled) }
        }
        .padding(14)
        .onChange(of: session.detail?.summary.proposalId, initial: true) { _, _ in
            selectedPath = session.detail?.files.first?.relativePath ?? ""
            mode = .changes
        }
        .onChange(of: selectedPath) { _, path in
            if mode == .current, session.detail?.currentFiles.contains(where: { $0.relativePath == path }) != true {
                mode = .changes
            }
            if mode == .preview, session.detail?.files.first(where: { $0.relativePath == path })?.afterHtml == nil {
                mode = .changes
            }
        }
    }

    private func requiresRecovery(_ summary: ProposalSummary) -> Bool {
        summary.operationStatus == .preparing || summary.operationStatus == .recoveryRequired
    }
}

/// Computes bounded presentation differences independently of source authority and preserves exact-source views.
private struct ProposalFileContent: View {
    let file: ProposalFile
    let current: ProposalCurrentFile?
    let mode: ProposalDisplay
    let fontSize: CGFloat
    @State private var diff: ProposalDiffResult?
    @State private var previewPosition = CGPoint.zero

    var body: some View {
        Group {
            switch mode {
            case .before:
                ProposalTextView(source: file.beforeSource, lines: nil, fontSize: fontSize)
            case .after:
                ProposalTextView(source: file.afterSource, lines: nil, fontSize: fontSize)
            case .current:
                if let current, let bytes = current.bytes {
                    if let source = String(data: Data(bytes), encoding: .utf8) {
                        ProposalTextView(source: source, lines: nil, fontSize: fontSize)
                    } else {
                        ContentUnavailableView("Current file is not UTF-8", systemImage: "doc.badge.ellipsis",
                            description: Text("The original bytes are retained. This text view cannot decode them."))
                    }
                } else {
                    ContentUnavailableView("No current file", systemImage: "doc.badge.minus",
                        description: Text("The file was absent when the conflict was recorded."))
                }
            case .changes:
                if let diff, let lines = diff.rows {
                    ProposalTextView(source: "", lines: lines, fontSize: fontSize)
                } else if let diagnostic = diff?.diagnostic {
                    ContentUnavailableView("Large Comparison", systemImage: "doc.on.doc",
                        description: Text(diagnostic))
                } else { ProgressView() }
            case .preview:
                if let html = file.afterHtml {
                    RenderedDocumentView(html: html, revision: file.afterRevision, requestedOutline: nil,
                        generation: 0, position: $previewPosition, zoom: .constant(fontSize / 13),
                        assetLoader: { _, _ in
                            throw WorkbenchError.Unavailable(message: "Assets are not included in this proposal preview. Exact source remains available.")
                        }, documentLink: { _, _, _ in })
                } else {
                    ProposalTextView(source: file.afterSource, lines: nil, fontSize: fontSize)
                }
            }
        }
        .overlay(Rectangle().stroke(Color(nsColor: .separatorColor)))
        .task(id: "\(file.beforeRevision)/\(file.afterRevision)") {
            diff = nil
            let result = await ProposalDiff.compute(before: file.beforeSource, after: file.afterSource)
            guard !Task.isCancelled else { return }
            diff = result
        }
    }
}
