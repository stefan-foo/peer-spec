import AppKit

/// Schedules relaunch only after the native lifecycle approves durable shutdown.
@MainActor
enum ApplicationRestart {
    /// A separate process waits for this app to exit before reopening the same bundle and data directory.
    /// Arguments are passed as positional parameters, never interpolated into shell code.
    static func scheduleRelaunch(bundleURL: URL, dataDirectory: URL) throws {
        guard bundleURL.pathExtension == "app",
              FileManager.default.fileExists(atPath: bundleURL.appendingPathComponent("Contents/Info.plist").path) else {
            throw CocoaError(.fileNoSuchFile, userInfo: [NSLocalizedDescriptionKey: "The Peer Spec application bundle is unavailable."])
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        process.arguments = ["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open -n -a \"$2\" --args --data-directory \"$3\"",
                             "peerspec-restart", String(ProcessInfo.processInfo.processIdentifier), bundleURL.path, dataDirectory.path]
        try process.run()
    }
}
