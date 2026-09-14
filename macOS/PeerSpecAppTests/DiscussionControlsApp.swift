import SwiftUI

/// Disposable native walkthrough of production controls; startup discovers models but starts no agent turn.
@main
struct DiscussionControlsApp: App {
    private static let reviewRoot = Bundle.main.object(forInfoDictionaryKey: "PeerSpecReviewFixtureRoot") as? String
    private static let root = reviewRoot.map { URL(fileURLWithPath: $0) } ?? Bundle.main.bundleURL.deletingLastPathComponent()
        .appendingPathComponent(Bundle.main.object(forInfoDictionaryKey: "PeerSpecFixtureDirectory") as? String ?? "discussion-controls-fixture")
    @StateObject private var model = WorkbenchViewModel(arguments: [
        "DiscussionControlsApp", "--data-directory", root.appendingPathComponent("state").path
    ])
    @State private var prepared = false
    @State private var failure: String?
    @AppStorage("appearance-preference") private var appearanceRawValue = AppearancePreference.system.rawValue

    var body: some Scene {
        Window("Peer Spec · Discussion Controls", id: "fixture") {
            VStack(spacing: 0) {
                if let failure { Text(failure).foregroundStyle(.red).textSelection(.enabled) }
                WorkbenchView(model: model)
            }
            .frame(minWidth: 900, minHeight: 600)
            .focusedSceneObject(model)
            .onAppear { NSApp.appearance = AppearancePreference(rawValue: appearanceRawValue)?.nsAppearance }
            .task {
                guard !prepared else { return }
                prepared = true
                do { try await prepare() } catch { failure = error.localizedDescription }
            }
        }
        .defaultSize(width: 1280, height: 820)
        .commands { PeerSpecCommands() }
    }

    @MainActor
    private func prepare() async throws {
        let specification = Self.root.appendingPathComponent(Self.reviewRoot == nil ? "specification" : "spec")
        try FileManager.default.createDirectory(at: specification, withIntermediateDirectories: true)
        let readme = specification.appendingPathComponent("README.md")
        let isNewFixture = !FileManager.default.fileExists(atPath: readme.path)
        if isNewFixture {
            try Data("""
            # Review a specification

            Discuss a passage beside its source, or ask a question about the whole specification.

            ```mermaid
            flowchart LR
                Read --> Discuss
                Discuss --> Review
            ```

            ## Durable discussions

            Messages remain in their original thread when you navigate between documents.

            ```swift
            let discussion = "Review this block"
            // Comments remain readable in either appearance.
            ```
            """.utf8).write(to: readme)
        }
        await model.start()
        guard let workbench = model.workbench, let workspace = model.conversations else {
            throw CocoaError(.fileReadUnknown)
        }
        let opened = try await workbench.openSpecification(path: specification.path)
        await model.reloadCatalog()
        if isNewFixture {
            let draft = try await workbench.startChatDraft(specificationId: opened.id, draftId: UUID().uuidString)
            let saved = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision,
                                                     title: "Review the discussion flow", body: "How should this review flow handle follow-up questions?")
            _ = try await workbench.submitMessage(draftId: saved.id, draftRevision: saved.revision, submissionId: UUID().uuidString)
        }
        await workspace.load(specificationID: opened.id)
        model.select(.document(specificationID: opened.id, relativePath: "README.md"))
        model.isChatVisible = false
        if let draftID = workspace.draftIDs[opened.id]?.first {
            workspace.selectDiscussion(specificationID: opened.id, draftID: draftID)
        }
    }
}
