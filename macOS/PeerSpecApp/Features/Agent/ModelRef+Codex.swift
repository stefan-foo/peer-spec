import Foundation

/// Native picker identity retains the core's provider and model pair, including saved unavailable choices.
extension ModelRef {
    /// A Codex model with this identifier.
    static func codex(_ modelID: String) -> ModelRef {
        ModelRef(provider: .codex, modelId: modelID)
    }

    var selectionID: String { "\(provider.selectionID):\(modelId)" }
}

extension ProviderKind {
    var selectionID: String {
        switch self { case .codex: "codex"; case .claudeCode: "claude" }
    }
    var displayName: String {
        switch self { case .codex: "Codex"; case .claudeCode: "Claude Code" }
    }
}

extension AgentModel {
    var reference: ModelRef { ModelRef(provider: provider, modelId: id) }
    var selectionID: String { reference.selectionID }
}

extension Array where Element == AgentModel {
    /// Raw model IDs are accepted only when unambiguous, for existing native command callers.
    /// Pickers always use the provider-qualified identity.
    func model(for selectionID: String) -> AgentModel? {
        if let model = first(where: { $0.selectionID == selectionID }) { return model }
        let matches = filter { $0.id == selectionID }
        return matches.count == 1 ? matches.first : nil
    }
}
