import CryptoKit
import Foundation

/// The content digest a composer sends with a submission's retry identity.
///
/// The core stores it beside the receipt and refuses the same `submission_id` with a different digest, so a
/// retry that carries other text, another mode or another steering target can never be mistaken for the
/// original. The core treats the digest as opaque; this encoding is the interface's own.
enum SubmissionDigest {
    /// SHA-256, lowercase hex, of the exact submitted body, the submission mode and the steered run.
    /// Every field is length-prefixed so one field can never run into the next.
    static func hex(body: String, mode: SubmitMode, targetRun: String?) -> String {
        var input = Data()
        func append(_ field: String) {
            let bytes = Data(field.utf8)
            withUnsafeBytes(of: UInt64(bytes.count).bigEndian) { input.append(contentsOf: $0) }
            input.append(bytes)
        }
        append(body)
        append(tag(of: mode))
        // An absent target and an empty one are different inputs.
        input.append(targetRun == nil ? 0 : 1)
        append(targetRun ?? "")
        return SHA256.hash(data: input).map { String(format: "%02x", $0) }.joined()
    }

    private static func tag(of mode: SubmitMode) -> String {
        switch mode {
        case .post: "post"
        case .ask: "ask"
        case .agent: "agent"
        case let .steer(allowNewTurn): "steer:\(allowNewTurn)"
        }
    }
}
