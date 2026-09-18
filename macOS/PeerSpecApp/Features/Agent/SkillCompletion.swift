import AppKit
import SwiftUI

/// A caret-local dollar token. Ranges use TextKit's UTF-16 coordinate system.
struct SkillCompletionToken: Equatable {
    let range: NSRange
    let query: String

    static func find(in text: String, selection: NSRange) -> Self? {
        let source = text as NSString
        guard selection.length == 0, selection.location <= source.length else { return nil }
        let prefix = source.substring(to: selection.location)
        guard let dollar = prefix.lastIndex(of: "$"),
              dollar == prefix.startIndex || prefix[prefix.index(before: dollar)].isWhitespace else { return nil }
        let query = String(prefix[prefix.index(after: dollar)...])
        func isTokenScalar(_ scalar: Unicode.Scalar) -> Bool {
            CharacterSet.alphanumerics.contains(scalar) || "-_:./".unicodeScalars.contains(scalar)
        }
        guard query.unicodeScalars.allSatisfy(isTokenScalar) else { return nil }
        let trailing = source.substring(from: selection.location).unicodeScalars.prefix(while: isTokenScalar)
        let suffixLength = String(String.UnicodeScalarView(trailing)).utf16.count
        var range = NSRange(dollar..<prefix.endIndex, in: prefix)
        range.length += suffixLength
        return Self(range: range, query: query)
    }
}

/// Prepares one editor's skill catalog and retains it across completion requests. Metadata discovery
/// never starts a model turn; generation checks reject results after the editor is removed.
@MainActor
final class SkillCompletionController: ObservableObject {
    @Published private(set) var matches: [AgentSkill] = []
    @Published private(set) var selectedIndex = 0
    @Published private(set) var resultsRevision: UInt64 = 0
    @Published private(set) var isLoading = false
    @Published private(set) var diagnostic: String?
    private var catalog: [AgentSkill] = []
    private var token: SkillCompletionToken?
    private var dismissedToken: SkillCompletionToken?
    private weak var editor: NSTextView?
    @Published private(set) var isVisible = false
    @Published private(set) var leadingInset: CGFloat = 0
    private var cancellation: OperationCancellation?
    private var generation = UUID()
    private var loaded = false
    private var filteredQuery: String?
    var discover: (@MainActor (OperationCancellation) async throws -> SkillCatalog)?

    /// Opening the composer prepares metadata quietly, before the first dollar token is typed.
    func prepare() {
        guard !loaded, !isLoading else { return }
        load()
    }

    var listHeight: CGFloat {
        min(260, max(54, CGFloat(max(1, matches.count)) * 48 + 8 + (diagnostic == nil ? 0 : 44)))
    }

    static func filtered(_ skills: [AgentSkill], query: String) -> [AgentSkill] {
        struct Match {
            let skill: AgentSkill
            let bucket: Int
            let detail: Int
        }

        func folded(_ value: String) -> String {
            value.folding(options: [.caseInsensitive, .diacriticInsensitive],
                          locale: Locale(identifier: "en_US_POSIX"))
        }

        func tokens(_ value: String) -> [String] {
            var result: [String] = []
            var token = ""
            for scalar in value.unicodeScalars {
                if CharacterSet.alphanumerics.contains(scalar) {
                    token.unicodeScalars.append(scalar)
                } else if !token.isEmpty {
                    result.append(token)
                    token.removeAll(keepingCapacity: true)
                }
            }
            if !token.isEmpty { result.append(token) }
            return result
        }

        func tokenMatch(_ queryTokens: [String], in nameTokens: [String]) -> Int? {
            guard !queryTokens.isEmpty else { return nil }
            var nextNameToken = 0
            var skippedTokens = 0
            var partialMatches = 0
            for queryToken in queryTokens {
                guard let matchIndex = nameTokens.indices.dropFirst(nextNameToken).first(where: {
                    nameTokens[$0].hasPrefix(queryToken)
                }) else { return nil }
                skippedTokens += matchIndex - nextNameToken
                if nameTokens[matchIndex] != queryToken { partialMatches += 1 }
                nextNameToken = matchIndex + 1
            }
            // Earlier, exact tokens are more useful than a later or partial token match.
            return skippedTokens * 10 + partialMatches
        }

        let foldedQuery = folded(query)
        let queryTokens = tokens(foldedQuery)
        let matches = skills.compactMap { skill -> Match? in
            let name = folded(skill.name)
            let nameTokens = tokens(name)

            if foldedQuery.isEmpty {
                return Match(skill: skill, bucket: 0, detail: 0)
            }
            if name == foldedQuery { return Match(skill: skill, bucket: 0, detail: 0) }
            if name.hasPrefix(foldedQuery) {
                return Match(skill: skill, bucket: 1, detail: name.count - foldedQuery.count)
            }
            if let detail = tokenMatch(queryTokens, in: nameTokens) {
                return Match(skill: skill, bucket: 2, detail: detail)
            }
            if let range = name.range(of: foldedQuery) {
                return Match(skill: skill, bucket: 3, detail: name.distance(from: name.startIndex,
                                                                          to: range.lowerBound))
            }

            let metadata = folded("\(skill.description) \(skill.origin)")
            guard metadata.contains(foldedQuery) ||
                    (!queryTokens.isEmpty && queryTokens.allSatisfy({ metadata.contains($0) })) else {
                return nil
            }
            return Match(skill: skill, bucket: 4, detail: 0)
        }

        return matches.sorted {
            if $0.skill.isProject != $1.skill.isProject { return $0.skill.isProject }
            if $0.bucket != $1.bucket { return $0.bucket < $1.bucket }
            if $0.detail != $1.detail { return $0.detail < $1.detail }
            let order = $0.skill.name.localizedStandardCompare($1.skill.name)
            return order == .orderedSame ? $0.skill.path < $1.skill.path : order == .orderedAscending
        }.map(\.skill)
    }

