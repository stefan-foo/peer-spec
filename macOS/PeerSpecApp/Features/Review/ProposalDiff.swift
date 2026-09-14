import AppKit
import SwiftUI

/// Identifies whether a rendered diff row belongs to the retained before or proposed after source.
enum ProposalDiffSide: Sendable, Equatable {
    case before
    case after
}

/// Preserves the source line ending so a diff never treats CRLF and LF as the same change.
enum ProposalLineEnding: Sendable, Equatable {
    case lf
    case crlf
    case none

    fileprivate var bytes: [UInt8] {
        switch self {
        case .lf: [0x0A]
        case .crlf: [0x0D, 0x0A]
        case .none: []
        }
    }

    fileprivate var indicator: String? {
        switch self {
        case .lf: nil
        case .crlf: "CRLF"
        case .none: "no newline"
        }
    }
}

/// Gives a native diff row its semantic change state and retained source line numbers.
enum ProposalDiffLineKind: Sendable, Equatable {
    case context
    case removed
    case added
}

/// One bounded, byte-sensitive source line suitable for native diff rendering and exact reconstruction.
struct ProposalDiffLine: Sendable, Equatable {
    let kind: ProposalDiffLineKind
    let beforeLineNumber: Int?
    let afterLineNumber: Int?
    let source: String
    let lineEnding: ProposalLineEnding

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.kind == rhs.kind && lhs.beforeLineNumber == rhs.beforeLineNumber
            && lhs.afterLineNumber == rhs.afterLineNumber && lhs.lineEnding == rhs.lineEnding
            && lhs.source.utf8.elementsEqual(rhs.source.utf8)
    }
}

/// Returns either a bounded line diff or an explicit reason to show exact before/after source instead.
struct ProposalDiffResult: Sendable {
    let rows: [ProposalDiffLine]?
    let diagnostic: String?
}

/// A contiguous changed passage with nearby context; omitted source remains available in full review.
struct ProposalDiffHunk: Identifiable, Sendable {
    let id: Int
    let rows: [ProposalDiffLine]
}

/// Computes bounded, byte-sensitive proposal diffs without creating source authority or altering source text.
enum ProposalDiff {
    static let maximumLines = 2_000
    static let maximumUTF8Bytes = 1_000_000

    /// Produces a line diff when both sources fit the review bound; otherwise returns a display diagnostic.
    static func compute(before: String, after: String) async -> ProposalDiffResult {
        await ProposalDiffComputer.shared.compute(before: before, after: after)
    }

    /// Keeps every addition/removal, merging overlapping three-line context windows.
    static func hunks(rows: [ProposalDiffLine]) -> [ProposalDiffHunk] {
        var ranges: [Range<Int>] = []
        for index in rows.indices where rows[index].kind != .context {
            let range = max(0, index - 3)..<min(rows.count, index + 4)
            if let last = ranges.last, range.lowerBound <= last.upperBound {
                ranges[ranges.count - 1] = last.lowerBound..<max(last.upperBound, range.upperBound)
            } else {
                ranges.append(range)
            }
        }
        return ranges.map { ProposalDiffHunk(id: $0.lowerBound, rows: Array(rows[$0])) }
    }

    /// Reconstructs exact source bytes from rows for the requested side; used for regression checks and copy-safe review.
    static func reconstruct(rows: [ProposalDiffLine], side: ProposalDiffSide) -> String {
        let bytes = rows.flatMap { row -> [UInt8] in
            let includesRow: Bool
            switch (side, row.kind) {
            case (.before, .context), (.before, .removed), (.after, .context), (.after, .added):
                includesRow = true
            case (.before, .added), (.after, .removed):
                includesRow = false
            }
            guard includesRow else { return [] }
            return Array(row.source.utf8) + row.lineEnding.bytes
        }
        return String(decoding: bytes, as: UTF8.self)
    }
}

/// Serializes bounded diff calculation without detached work or hidden source mutations.
private actor ProposalDiffComputer {
    static let shared = ProposalDiffComputer()

    func compute(before: String, after: String) -> ProposalDiffResult {
        guard before.utf8.count <= ProposalDiff.maximumUTF8Bytes,
              after.utf8.count <= ProposalDiff.maximumUTF8Bytes else {
            return ProposalDiffResult(
                rows: nil,
                diagnostic: "This change exceeds the 1 MB diff limit. Review the exact Before and After source instead."
            )
        }

        let beforeLines = SourceLine.split(before)
        let afterLines = SourceLine.split(after)
        guard beforeLines.count <= ProposalDiff.maximumLines,
              afterLines.count <= ProposalDiff.maximumLines else {
            return ProposalDiffResult(
                rows: nil,
                diagnostic: "This change exceeds the 2,000-line diff limit. Review the exact Before and After source instead."
            )
        }

        guard beforeLines.count * afterLines.count <= 1_000_000 else {
            return ProposalDiffResult(rows: nil,
                diagnostic: "This comparison exceeds the diff work limit. Review the exact Before and After source instead.")
        }

        let difference = afterLines.difference(from: beforeLines)
        var removals: [Int: SourceLine] = [:]
        var additions: [Int: SourceLine] = [:]
        for change in difference {
            switch change {
            case let .remove(offset, element, _): removals[offset] = element
            case let .insert(offset, element, _): additions[offset] = element
            }
        }

        var rows: [ProposalDiffLine] = []
        var beforeOffset = 0
        var afterOffset = 0
        while beforeOffset < beforeLines.count || afterOffset < afterLines.count {
            if let line = removals[beforeOffset] {
                rows.append(ProposalDiffLine(
                    kind: .removed,
                    beforeLineNumber: beforeOffset + 1,
                    afterLineNumber: nil,
                    source: line.source,
                    lineEnding: line.lineEnding
                ))
                beforeOffset += 1
                continue
            }
            if let line = additions[afterOffset] {
                rows.append(ProposalDiffLine(
                    kind: .added,
                    beforeLineNumber: nil,
                    afterLineNumber: afterOffset + 1,
                    source: line.source,
                    lineEnding: line.lineEnding
                ))
                afterOffset += 1
                continue
            }
            guard beforeOffset < beforeLines.count, afterOffset < afterLines.count else {
                return ProposalDiffResult(rows: nil, diagnostic: "The line diff could not be aligned. Review the exact Before and After source instead.")
            }
            let line = beforeLines[beforeOffset]
            rows.append(ProposalDiffLine(
                kind: .context,
                beforeLineNumber: beforeOffset + 1,
                afterLineNumber: afterOffset + 1,
                source: line.source,
                lineEnding: line.lineEnding
            ))
            beforeOffset += 1
            afterOffset += 1
        }
        return ProposalDiffResult(rows: rows, diagnostic: nil)
    }
}

