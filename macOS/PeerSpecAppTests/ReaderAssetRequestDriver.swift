import Foundation

/// Checks that renderer image URLs parse strictly: host is the specification id, the path is the
/// percent-decoded relative path, and the only query item is a lowercase SHA-256 revision.
@main
struct ReaderAssetRequestDriver {
    static func main() {
        let revision = String(repeating: "ab12", count: 16)
        func parse(_ text: String) -> ReaderAssetRequest? {
            URL(string: text).flatMap { ReaderAssetRequest(url: $0) }
        }
        func require(_ condition: Bool, _ name: String) {
            guard condition else { fatalError("Reader asset request: \(name)") }
        }

        require(parse("peerspec-asset://spec-1/images/diagram.png?revision=\(revision)")
                == ReaderAssetRequest(specificationID: "spec-1", relativePath: "images/diagram.png", revision: revision),
                "a plain request parses into specification, path and revision")
        require(parse("peerspec-asset://spec-1/my%20images/caf%C3%A9.png?revision=\(revision)")?.relativePath
                == "my images/café.png", "each path segment is percent-decoded")

        let rejected = [
            "no revision": "peerspec-asset://spec-1/a.png",
            "empty revision": "peerspec-asset://spec-1/a.png?revision=",
            "other parameter": "peerspec-asset://spec-1/a.png?version=\(revision)",
            "extra parameter": "peerspec-asset://spec-1/a.png?revision=\(revision)&x=1",
            "uppercase revision": "peerspec-asset://spec-1/a.png?revision=\(revision.uppercased())",
            "short revision": "peerspec-asset://spec-1/a.png?revision=\(revision.dropFirst())",
            "encoded slash": "peerspec-asset://spec-1/a%2Fb.png?revision=\(revision)",
            "parent segment": "peerspec-asset://spec-1/../a.png?revision=\(revision)",
            "encoded parent segment": "peerspec-asset://spec-1/%2E%2E/a.png?revision=\(revision)",
            "current segment": "peerspec-asset://spec-1/./a.png?revision=\(revision)",
            "empty segment": "peerspec-asset://spec-1/a//b.png?revision=\(revision)",
            "no path": "peerspec-asset://spec-1/?revision=\(revision)",
            "encoded null": "peerspec-asset://spec-1/a%00.png?revision=\(revision)",
            "invalid UTF-8": "peerspec-asset://spec-1/%FF.png?revision=\(revision)",
            "no host": "peerspec-asset:///a.png?revision=\(revision)",
            "fragment": "peerspec-asset://spec-1/a.png?revision=\(revision)#x",
            "port": "peerspec-asset://spec-1:80/a.png?revision=\(revision)",
            "credentials": "peerspec-asset://user@spec-1/a.png?revision=\(revision)",
            "other scheme": "https://spec-1/a.png?revision=\(revision)",
        ]
        for (name, text) in rejected.sorted(by: { $0.key < $1.key }) {
            require(parse(text) == nil, "\(name) is rejected")
        }
        print("NATIVE_READER_ASSET_REQUEST=PASS")
    }
}
