import AppKit
import Foundation

/// Captures the running app window for CLI-native rendering evidence when screen recording is unavailable.
/// The explicit validation argument does not alter workbench state or simulate control interaction.
@MainActor
enum NativeValidationCapture {
    private static let snapshotOption = "--validation-snapshot"

    static func captureIfRequested(model: WorkbenchViewModel, arguments: [String]) async {
        let matches = arguments.indices.filter { arguments[$0] == snapshotOption }
        guard matches.count == 1, let optionIndex = matches.first else { return }
        let pathIndex = arguments.index(after: optionIndex)
        guard arguments.indices.contains(pathIndex), arguments[pathIndex].hasPrefix("/") else {
            print("PEER_SPEC_VALIDATION_SNAPSHOT_ERROR=--validation-snapshot requires one absolute path")
            return
        }

        let requestedDraftID = argumentValue("--validation-chat-draft-id", arguments: arguments)
        if requestedDraftID != nil { model.isChatVisible = true }
        if model.selection == nil {
            let available = ((model.catalog?.projects.flatMap(\.specifications) ?? [])
                + (model.catalog?.standaloneSpecs ?? [])).filter(\.available)
            let requestedTitle = argumentValue("--validation-specification-title", arguments: arguments)
            let specification = requestedTitle.flatMap { title in
                available.first { $0.title == title }
            } ?? available.first
            if let specification {
                model.select(.specification(specification.id))
                for _ in 0..<40 where model.isLoadingDocuments {
                    try? await Task.sleep(for: .milliseconds(50))
                }
                if let requestedPath = argumentValue("--validation-document-path", arguments: arguments),
                   model.documents.contains(where: { $0.relativePath == requestedPath }) {
                    model.selectDocument(path: requestedPath)
                }
                for _ in 0..<40 {
                    if model.documentSnapshot != nil || model.selectedAsset != nil || model.documentFailure != nil {
                        break
                    }
                    try? await Task.sleep(for: .milliseconds(50))
                }
            }
        }

        if let requestedDraftID, let specification = model.selectedSpecification,
           let conversations = model.conversations {
            await conversations.load(specificationID: specification.id)
            guard let session = conversations.sessions[requestedDraftID] else {
                print("PEER_SPEC_VALIDATION_SNAPSHOT_ERROR=requested chat draft is unavailable")
                return
            }
            await session.loadMessages(after: 0)
            conversations.selectedDraftIDs[specification.id] = requestedDraftID
            model.isChatVisible = true
        }

        NSApp.activate()
        guard let window = NSApp.windows.first(where: { $0.isVisible }),
              let contentView = window.contentView else {
            print("PEER_SPEC_VALIDATION_SNAPSHOT_ERROR=no visible app window")
            return
        }
        window.makeKeyAndOrderFront(nil)
        try? await Task.sleep(for: .milliseconds(300))
        window.displayIfNeeded()
        let capturedView = contentView.superview ?? contentView
        let bounds = capturedView.bounds
        guard bounds.width > 0, bounds.height > 0,
              let bitmap = capturedView.bitmapImageRepForCachingDisplay(in: bounds) else {
            print("PEER_SPEC_VALIDATION_SNAPSHOT_ERROR=window cannot create a bitmap representation")
            return
        }
        capturedView.cacheDisplay(in: bounds, to: bitmap)
        guard let png = bitmap.representation(using: .png, properties: [:]) else {
            print("PEER_SPEC_VALIDATION_SNAPSHOT_ERROR=window bitmap cannot encode PNG")
            return
        }

        let destination = URL(fileURLWithPath: arguments[pathIndex]).standardizedFileURL
        do {
            try png.write(to: destination, options: .atomic)
            print("PEER_SPEC_VALIDATION_SNAPSHOT=\(destination.path)")
            if arguments.contains("--quit-after-validation"),
               argumentValue("--validation-reader-snapshot", arguments: arguments) == nil {
                NSApp.terminate(nil)
            }
        } catch {
            print("PEER_SPEC_VALIDATION_SNAPSHOT_ERROR=\(error.localizedDescription)")
        }
    }

    private static func argumentValue(_ option: String, arguments: [String]) -> String? {
        guard let index = arguments.firstIndex(of: option) else { return nil }
        let valueIndex = arguments.index(after: index)
        guard arguments.indices.contains(valueIndex) else { return nil }
        return arguments[valueIndex]
    }

}
