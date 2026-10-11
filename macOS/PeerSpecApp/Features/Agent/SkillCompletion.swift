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

/// The two core operations a skill-aware editor completes with: discovery of the catalog and its ranking for a
/// query. The editor owns neither rule; it only presents what the core returns.
struct SkillCompletionSource: Sendable {
    /// Discovers metadata without starting a model turn; cancelling the calling task cancels the discovery.
    let discover: @MainActor () async throws -> SkillCatalog
    /// Orders the discovered skills that match a completion query, best first.
    let rank: @MainActor (_ skills: [AgentSkill], _ query: String) async throws -> [AgentSkill]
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
    /// Cancelling this task cancels the core's discovery operation, which owns the provider child process.
    private var discoveryTask: Task<Void, Never>?
    private var generation = UUID()
    private var loaded = false
    private var filteredQuery: String?
    /// A newer completion query supersedes the ranking still running for an older one.
    private var rankingTask: Task<Void, Never>?
    private var rankingGeneration: UInt64 = 0
    var source: SkillCompletionSource?

    /// Opening the composer prepares metadata quietly, before the first dollar token is typed.
    func prepare() {
        guard !loaded, !isLoading else { return }
        load()
    }

    var listHeight: CGFloat {
        min(260, max(54, CGFloat(max(1, matches.count)) * 48 + 8 + (diagnostic == nil ? 0 : 44)))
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
            rankMatches(for: current.query)
        }
        prepare()
        if loaded { show(editor: editor) }
    }

    /// Orders the catalog for `query` with the core's ranking. The matches shown stay as they are until the
    /// answer for the newest query arrives; a superseded or cancelled ranking is dropped.
    private func rankMatches(for query: String) {
        rankingTask?.cancel()
        rankingGeneration &+= 1
        let generation = rankingGeneration
        guard let source, !catalog.isEmpty else {
            publish([])
            return
        }
        let skills = catalog
        rankingTask = Task { [weak self] in
            do {
                let ranked = try await source.rank(skills, query)
                guard let self, self.rankingGeneration == generation else { return }
                self.publish(ranked)
            } catch {
                guard let self, self.rankingGeneration == generation,
                      !WorkbenchErrorPresentation.isCancellation(error) else { return }
                self.diagnostic = WorkbenchErrorPresentation.describe(error)
                self.publish([])
            }
        }
    }

    private func publish(_ ranked: [AgentSkill]) {
        matches = ranked
        if selectedIndex != 0 { selectedIndex = 0 }
        resultsRevision &+= 1
    }

    private func load() {
        guard let source else { return }
        isLoading = true
        diagnostic = nil
        let request = UUID()
        generation = request
        discoveryTask = Task { [weak self] in
            do {
                let result = try await source.discover()
                guard let self, self.generation == request else { return }
                self.catalog = result.skills
                self.filteredQuery = nil
                self.loaded = true
                self.isLoading = false
                self.discoveryTask = nil
                self.diagnostic = result.diagnostics.isEmpty ? nil : result.diagnostics.joined(separator: "\n")
                if let editor = self.editor { self.update(editor: editor, allowDiscovery: false) }
            } catch {
                guard let self, self.generation == request else { return }
                self.isLoading = false
                self.loaded = true
                self.discoveryTask = nil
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
        discoveryTask?.cancel()
        discoveryTask = nil
        generation = UUID()
    }

    func dismiss(resetSuppression: Bool = true) {
        if isVisible { isVisible = false }
        token = nil
        filteredQuery = nil
        rankingTask?.cancel()
        rankingGeneration &+= 1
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
    var steerNow: (@MainActor () -> Void)? = nil
    var emptyUp: (@MainActor () -> Bool)? = nil
    var emptyEscape: (@MainActor () -> Bool)? = nil
    var skills: SkillCompletionSource? = nil
    @StateObject private var completion = SkillCompletionController()

    var body: some View {
        HumanMessageComposer(text: $text, isEnabled: isEnabled, focusRequest: focusRequest,
                             submitsOnReturn: submitsOnReturn,
                             send: send, steerNow: steerNow, emptyUp: emptyUp, emptyEscape: emptyEscape,
                             skills: skills, completion: completion)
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
                completion.source = skills
                completion.prepare()
            }
            .onDisappear { completion.endEditing() }
            .zIndex(completion.isVisible ? 1 : 0)
    }
}
