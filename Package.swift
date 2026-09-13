// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "PeerSpecApp",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "PeerSpecApp", targets: ["PeerSpecApp"]),
    ],
    targets: [
        // UniFFI emits this module map beside the generated C header. The
        // build script stages both into GeneratedFFI before SwiftPM runs.
        .systemLibrary(
            name: "peer_spec_ffiFFI",
            path: "macOS/PeerSpecApp/GeneratedFFI"
        ),
        .executableTarget(
            name: "PeerSpecApp",
            dependencies: ["peer_spec_ffiFFI"],
            path: "macOS/PeerSpecApp",
            exclude: [
                "GeneratedFFI",
                "Features/Reader/Resources",
            ],
            swiftSettings: [
                .unsafeFlags(["-strict-concurrency=complete"]),
            ]
        ),
    ]
)
