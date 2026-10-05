import Foundation

/// One image request from the renderer, parsed from the URL its host shim builds for a scheme-neutral
/// asset reference: `peerspec-asset://<specification id>/<percent-encoded path segments>?revision=<sha-256>`.
///
/// Parsing is strict because the URL comes from page content. The host is the specification id, the path
/// is the specification-relative file with each segment percent-decoded, and the only query item is the
/// lowercase SHA-256 revision the document was rendered against. Anything else is rejected.
/// The type depends only on Foundation so a native driver can compile it alone.
struct ReaderAssetRequest: Equatable {
    static let scheme = "peerspec-asset"

    let specificationID: String
    let relativePath: String
    let revision: String

    init(specificationID: String, relativePath: String, revision: String) {
        self.specificationID = specificationID
        self.relativePath = relativePath
        self.revision = revision
    }

    /// Returns nil for any URL that is not exactly the shape described above.
    init?(url: URL) {
        guard url.scheme == Self.scheme,
              url.user == nil, url.password == nil, url.port == nil, url.fragment == nil,
              let specificationID = url.host(percentEncoded: false), !specificationID.isEmpty,
              let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              let items = components.queryItems, items.count == 1, items[0].name == "revision",
              let revision = items[0].value, Self.isRevision(revision) else { return nil }
        // Split the still-encoded path first so an encoded slash cannot add a path separator.
        let encodedPath = url.path(percentEncoded: true)
        guard encodedPath.hasPrefix("/") else { return nil }
        var segments: [String] = []
        for encoded in encodedPath.dropFirst().split(separator: "/", omittingEmptySubsequences: false) {
            guard let segment = encoded.removingPercentEncoding,
                  !segment.isEmpty, segment != ".", segment != "..",
                  !segment.contains("/"), !segment.contains("\0") else { return nil }
            segments.append(segment)
        }
        self.init(specificationID: specificationID, relativePath: segments.joined(separator: "/"), revision: revision)
    }

    private static func isRevision(_ value: String) -> Bool {
        value.utf8.count == 64 && value.utf8.allSatisfy { ($0 >= 0x30 && $0 <= 0x39) || ($0 >= 0x61 && $0 <= 0x66) }
    }
}

/// Why a renderer image request was refused after it parsed.
enum ReaderAssetError: Error, LocalizedError {
    /// The file on disk no longer has the revision the displayed document was rendered against.
    case revisionChanged(expected: String, actual: String)

    var errorDescription: String? {
        switch self {
        case .revisionChanged: "The image changed after this document was rendered."
        }
    }
}
