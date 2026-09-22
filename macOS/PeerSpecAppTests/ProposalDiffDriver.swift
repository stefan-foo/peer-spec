import AppKit
import SwiftUI

/// Exercises exact diffs, native text rendering, inline placement and document bounds without a provider.
@main
@MainActor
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

        let passageBefore = (1...6_000).map { "line \($0)\n" }.joined()
        let passageAfter = passageBefore.replacingOccurrences(of: "line 30\n", with: "revised 30\n")
            .replacingOccurrences(of: "line 5500\n", with: "revised 5500\n")
        guard let passageRows = await ProposalDiff.compute(before: passageBefore, after: passageAfter).rows else {
            throw DriverError.failure("expected a passage diff")
        }
        let hunks = ProposalDiff.hunks(rows: passageRows)
        guard hunks.count == 2, hunks[0].rows.first?.beforeLineNumber == 27,
              hunks[1].rows.first?.beforeLineNumber == 5_497,
              hunks.flatMap(\.rows).filter({ $0.kind != .context }) == passageRows.filter({ $0.kind != .context }),
              Set(hunks.flatMap(\.rows).compactMap(\.beforeLineNumber)).count
                == hunks.flatMap(\.rows).compactMap(\.beforeLineNumber).count else {
            throw DriverError.failure("inline hunks must start near changes, retain every edit and avoid duplicate context")
        }
        guard ProposalDiff.hunks(rows: passageRows.filter { $0.kind == .context }).isEmpty else {
            throw DriverError.failure("unchanged content must not appear as a suggestion hunk")
        }

        guard ProposalDiff.reconstruct(rows: passageRows, side: .before) == passageBefore,
              ProposalDiff.reconstruct(rows: passageRows, side: .after) == passageAfter else {
            throw DriverError.failure("large diff did not preserve every source line")
        }
        try checkNativeRendering(rows: passageRows, expected: ["− line 5500", "+ revised 5500", "line 6000"])
        try checkNativeRendering(rows: hunks[1].rows, expected: ["− line 5500", "+ revised 5500"])
        let oversized = String(repeating: "x", count: 2 * 1024 * 1024 + 1)
        let refused = await ProposalDiff.compute(before: oversized, after: "")
        guard refused.rows == nil, refused.diagnostic?.contains("2,097,152 UTF-8 bytes") == true else {
            throw DriverError.failure("document byte limit was not enforced or did not identify its units")
        }
        let costly = String(repeating: "line\n", count: 1_001)
        let bounded = await ProposalDiff.compute(before: costly, after: costly)
        guard let unchangedRows = bounded.rows, unchangedRows.allSatisfy({ $0.kind == .context }) else {
            throw DriverError.failure("unchanged source was rejected by the former comparison limit")
        }

        let largeSnapshot = DocumentSnapshot(specificationId: "spec", relativePath: "large.md",
            source: passageBefore, html: "", revision: "large-before", outline: [],
            sourceSpans: [SourceSpan(startUtf8: 0, endUtf8: UInt64(passageBefore.utf8.count),
                text: passageBefore, kind: .text)])
        let largeFile = ProposalFile(relativePath: "large.md", beforeSource: passageBefore,
            afterSource: passageAfter, afterHtml: nil, beforeRevision: "large-before", afterRevision: "large-after", blocks: try await fixtureBlocks(before: passageBefore, after: passageAfter))
        let largeFlow = await ProposalFlowContent.compute(file: largeFile, snapshot: largeSnapshot)
        guard largeFlow.diagnostic == nil, largeFlow.placements.count == 2,
              largeFlow.placements[0].markup.contains("revised 30"),
              largeFlow.placements[1].markup.contains("revised 5500") else {
            throw DriverError.failure("large-file changes were not available in document flow")
        }

        let source = "intro\n日本語 <tag>\nend\n"
        let snapshot = DocumentSnapshot(specificationId: "spec", relativePath: "review.md",
            source: source, html: "", revision: "r1", outline: [],
            sourceSpans: [SourceSpan(startUtf8: 0, endUtf8: 6, text: "intro\n", kind: .text),
                          SourceSpan(startUtf8: 6, endUtf8: UInt64(source.utf8.count),
                              text: "日本語 <tag>\nend\n", kind: .text)])
        let file = ProposalFile(relativePath: "review.md", beforeSource: source,
            afterSource: "intro\n日本語 <changed>\nend\n", afterHtml: nil,
            beforeRevision: "r1", afterRevision: "r2", blocks: try await fixtureBlocks(before: source, after: "intro\n日本語 <changed>\nend\n"))
        let placed = await ProposalFlowContent.compute(file: file, snapshot: snapshot)
        guard placed.diagnostic == nil, placed.placements.count == 1,
              placed.placements[0].spanIndex == 1,
              placed.placements[0].markup.contains("&lt;changed&gt;"),
              placed.placements[0].markup.contains("peer-spec-proposal-added") else {
            throw DriverError.failure("proposal passage was not escaped and placed in its source block")
        }

        let insertion = ProposalFile(relativePath: "review.md", beforeSource: source,
            afterSource: "BOF\n" + source, afterHtml: nil,
            beforeRevision: "r1", afterRevision: "r2", blocks: try await fixtureBlocks(before: source, after: "BOF\n" + source))
        let bof = await ProposalFlowContent.compute(file: insertion, snapshot: snapshot)
        guard bof.placements.first?.spanIndex == 0 else { throw DriverError.failure("BOF insertion was not placed in the first span") }
        let stale = ProposalFile(relativePath: "review.md", beforeSource: source,
            afterSource: source + "tail\n", afterHtml: nil,
            beforeRevision: "old", afterRevision: "r2", blocks: [])
        let staleResult = await ProposalFlowContent.compute(file: stale, snapshot: snapshot)
        guard staleResult.placements.isEmpty, staleResult.diagnostic?.contains("older") == true else {
            throw DriverError.failure("stale proposal was not refused")
        }
        print("PROPOSAL_DIFF_DRIVER=PASS")
    }

    /// Supplies exact synthetic review blocks for placement-only fixtures.
    private static func fixtureBlocks(before: String, after: String) async throws -> [ProposalBlock] {
        guard let rows = try await proposalDiff(beforeSource: before, afterSource: after).rows else {
            throw DriverError.failure("Fixture comparison unavailable")
        }
        func text(_ row: ProposalDiffRow) -> String {
            row.source + (row.lineEnding == .lf ? "\n" : row.lineEnding == .crlf ? "\r\n" : "")
        }
        var blocks: [ProposalBlock] = []
        var index = 0
        var offset: UInt64 = 0
        while index < rows.count {
            if rows[index].kind == .context {
                offset += UInt64(text(rows[index]).utf8.count); index += 1; continue
            }
            let first = index
            let start = offset
            var replacement = ""
            while index < rows.count, rows[index].kind != .context {
                if rows[index].kind == .removed { offset += UInt64(text(rows[index]).utf8.count) }
                else { replacement += text(rows[index]) }
                index += 1
            }
            blocks.append(ProposalBlock(id: String(blocks.count), beforeStart: start, beforeEnd: offset,
                afterSource: replacement, rows: Array(rows[first..<index])))
        }
        return blocks
    }

    private static func checkNativeRendering(rows: [ProposalDiffLine], expected: [String]) throws {
        _ = NSApplication.shared
        let host = NSHostingView(rootView: ProposalTextView(source: "", lines: rows, fontSize: 12))
        host.frame = NSRect(x: 0, y: 0, width: 800, height: 400)
        host.layoutSubtreeIfNeeded()
        func findTextView(_ view: NSView) -> NSTextView? {
            if let text = view as? NSTextView { return text }
            for child in view.subviews {
                if let text = findTextView(child) { return text }
            }
            return nil
        }
        guard let text = findTextView(host), expected.allSatisfy({ text.string.contains($0) }),
              text.isSelectable, !text.isEditable else {
            throw DriverError.failure("native diff view did not expose large-file changes as selectable text")
        }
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