/// Stores a line as original UTF-8 bytes plus its exact terminator, avoiding canonical Unicode comparison.
private struct SourceLine: Equatable {
    let bytes: [UInt8]
    let lineEnding: ProposalLineEnding

    var source: String { String(decoding: bytes, as: UTF8.self) }

    static func split(_ source: String) -> [SourceLine] {
        let bytes = Array(source.utf8)
        guard !bytes.isEmpty else { return [] }
        var lines: [SourceLine] = []
        var start = 0
        for index in bytes.indices where bytes[index] == 0x0A {
            let isCRLF = index > start && bytes[index - 1] == 0x0D
            let end = isCRLF ? index - 1 : index
            lines.append(SourceLine(
                bytes: Array(bytes[start..<end]),
                lineEnding: isCRLF ? .crlf : .lf
            ))
            start = index + 1
        }
        if start < bytes.count {
            lines.append(SourceLine(bytes: Array(bytes[start...]), lineEnding: .none))
        }
        return lines
    }
}

/// Displays either unmodified exact source or semantic native diff rows with standard selection, copy and find behavior.
struct ProposalTextView: NSViewRepresentable {
    let source: String
    let lines: [ProposalDiffLine]?
    let fontSize: CGFloat

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSTextView.scrollableTextView()
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        guard let textView = scrollView.documentView as? NSTextView else { return scrollView }
        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = false
        textView.usesFindPanel = true
        textView.textContainerInset = NSSize(width: 12, height: 12)
        textView.minSize = .zero
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = true
        textView.textContainer?.widthTracksTextView = false
        update(textView, coordinator: context.coordinator)
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let textView = scrollView.documentView as? NSTextView else { return }
        update(textView, coordinator: context.coordinator)
    }

    private func update(_ textView: NSTextView, coordinator: Coordinator) {
        let key = RenderKey(source: source, lines: lines, fontSize: fontSize)
        guard coordinator.key != key else { return }
        coordinator.key = key
        textView.textStorage?.setAttributedString(renderedText())
        textView.setAccessibilityLabel(
            lines == nil
                ? "Exact proposal source"
                : "Proposal line diff. Plus marks added lines and minus marks removed lines."
        )
    }

    private func renderedText() -> NSAttributedString {
        let font = NSFont.monospacedSystemFont(ofSize: max(8, fontSize), weight: .regular)
        guard let lines else {
            return NSAttributedString(string: source, attributes: [.font: font, .foregroundColor: NSColor.labelColor])
        }
        let result = NSMutableAttributedString()
        for line in lines {
            let before = line.beforeLineNumber.map { String(format: "%5d", $0) } ?? "     "
            let after = line.afterLineNumber.map { String(format: "%5d", $0) } ?? "     "
            let sign: String
            let color: NSColor
            let background: NSColor
            switch line.kind {
            case .context:
                sign = " "
                color = .labelColor
                background = .clear
            case .removed:
                sign = "−"
                color = .systemRed
                background = .systemRed.withAlphaComponent(0.16)
            case .added:
                sign = "+"
                color = .systemGreen
                background = .systemGreen.withAlphaComponent(0.16)
            }
            let ending = line.lineEnding.indicator.map { "  ⏎ \($0)" } ?? ""
            let row = "\(before) \(after) \(sign) \(line.source)\(ending)\n"
            result.append(NSAttributedString(string: row, attributes: [
                .font: font,
                .foregroundColor: color,
                .backgroundColor: background
            ]))
        }
        return result
    }

    /// Avoids repeatedly replacing the text system while an unchanged SwiftUI view updates.
    final class Coordinator {
        fileprivate var key: RenderKey?
    }

    fileprivate struct RenderKey: Equatable {
        let source: String
        let lines: [ProposalDiffLine]?
        let fontSize: CGFloat

        static func == (lhs: Self, rhs: Self) -> Bool {
            lhs.fontSize == rhs.fontSize && lhs.lines == rhs.lines && lhs.source.utf8.elementsEqual(rhs.source.utf8)
        }
    }
}
