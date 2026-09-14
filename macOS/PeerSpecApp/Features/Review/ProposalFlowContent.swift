import Foundation

/// One proposal passage placed over a verified source span in the current reader document.
struct ProposalFlowPlacement: Identifiable, Sendable, Equatable {
    let id: Int
    let spanIndex: Int
    let markup: String
}

/// Presentation output for inline proposal passages and any reason they could not be placed.
struct ProposalFlowContentResult: Sendable {
    let placements: [ProposalFlowPlacement]
    let diagnostic: String?
}

/// Maps immutable proposal edits to the source-map blocks of one exact document snapshot.
enum ProposalFlowContent {
    /// Computes escaped, inert HTML for each contiguous changed passage.
    static func compute(file: ProposalFile, snapshot: DocumentSnapshot) async -> ProposalFlowContentResult {
        guard file.relativePath == snapshot.relativePath else {
            return failure("The proposal file does not match the displayed document.")
        }
        guard file.beforeRevision == snapshot.revision else {
            return failure("The proposal is based on an older document revision. Refresh the proposal before placing it.")
        }
        guard Array(file.beforeSource.utf8) == Array(snapshot.source.utf8) else {
            return failure("The proposal source does not match the displayed document bytes.")
        }

        let diff = await ProposalDiff.compute(before: file.beforeSource, after: file.afterSource)
        guard let rows = diff.rows else { return failure(diff.diagnostic ?? "The proposal diff could not be placed.") }
        let changed = rows.indices.filter { rows[$0].kind != .context }
        guard !changed.isEmpty else { return failure("The proposal has no source changes to place.") }
        guard rows.contains(where: { $0.kind != .context && !isWhitespaceOnly($0.source) }) else {
            return failure("Whitespace-only proposal changes cannot be placed in the document.")
        }
        guard !snapshot.sourceSpans.isEmpty else { return failure("The document has no source spans for proposal placement.") }

        var runs: [[Int]] = []
        var current: [Int] = []
        for index in rows.indices {
            if rows[index].kind != .context {
                current.append(index)
            } else if !current.isEmpty {
                runs.append(current); current.removeAll(keepingCapacity: true)
            }
        }
        if !current.isEmpty { runs.append(current) }
        guard runs.count <= 64 else {
            return failure("The proposal has more than 64 changed passages. Review the complete proposal instead.")
        }

        var beforeOffsets = Array(repeating: 0, count: rows.count)
        var cursor = 0
        for index in rows.indices {
            beforeOffsets[index] = cursor
            if rows[index].beforeLineNumber != nil { cursor += Array(rows[index].source.utf8).count + lineEndingBytes(rows[index].lineEnding) }
        }

        var placements: [ProposalFlowPlacement] = []
        for (id, run) in runs.enumerated() {
            guard let firstIndex = run.first, let lastIndex = run.last else { continue }
            let start = beforeOffsets[firstIndex]
            let end = run.reduce(start) { partial, index in
                guard rows[index].beforeLineNumber != nil else { return partial }
                return partial + Array(rows[index].source.utf8).count + lineEndingBytes(rows[index].lineEnding)
            }
            guard let spanIndex = spanIndex(for: start, end: end, spans: snapshot.sourceSpans) else {
                return failure("A changed proposal passage has no adjacent document span.")
            }
            var first = firstIndex
            var contextBefore = 0
            while first > 0, rows[first - 1].kind == .context, contextBefore < 2 {
                first -= 1
                contextBefore += 1
            }
            var last = lastIndex
            var contextAfter = 0
            while last + 1 < rows.count, rows[last + 1].kind == .context, contextAfter < 2 {
                last += 1
                contextAfter += 1
            }
            placements.append(ProposalFlowPlacement(id: id, spanIndex: spanIndex,
                markup: markup(rows: Array(rows[first...last]))))
        }
        return ProposalFlowContentResult(placements: placements, diagnostic: nil)
    }

    private static func failure(_ diagnostic: String) -> ProposalFlowContentResult {
        ProposalFlowContentResult(placements: [], diagnostic: diagnostic)
    }

    private static func isWhitespaceOnly(_ source: String) -> Bool {
        source.unicodeScalars.allSatisfy { CharacterSet.whitespacesAndNewlines.contains($0) }
    }

    private static func lineEndingBytes(_ ending: ProposalLineEnding) -> Int {
        switch ending { case .lf: 1; case .crlf: 2; case .none: 0 }
    }

    private static func spanIndex(for start: Int, end: Int, spans: [SourceSpan]) -> Int? {
        let matching = spans.enumerated().filter { _, span in
            if start < end { return Int(span.startUtf8) < end && start < Int(span.endUtf8) }
            return Int(span.startUtf8) <= start && start < Int(span.endUtf8)
        }
        if let first = matching.first { return first.offset }
        if start == end {
            if let preceding = spans.enumerated().reversed().first(where: { Int($0.element.endUtf8) <= start }) { return preceding.offset }
            return spans.enumerated().first(where: { Int($0.element.startUtf8) >= start })?.offset
        }
        return nil
    }

    private static func markup(rows: [ProposalDiffLine]) -> String {
        let rowMarkup = rows.map { row in
            let kind: String
            let sign: String
            switch row.kind {
            case .context: kind = "context"; sign = " "
            case .removed: kind = "removed"; sign = "-"
            case .added: kind = "added"; sign = "+"
            }
            let before = row.beforeLineNumber.map(String.init) ?? ""
            let after = row.afterLineNumber.map(String.init) ?? ""
            let endingLabel: String?
            switch row.lineEnding {
            case .lf: endingLabel = nil
            case .crlf: endingLabel = "CRLF"
            case .none: endingLabel = "no newline"
            }
            let ending = endingLabel.map { " <span class=\"peer-spec-proposal-line-ending\">\(escape($0))</span>" } ?? ""
            return "<div class=\"peer-spec-proposal-row peer-spec-proposal-\(kind)\"><span class=\"peer-spec-proposal-number\"><span class=\"peer-spec-proposal-before-number\">\(escape(before))</span><span class=\"peer-spec-proposal-after-number\">\(escape(after))</span></span> <span class=\"peer-spec-proposal-sign\">\(sign)</span> <span class=\"peer-spec-proposal-source\">\(escape(row.source))</span>\(ending)</div>"
        }.joined()
        return "<div class=\"peer-spec-proposal-diff\">\(rowMarkup)</div>"
    }

    private static func escape(_ value: String) -> String {
        value.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
            .replacingOccurrences(of: "'", with: "&#39;")
    }
}