    func update(editor: NSTextView, allowDiscovery: Bool) {
        self.editor = editor
        guard editor.isEditable, !editor.hasMarkedText(),
              let current = SkillCompletionToken.find(in: editor.string, selection: editor.selectedRange()) else {
            dismiss(resetSuppression: true)
            return
        }
        if SkillMentionProjection.isIntactMention(at: current.range.location, in: editor.attributedString()) {
            dismiss(resetSuppression: true)
            return
        }
        guard current != dismissedToken else { return }
        guard allowDiscovery || token != nil else { return }
        token = current
        if filteredQuery != current.query {
            filteredQuery = current.query
            matches = Self.filtered(catalog, query: current.query)
            if selectedIndex != 0 { selectedIndex = 0 }
            resultsRevision &+= 1
        }
        prepare()
        if loaded { show(editor: editor) }
    }

    private func load() {
        guard let discover else { return }
        isLoading = true
        diagnostic = nil
        let request = UUID()
        generation = request
        let cancellation = OperationCancellation()
        self.cancellation = cancellation
        Task { [weak self] in
            do {
                let result = try await discover(cancellation)
                guard let self, self.generation == request else { return }
                self.catalog = result.skills
                self.filteredQuery = nil
                self.loaded = true
                self.isLoading = false
                self.cancellation = nil
                self.diagnostic = result.diagnostics.isEmpty ? nil : result.diagnostics.joined(separator: "\n")
                if let editor = self.editor { self.update(editor: editor, allowDiscovery: false) }
            } catch {
                guard let self, self.generation == request else { return }
                self.isLoading = false
                self.loaded = true
                self.cancellation = nil
                self.diagnostic = WorkbenchErrorPresentation.describe(error)
                if let editor = self.editor { self.update(editor: editor, allowDiscovery: false) }
            }
        }
    }

    /// Pending completion also consumes Enter/Tab so a slow catalog cannot submit the draft.
    func handle(_ command: Selector, editor: NSTextView) -> Bool {
        guard token != nil, !editor.hasMarkedText() else { return false }
        switch command {
        case #selector(NSResponder.cancelOperation(_:)):
            dismissedToken = token
            dismiss(resetSuppression: false)
        case #selector(NSResponder.moveDown(_:)):
            if !matches.isEmpty { selectedIndex = (selectedIndex + 1) % matches.count }
        case #selector(NSResponder.moveUp(_:)):
            if !matches.isEmpty { selectedIndex = (selectedIndex + matches.count - 1) % matches.count }
        case #selector(NSResponder.insertNewline(_:)), #selector(NSResponder.insertTab(_:)):
            guard NSApp.currentEvent?.modifierFlags.contains(.shift) != true else { return false }
            if matches.indices.contains(selectedIndex) { select(matches[selectedIndex]) }
        default: return false
        }
        return true
    }

    func select(_ skill: AgentSkill) {
        guard let editor, let token,
              SkillCompletionToken.find(in: editor.string, selection: editor.selectedRange()) == token else { return }
        SkillMentionProjection.replace(token.range, in: editor, with: skill.mention + " ")
        dismiss(resetSuppression: true)
    }

    /// Stops owned work synchronously, but avoids publishing while SwiftUI destroys its view graph.
    func endEditing() {
        cancelDiscovery()
        let endedGeneration = generation
        Task { @MainActor [weak self] in
            guard let self, self.generation == endedGeneration else { return }
            self.isLoading = false
            self.dismiss()
        }
    }

    private func cancelDiscovery() {
        cancellation?.cancel()
        cancellation = nil
        generation = UUID()
    }

    func dismiss(resetSuppression: Bool = true) {
        if isVisible { isVisible = false }
        token = nil
        filteredQuery = nil
        // An unavailable catalog can be retried with the next explicit completion request.
        if loaded, catalog.isEmpty, diagnostic != nil { loaded = false }
        if resetSuppression { dismissedToken = nil }
    }

    private func show(editor: NSTextView) {
        guard let window = editor.window, let scroll = editor.enclosingScrollView, let token else { return }
        let anchor = editor.firstRect(forCharacterRange: NSRange(location: token.range.location, length: 0), actualRange: nil)
        let local = scroll.convert(window.convertFromScreen(anchor), from: nil)
        let inset = scroll.bounds.width < 320 ? 0 : min(max(0, local.minX), max(0, scroll.bounds.width - 300))
        if leadingInset != inset { leadingInset = inset }
        if !isVisible { isVisible = true }
    }
}

/// Keeps suggestions in a same-window overlay anchored to the field without changing chat layout.
struct SkillMessageInput: View {
    @Binding var text: String
    let isEnabled: Bool
    var focusRequest: UUID? = nil
    var submitsOnReturn = true
    let send: @MainActor () -> Void
    var discoverSkills: (@MainActor (OperationCancellation) async throws -> SkillCatalog)? = nil
    @StateObject private var completion = SkillCompletionController()

    var body: some View {
        HumanMessageComposer(text: $text, isEnabled: isEnabled, focusRequest: focusRequest,
                             submitsOnReturn: submitsOnReturn,
                             send: send, discoverSkills: discoverSkills, completion: completion)
            .fixedSize(horizontal: false, vertical: true)
            .background(Color(nsColor: .textBackgroundColor),
                        in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .stroke(Color(nsColor: .separatorColor).opacity(0.75))
            }
            .background(SkillCompletionPopup(controller: completion))
            .task {
                completion.discover = discoverSkills
                completion.prepare()
            }
            .onDisappear { completion.endEditing() }
            .zIndex(completion.isVisible ? 1 : 0)
    }
}
