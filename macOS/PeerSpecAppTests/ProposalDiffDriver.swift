import Foundation

/// Exercises byte-sensitive proposal diff reconstruction and refusal bounds without a live app or provider.
@main
struct ProposalDiffDriver {
    static func main() async throws {
        let before = "alpha\r\nCafe\u{301}\nfinal"
        let after = "alpha\nCafé\r\nfinal\n"
        let result = await ProposalDiff.compute(before: before, after: after)
        guard let rows = result.rows, result.diagnostic == nil else {
            throw DriverError.failure("expected a bounded diff")
        }
        guard Array(ProposalDiff.reconstruct(rows: rows, side: .before).utf8) == Array(before.utf8),
              Array(ProposalDiff.reconstruct(rows: rows, side: .after).utf8) == Array(after.utf8) else {
            throw DriverError.failure("diff rows did not reconstruct exact UTF-8 source")
        }
        guard rows.contains(where: { $0.lineEnding == .crlf }),
              rows.contains(where: { $0.lineEnding == .none }) else {
            throw DriverError.failure("diff rows did not retain CRLF and no-final-newline evidence")
        }

        let passageBefore = (1...80).map { "line \($0)\n" }.joined()
        let passageAfter = passageBefore.replacingOccurrences(of: "line 30\n", with: "revised 30\n")
            .replacingOccurrences(of: "line 60\n", with: "revised 60\n")
        guard let passageRows = await ProposalDiff.compute(before: passageBefore, after: passageAfter).rows else {
            throw DriverError.failure("expected a passage diff")
        }
        let hunks = ProposalDiff.hunks(rows: passageRows)
        guard hunks.count == 2, hunks[0].rows.first?.beforeLineNumber == 27,
              hunks[1].rows.first?.beforeLineNumber == 57,
              hunks.flatMap(\.rows).filter({ $0.kind != .context }) == passageRows.filter({ $0.kind != .context }),
              Set(hunks.flatMap(\.rows).compactMap(\.beforeLineNumber)).count
                == hunks.flatMap(\.rows).compactMap(\.beforeLineNumber).count else {
            throw DriverError.failure("inline hunks must start near changes, retain every edit and avoid duplicate context")
        }
        guard ProposalDiff.hunks(rows: passageRows.filter { $0.kind == .context }).isEmpty else {
            throw DriverError.failure("unchanged content must not appear as a suggestion hunk")
        }

        let oversized = String(repeating: "line\n", count: ProposalDiff.maximumLines + 1)
        let refused = await ProposalDiff.compute(before: oversized, after: "")
        guard refused.rows == nil, refused.diagnostic?.contains("2,000-line") == true else {
            throw DriverError.failure("large line diff was not refused")
        }
        let costly = String(repeating: "line\n", count: 1_001)
        let bounded = await ProposalDiff.compute(before: costly, after: costly)
        guard bounded.rows == nil, bounded.diagnostic?.contains("work limit") == true else {
            throw DriverError.failure("diff work limit was not enforced")
        }

        let source = "intro\n日本語 <tag>\nend\n"
        let snapshot = DocumentSnapshot(relativePath: "review.md", source: source, revision: "r1",
            sourceSpans: [SourceSpan(startUtf8: 0, endUtf8: 6),
                          SourceSpan(startUtf8: 6, endUtf8: UInt64(source.utf8.count))])
        let file = ProposalFile(relativePath: "review.md", beforeSource: source,
            afterSource: "intro\n日本語 <changed>\nend\n", beforeRevision: "r1")
        let placed = await ProposalFlowContent.compute(file: file, snapshot: snapshot)
        guard placed.diagnostic == nil, placed.placements.count == 1,
              placed.placements[0].spanIndex == 1,
              placed.placements[0].markup.contains("&lt;changed&gt;"),
              placed.placements[0].markup.contains("peer-spec-proposal-added") else {
            throw DriverError.failure("proposal passage was not escaped and placed in its source block")
        }

        let insertion = ProposalFile(relativePath: "review.md", beforeSource: source,
            afterSource: "BOF\n" + source, beforeRevision: "r1")
        let bof = await ProposalFlowContent.compute(file: insertion, snapshot: snapshot)
        guard bof.placements.first?.spanIndex == 0 else { throw DriverError.failure("BOF insertion was not placed in the first span") }
        let stale = ProposalFile(relativePath: "review.md", beforeSource: source,
            afterSource: source + "tail\n", beforeRevision: "old")
        let staleResult = await ProposalFlowContent.compute(file: stale, snapshot: snapshot)
        guard staleResult.placements.isEmpty, staleResult.diagnostic?.contains("older") == true else {
            throw DriverError.failure("stale proposal was not refused")
        }
        print("PROPOSAL_DIFF_DRIVER=PASS")
    }

    private enum DriverError: LocalizedError {
        case failure(String)

        var errorDescription: String? {
            switch self {
            case let .failure(message): message
            }
        }
    }
}

enum SourceSpanKind { case text }
struct SourceSpan: Sendable {
    let startUtf8: UInt64
    let endUtf8: UInt64
}
struct DocumentSnapshot: Sendable {
    let relativePath: String
    let source: String
    let revision: String
    let sourceSpans: [SourceSpan]
}
struct ProposalFile: Sendable {
    let relativePath: String
    let beforeSource: String
    let afterSource: String
    let beforeRevision: String
}
