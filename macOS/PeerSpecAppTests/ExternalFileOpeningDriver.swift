import AppKit
import Foundation

/// Exercises unsupported-file navigation and macOS destination routing with the production bridge.
@main
struct ExternalFileOpeningDriver {
    @MainActor static func main() async throws {
        _ = NSApplication.shared
        let seedIndex = CommandLine.arguments.firstIndex(of: "--seed")
        let root: URL
        if let seedIndex {
            guard CommandLine.arguments.indices.contains(seedIndex + 1) else {
                fatalError("--seed requires a disposable fixture path")
            }
            root = URL(fileURLWithPath: CommandLine.arguments[seedIndex + 1])
        } else {
            root = FileManager.default.temporaryDirectory.appendingPathComponent("external-files-\(UUID())")
        }
        defer { if seedIndex == nil { try? FileManager.default.removeItem(at: root) } }
        let project = root.appendingPathComponent("project")
        let folder = project.appendingPathComponent(".specs/external-files")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let html = Data("""
            <!doctype html><html><head><title>Peer Spec HTML opening check</title></head>
            <body><h1 id="result">Local HTML preview</h1><p>Opened from Peer Spec.</p>
            <script>document.getElementById('result').textContent = 'HTML preview opened';</script>
            </body></html>
            """.utf8)
        guard let pixel = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l1sAAAAASUVORK5CYII=") else {
            fatalError("invalid PNG fixture")
        }
        let files: [String: Data] = [
            "README.md": Data("# External files\n\n[HTML preview](preview.HTML)\n\nRetain this reading position.\n".utf8),
            "preview.HTML": html, "page.htm": html, "page.xhtml": html,
            "native notes #1.txt": Data("Native file opening check — Café 🚀\n".utf8),
            "attachment.pdf": Data("%PDF-1.4\nunsupported preview fixture\n".utf8),
            "archive.zip": Data([0x50, 0x4b, 0x03, 0x04, 0x00, 0xff]),
            "unknown.peerspec-no-handler": Data([0x00, 0xff, 0x01, 0x02]),
            "pixel.png": pixel,
            "deploy.command": Data("#!/bin/sh\nexit 99\n".utf8),
            "automation.py": Data("raise RuntimeError('must never execute')\n".utf8),
            "empty.txt": Data(),
            "bad.json": Data([0xff, 0x00])
        ]
        for (path, bytes) in files { try bytes.write(to: folder.appendingPathComponent(path)) }
        let storage = root.appendingPathComponent("state")
        // One workbench may hold a data directory, so seed it in a scope that ends before the model opens it.
        let specification = try await { () async throws -> SpecificationRow in
            let seeding = try await Workbench(dataDirectory: storage.path, interface: "ExternalFileOpeningDriver setup")
            _ = try await seeding.addProject(operationId: UUID().uuidString, path: project.path, label: "External file review", trust: .trusted)
            return try await seeding.openSpecification(path: folder.path)
        }()
        let model = WorkbenchViewModel(arguments: ["external-files-check", "--data-directory", storage.path])
        await model.start()
        guard let core = model.workbench else { fatalError("model did not open the data directory") }
        guard let editor = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.TextEdit"),
              let browserURL = URL(string: "https://example.com"),
              let browser = NSWorkspace.shared.urlForApplication(toOpen: browserURL) else {
            fatalError("this macOS integration check requires TextEdit and a default browser")
        }
        model.savePreferences(externalApplicationPath: editor.path)
        try await wait { !model.isSavingPreferences }
        model.select(.document(specificationID: specification.id, relativePath: "README.md"))
        try await wait { model.documentSnapshot?.relativePath == "README.md" && !model.isLoadingDocument }
        let key = DocumentKey(specificationID: specification.id, relativePath: "README.md")
        let position = CGPoint(x: 0, y: 120)
        model.setReadingPosition(position, for: key, mode: .read)
        guard let workspace = model.conversations,
              let draftID = await workspace.newGlobalDiscussion(specificationID: specification.id),
              let session = workspace.sessions[draftID] else { fatalError("missing draft workspace") }
        session.body = "Keep this draft through external-file navigation."

