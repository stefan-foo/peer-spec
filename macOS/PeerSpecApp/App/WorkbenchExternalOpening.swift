import AppKit

extension WorkbenchViewModel {
    /// Checks the clicked inventory file with the shared core at action time. A navigation change
    /// invalidates the pending action, so stale controls cannot open a different document.
    func resolveSelectedDocumentForExternalOpening(fileURL: URL) async throws -> ReferenceTarget {
        guard let workbench, let specification = selectedSpecification,
              let document = selectedDocument,
              fileURL.standardizedFileURL == URL(fileURLWithPath: specification.path, isDirectory: true)
                .appendingPathComponent(document.relativePath).standardizedFileURL else {
            throw WorkbenchError.unavailable("The selected document is no longer available.")
        }
        let generation = documentGeneration
        let target = try await workbench.resolveDocumentReference(
            specificationId: specification.id, relativePath: document.relativePath)
        try Task.checkCancellation()
        guard generation == documentGeneration,
              selectedSpecification?.id == specification.id,
              selectedDocumentPath == document.relativePath else { throw CancellationError() }
        return target
    }

    /// Launches only the core's checked destination. Launcher files always reveal in Finder,
    /// even when the user requested a particular application.
    func openSelectedDocumentExternally(fileURL: URL, applicationPath: String) async throws {
        switch try await resolveSelectedDocumentForExternalOpening(fileURL: fileURL) {
        case let .openInEditor(path, _):
            try await ExternalEditor.open(fileURL: URL(fileURLWithPath: path), applicationPath: applicationPath)
        case let .revealOnly(path):
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
        case .specification:
            throw WorkbenchError.unavailable("The document has no external opening destination.")
        }
    }

    /// Reveals only a destination revalidated against the current inventory and source authority.
    func revealSelectedDocument(fileURL: URL) async throws {
        switch try await resolveSelectedDocumentForExternalOpening(fileURL: fileURL) {
        case let .openInEditor(path, _), let .revealOnly(path):
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
        case .specification:
            throw WorkbenchError.unavailable("The document has no external opening destination.")
        }
    }
}
