import Foundation

/// The renderer/host protocol this app shares with the renderer (REQ-071.3).
///
/// Rust defines the message names, schemas and limits and generates `renderer/protocol.json` from them;
/// the build copies that file beside the renderer in the app bundle. It is read once per reader into this
/// immutable value. The same JSON text is injected into the page as `window.peerSpecProtocol`, so both
/// sides validate against one set of limits. A missing, malformed or incompatible file is an explicit
/// error, never a fallback to built-in limits.
struct RendererProtocol: Sendable {
    /// The protocol revision this app understands; the file's `protocolVersion` must match it.
    static let supportedVersion = 1

    /// File name of the generated protocol inside the packaged Renderer directory.
    static let fileName = "protocol.json"

    /// Bounds the app enforces on renderer payloads. Every name is the key of `limits` in the file.
    struct Limits: Decodable, Sendable {
        let maximumSpanIndex: UInt64
        let maximumTextOffset: UInt64
        let maximumPlacementSequence: UInt64
        let maximumIdentifierBytes: Int
        let maximumInlineSlots: Int
        let maximumDiagramViewports: Int
        let maximumRepairErrorBytes: Int
        let maximumGeometryMagnitude: Double
        let minimumDiagramScale: Double
        let maximumDiagramScale: Double
    }

    /// How the app reports a message it rejected back to the renderer.
    struct Diagnostics: Decodable, Sendable {
        /// Name of the `window` function that writes the rejection to the renderer console.
        let rejectedMessageFunction: String
    }

    private struct Document: Decodable {
        let protocolVersion: Int
        let diagnostics: Diagnostics
        let limits: Limits
        let messages: [String: MessageDescription]
    }

    private struct MessageDescription: Decodable {}

    /// Why a protocol file could not be used.
    enum LoadError: LocalizedError {
        case unreadable(URL, underlying: any Error)
        case malformed(underlying: any Error)
        case unsupportedVersion(Int)
        case invalidDiagnosticFunction(String)

        var errorDescription: String? {
            switch self {
            case .unreadable(let url, let underlying):
                "The renderer protocol at \(url.path) could not be read: \(underlying.localizedDescription)"
            case .malformed(let underlying):
                "The renderer protocol is malformed: \(underlying.localizedDescription)"
            case .unsupportedVersion(let version):
                "The renderer protocol has version \(version); this app supports version \(RendererProtocol.supportedVersion)."
            case .invalidDiagnosticFunction(let name):
                "The renderer protocol names an invalid diagnostic function: \(name)"
            }
        }
    }

    /// The file's exact text, injected into the renderer as `window.peerSpecProtocol`.
    let json: String
    let limits: Limits
    let diagnostics: Diagnostics
    /// Every message name the renderer may send.
    let messageNames: Set<String>

    /// Parses the generated protocol file's text.
    /// - Throws: `LoadError` when the text is not valid, current protocol JSON.
    init(json: String) throws {
        let document: Document
        do {
            document = try JSONDecoder().decode(Document.self, from: Data(json.utf8))
        } catch {
            throw LoadError.malformed(underlying: error)
        }
        guard document.protocolVersion == Self.supportedVersion else {
            throw LoadError.unsupportedVersion(document.protocolVersion)
        }
        // The name is placed in a script, so it must be a plain identifier.
        let function = document.diagnostics.rejectedMessageFunction
        guard function.range(of: "^[A-Za-z_$][A-Za-z0-9_$]*$", options: .regularExpression) != nil else {
            throw LoadError.invalidDiagnosticFunction(function)
        }
        self.json = json
        limits = document.limits
        diagnostics = document.diagnostics
        messageNames = Set(document.messages.keys)
    }

    /// Reads `protocol.json` from the packaged Renderer directory that holds `rendererURL`.
    /// - Throws: `LoadError` when the file is missing, unreadable or not valid protocol JSON.
    static func load(rendererURL: URL) throws -> RendererProtocol {
        let url = rendererURL.deletingLastPathComponent().appendingPathComponent(fileName, isDirectory: false)
        let json: String
        do {
            json = try String(contentsOf: url, encoding: .utf8)
        } catch {
            throw LoadError.unreadable(url, underlying: error)
        }
        return try RendererProtocol(json: json)
    }

    /// Script that defines `window.peerSpecProtocol` for the renderer. JSON is a JavaScript expression, so the
    /// file text is embedded as is. It must run before the host shim and the renderer scripts.
    var definitionScript: String {
        "Object.defineProperty(window, \"peerSpecProtocol\", { value: Object.freeze(\(json)) });"
    }
}

extension RendererProtocol.Limits {
    /// A finite JSON number (never a boolean) whose magnitude is at most `maximumGeometryMagnitude`: a
    /// renderer coordinate or measurement in CSS pixels. `nil` when the value is anything else.
    func measurement(_ value: Any?) -> CGFloat? {
        guard let number = value as? NSNumber,
              CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
        let raw = number.doubleValue
        guard raw.isFinite, abs(raw) <= maximumGeometryMagnitude else { return nil }
        return CGFloat(raw)
    }
}
