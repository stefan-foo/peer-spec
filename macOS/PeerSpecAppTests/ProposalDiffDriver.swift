import AppKit
import SwiftUI

/// Exercises exact diffs, native text rendering and document bounds without a provider. Hunks, inline placement and
/// markup are the core's rules and are tested there.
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
        // Hunking is the core's rule (covered by its own tests); the native side only presents what it returns.
        let passageOutput = try await proposalDiff(beforeSource: passageBefore, afterSource: passageAfter)
        guard let hunks = passageOutput.hunks?.map({ $0.rows.map(ProposalDiffLine.init) }), hunks.count == 2,
              hunks[1].contains(where: { $0.kind == .added && $0.source == "revised 5500" }) else {
            throw DriverError.failure("the core did not return each changed passage of a complete diff as a hunk")
        }

        guard ProposalDiff.reconstruct(rows: passageRows, side: .before) == passageBefore,
              ProposalDiff.reconstruct(rows: passageRows, side: .after) == passageAfter else {
            throw DriverError.failure("large diff did not preserve every source line")
        }
        try checkNativeRendering(rows: passageRows, expected: ["− line 5500", "+ revised 5500", "line 6000"])
        try checkNativeRendering(rows: hunks[1], expected: ["− line 5500", "+ revised 5500"])
        let oversized = String(repeating: "x", count: 2 * 1024 * 1024 + 1)
        let refused = await ProposalDiff.compute(before: oversized, after: "")
        guard refused.rows == nil, refused.diagnostic?.contains("2,097,152 UTF-8 bytes") == true else {
            throw DriverError.failure("document byte limit was not enforced or did not identify its units")
        }
        guard try await proposalDiff(beforeSource: oversized, afterSource: "").hunks == nil else {
            throw DriverError.failure("a refused comparison must not return hunks")
        }
        let costly = String(repeating: "line\n", count: 1_001)
        let bounded = await ProposalDiff.compute(before: costly, after: costly)
        guard let unchangedRows = bounded.rows, unchangedRows.allSatisfy({ $0.kind == .context }) else {
            throw DriverError.failure("unchanged source was rejected by the former comparison limit")
        }
        print("PROPOSAL_DIFF_DRIVER=PASS")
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