        for path in files.keys.sorted() where !["README.md", "bad.json", "empty.txt", "pixel.png"].contains(path) {
            model.selectDocument(path: path)
            try await wait { !model.isLoadingDocument }
            precondition(model.selectedDocument?.kind == .unsupported)
            precondition(model.documentSnapshot == nil && model.selectedAsset == nil && model.documentFailure == nil,
                         "unsupported files must offer external opening without decoding or claiming a read failure")
            let fileURL = folder.appendingPathComponent(path)
            if ExternalEditor.isHTML(fileURL) {
                let destination = try ExternalEditor.application(for: fileURL, applicationPath: "")
                precondition(destination == browser,
                             "HTML must use the default web browser")
            } else if let nativeApp = NSWorkspace.shared.urlForApplication(toOpen: fileURL) {
                let destination = try ExternalEditor.application(for: fileURL, applicationPath: "")
                precondition(destination == nativeApp)
            } else {
                do {
                    _ = try ExternalEditor.application(for: fileURL, applicationPath: "")
                    fatalError("missing file association must produce a visible error")
                } catch WorkbenchError.Unavailable { }
            }
            let explicitApp = try ExternalEditor.application(for: fileURL, applicationPath: editor.path)
            precondition(explicitApp == editor,
                         "explicit one-shot application choices must override the default destination")
            let savedBytes = try Data(contentsOf: fileURL)
            precondition(savedBytes == files[path], "navigation must preserve original bytes")
        }
        // The toolbar and unsupported-file buttons must obey the same core policy as citations.
        for path in ["deploy.command", "automation.py", "empty.txt", "preview.HTML", "pixel.png"] {
            model.selectDocument(path: path)
            try await wait { !model.isLoadingDocument }
            let target = try await model.resolveSelectedDocumentForExternalOpening(fileURL: folder.appendingPathComponent(path))
            switch target {
            case let .revealOnly(resolved):
                precondition(["deploy.command", "automation.py"].contains(path))
                guard URL(fileURLWithPath: resolved).resolvingSymlinksInPath()
                        == folder.appendingPathComponent(path).resolvingSymlinksInPath() else {
                    fatalError("Reveal target differs from selected fixture: \(resolved)")
                }
            case let .openInEditor(resolved, line):
                precondition(["empty.txt", "preview.HTML", "pixel.png"].contains(path) && line == 1)
                guard URL(fileURLWithPath: resolved).resolvingSymlinksInPath()
                        == folder.appendingPathComponent(path).resolvingSymlinksInPath() else {
                    fatalError("Open target differs from selected fixture: \(resolved)")
                }
            case .specification:
                fatalError("inventory opening must return an external destination")
            }
        }
        model.selectDocument(path: "archive.zip")
        try await wait { !model.isLoadingDocument }
        do {
            _ = try await model.resolveSelectedDocumentForExternalOpening(fileURL: folder.appendingPathComponent("archive.zip"))
            fatalError("binary files must not bypass the shared core opening policy")
        } catch let error as WorkbenchError {
            precondition(WorkbenchErrorPresentation.present(error).code == "invalid_encoding")
        }
        model.selectDocument(path: "empty.txt")
        try await wait { !model.isLoadingDocument }
        try FileManager.default.removeItem(at: folder.appendingPathComponent("empty.txt"))
        do {
            _ = try await model.resolveSelectedDocumentForExternalOpening(fileURL: folder.appendingPathComponent("empty.txt"))
            fatalError("a removed file must not use the inventory's stale path")
        } catch { }
        try Data().write(to: folder.appendingPathComponent("empty.txt"))
        model.selectDocument(path: "preview.HTML")
        try await wait { !model.isLoadingDocument }
        do {
            _ = try await model.resolveSelectedDocumentForExternalOpening(fileURL: folder.appendingPathComponent("README.md"))
            fatalError("a stale control must not open another selected document")
        } catch WorkbenchError.Unavailable { }
        model.selectDocument(path: "bad.json")
        try await wait { !model.isLoadingDocument }
        precondition(model.documentFailure != nil && model.documentSnapshot == nil,
                     "a failed supported preview must retain its diagnostic")
        model.selectDocument(path: "README.md")
        try await wait { model.documentSnapshot?.relativePath == "README.md" && !model.isLoadingDocument }
        precondition(model.readingPosition(for: key, mode: .read) == position)
        model.openDocumentLink(relativePath: "preview.HTML", fragment: nil, generation: model.documentGeneration)
        try await wait { !model.isLoadingDocument }
        precondition(model.selectedDocumentPath == "preview.HTML" && model.documentFailure == nil,
                     "Markdown links must reach the same external-opening presentation")
        precondition(session.body == "Keep this draft through external-file navigation.")
        precondition(model.externalApplicationPath == editor.path)
        let preferences = try await core.presentationPreferences()
        precondition(preferences.externalApplicationPath == editor.path,
                     "external-file navigation must preserve the saved editor")
        model.selectDocument(path: "README.md")
        try await wait { model.documentSnapshot?.relativePath == "README.md" && !model.isLoadingDocument }
        let savedEditor = try ExternalEditor.application(for: folder.appendingPathComponent("README.md"),
                                                        applicationPath: model.externalApplicationPath)
        precondition(savedEditor == editor)
        print("EXTERNAL_FILE_NAVIGATION_AND_DESTINATIONS=PASS")
        if seedIndex != nil { print("EXTERNAL_FILE_FIXTURE=\(root.path)") }
    }

    @MainActor private static func wait(_ condition: () -> Bool) async throws {
        for _ in 0..<200 {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(30))
        }
        fatalError("external-file check timed out")
    }
}
