import Foundation

/// Sources of native palette entries; order is stable when the query is blank or scores tie.
enum PaletteGroup: Int, CaseIterable {
    case commands, specifications, discussions

    var heading: String {
        switch self {
        case .commands: "Commands"
        case .specifications: "Specifications"
        case .discussions: "Discussions"
        }
    }

    func limit(hasQuery: Bool) -> Int {
        switch self {
        case .commands: hasQuery ? 8 : 5
        case .specifications: hasQuery ? 8 : 6
        case .discussions: hasQuery ? 6 : 4
        }
    }
}

/// A command or navigation intent captured from existing window state; never a source read.
enum PaletteAction {
    case command(PaletteCommand)
    case specification(String)
    case discussion(String)
}

/// One visible result with stable identity and the secondary text used for weighted matching.
struct PaletteEntry: Identifiable {
    let id: String
    let group: PaletteGroup
    let label: String
    var detail: String?
    var shortcut: String?
    let action: PaletteAction
}

/// A bounded group of ordered results, with the best matching group presented first.
struct PaletteSection: Identifiable {
    let group: PaletteGroup
    let entries: [PaletteEntry]
    var id: Int { group.rawValue }
}

/// Native implementation of the desktop palette's accent-insensitive, all-word ranking.
/// Matching is pure: callers supply current commands and already loaded catalog/discussion state.
enum PaletteResults {
    static func sections(entries: [PaletteEntry], query: String) -> [PaletteSection] {
        let words = normalized(query).split(whereSeparator: { $0.isWhitespace }).map(String.init)
        let hasQuery = !words.isEmpty
        let ranked = entries.enumerated().compactMap { order, entry -> (PaletteEntry, Int, Double)? in
            guard let score = score(words: words, entry: entry) else { return nil }
            return (entry, order, score)
        }
        var groups: [(PaletteSection, Double)] = []
        for group in PaletteGroup.allCases {
            var matches = ranked.filter { $0.0.group == group }
            if hasQuery {
                matches.sort {
                    if $0.2 != $1.2 { return $0.2 > $1.2 }
                    if $0.0.label.count != $1.0.label.count { return $0.0.label.count < $1.0.label.count }
                    return $0.1 < $1.1
                }
            }
            guard let first = matches.first else { continue }
            groups.append((PaletteSection(group: group, entries: matches.prefix(group.limit(hasQuery: hasQuery)).map { $0.0 }), first.2))
        }
        if hasQuery {
            groups.sort { $0.1 == $1.1 ? $0.0.group.rawValue < $1.0.group.rawValue : $0.1 > $1.1 }
        }
        return groups.map { $0.0 }
    }

    private static func normalized(_ text: String) -> String {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: Locale(identifier: "en_US_POSIX"))
            .lowercased()
    }

    private static func score(words: [String], entry: PaletteEntry) -> Double? {
        guard !words.isEmpty else { return 0 }
        let label = normalized(entry.label)
        let detail = entry.detail.map(normalized)
        var total = 0.0
        for word in words {
            let labelScore = wordScore(word, text: label) ?? 0
            let detailScore = detail.flatMap { wordScore(word, text: $0) } ?? 0
            let best = max(labelScore, detailScore * 0.4)
            guard best > 0 else { return nil }
            total += best
        }
        return total / Double(words.count)
    }

    private static func wordScore(_ word: String, text: String) -> Double? {
        if word == text { return 1000 }
        if let range = text.range(of: word) {
            let offset = text.distance(from: text.startIndex, to: range.lowerBound)
            if offset == 0 { return 900 }
            let preceding = text[text.index(before: range.lowerBound)]
            return Double((preceding.isLetter || preceding.isNumber ? 500 : 700) - min(offset, 100))
        }
        guard word.count >= 2 else { return nil }
        let letters = Array(text)
        var position = 0
        var first: Int?
        var last = 0
        for letter in word {
            guard position < letters.count, let found = letters[position...].firstIndex(of: letter) else { return nil }
            if first == nil { first = found }
            last = found
            position = found + 1
        }
        guard let first else { return nil }
        let span = last - first + 1
        // Match the desktop's bounded fuzzy window, including its two-character boundary allowance.
        guard span <= word.count * 3 + 2 else { return nil }
        return Double(max(20, 300 - (span - word.count) * 10))
    }
}
