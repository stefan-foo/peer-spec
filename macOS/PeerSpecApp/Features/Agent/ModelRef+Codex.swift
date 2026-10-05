import Foundation

/// The native app still offers Codex models only; it wraps and unwraps the core's
/// provider-carrying model references (SPEC-008 D22) at its FFI calls until it adopts the
/// provider-neutral selector (T1.27).
extension ModelRef {
    /// A Codex model with this identifier.
    static func codex(_ modelID: String) -> ModelRef {
        ModelRef(provider: .codex, modelId: modelID)
    }
}
