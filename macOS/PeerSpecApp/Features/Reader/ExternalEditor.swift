import AppKit

/// Main-actor macOS launch integration shared by the reader and clicked code citations.
enum ExternalEditor {
    /// Opens only on an explicit action. Known editor URL protocols carry the line; other apps open the file.
    @MainActor
    static func open(fileURL: URL, line: UInt32? = nil, applicationPath: String) async throws {
        let application = applicationPath.isEmpty
            ? NSWorkspace.shared.urlForApplication(toOpen: fileURL)
            : URL(fileURLWithPath: applicationPath)
        guard let application, application != Bundle.main.bundleURL else {
            throw WorkbenchError.Unavailable(message: "Choose an external editor from the reader's Open menu.")
        }
        let bundleID = Bundle(url: application)?.bundleIdentifier
        if bundleID == "com.apple.finder" {
            NSWorkspace.shared.activateFileViewerSelecting([fileURL])
            return
        }
        let destination = try destination(fileURL: fileURL, line: line, bundleID: bundleID)
        _ = try await NSWorkspace.shared.open([destination], withApplicationAt: application,
                                              configuration: NSWorkspace.OpenConfiguration())
    }

    /// Uses structured URL components so path punctuation cannot become editor commands or query parameters.
    static func destination(fileURL: URL, line: UInt32?, bundleID: String?) throws -> URL {
        guard let line else { return fileURL }
        var components = URLComponents()
        switch bundleID {
        case "com.microsoft.VSCode", "com.microsoft.VSCodeInsiders":
            components.scheme = bundleID == "com.microsoft.VSCode" ? "vscode" : "vscode-insiders"
            components.host = "file"
            components.path = "\(fileURL.path):\(line)"
        case "com.jetbrains.intellij", "com.jetbrains.intellij.ce":
            components.scheme = "idea"
            components.host = "open"
            components.queryItems = [URLQueryItem(name: "file", value: fileURL.path),
                                     URLQueryItem(name: "line", value: String(line))]
        default:
            return fileURL
        }
        guard let url = components.url else {
            throw WorkbenchError.InvalidInput(message: "The editor could not represent this file location.")
        }
        return url
    }
}
