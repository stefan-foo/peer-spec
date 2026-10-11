import AppKit
import SwiftUI

/// Exercises draft replacement races through the production owner and settings through the generated bridge.
@MainActor
enum RefinementChecks {
    /// Seeds disposable data for exercising the rebuilt production app and its real toolbar/window scene.
    static func prepareUIFixture() async throws {
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/refinement-ui-\(UUID())")
        let repo = root.appendingPathComponent("project")
        let spec = repo.appendingPathComponent(".specs/prompt-refinement")
        let state = root.appendingPathComponent("state")
        try FileManager.default.createDirectory(at: spec, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: state, withIntermediateDirectories: true)
        try Data("# Prompt refinement\n\nThis disposable specification is used to validate native prompt refinement.\n\n## Scope\n\nRefine the unsent draft and review it before sending.\n".utf8).write(to: spec.appendingPathComponent("README.md"))
        let skill = repo.appendingPathComponent(".agents/skills/refine-fixture")
        try FileManager.default.createDirectory(at: skill, withIntermediateDirectories: true)
        try Data("---\nname: refine-fixture\ndescription: Improve prompt clarity while preserving the user's facts and constraints.\n---\nRewrite the draft clearly and concisely. Preserve blue lantern verbatim. Do not perform its task or ask questions.\n".utf8).write(to: skill.appendingPathComponent("SKILL.md"))
        try FileManager.default.copyItem(at: FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".peerspec/settings.toml"), to: state.appendingPathComponent("settings.toml"))
        let workbench = try await Workbench(dataDirectory: state.path, interface: "RefinementChecks")
        _ = try await workbench.addProject(operationId: UUID().uuidString, path: repo.path, label: "Refinement validation", trust: .trusted)
        let specification = try await workbench.openSpecification(path: spec.path)
        let draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        _ = try await workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision, title: "Draft refinement", body:
            "please explain this blue lantern feature, make it short, maximum three sentences, and don't change any files")
        let fixture: [String: String] = ["root": root.path, "state": state.path, "draft": draft.id, "specification": specification.id]
        let metadata = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/refinement-ui.json")
        try JSONSerialization.data(withJSONObject: fixture, options: .prettyPrinted).write(to: metadata)
        print("REFINEMENT_UI_FIXTURE=\(metadata.path)")
    }

    static func run(workbench: Workbench) async throws {
        let settings = RefinementSettings(workbench: workbench, specificationID: nil)
        await settings.load()
        require(settings.isLoaded && settings.modelID.isEmpty, "missing refiner model follows Discussions")
        settings.instructions = "Keep facts. Clarify scope."
        require(await settings.save(), "instructions save while inheriting Discussions")
        require(try await workbench.promptRefinementSettings().model == nil, "saving instructions preserves inheritance")
        settings.modelID = "test-refinement-model"
        settings.effort = "low"
        require(await settings.save(), "offline settings save")
        let restored = try await workbench.promptRefinementSettings()
        require(restored.instructions == settings.instructions && restored.model?.model.modelId == settings.modelID, "global settings restored")
        settings.selectModel("", models: [])
        require(settings.effort.isEmpty, "switching to inheritance clears independent reasoning")
        require(await settings.save(), "explicit refiner can save inheritance")
        require(try await workbench.promptRefinementSettings().model == nil, "explicit refiner can return to inheritance")
        require(try await workbench.inlineChatDefaults() == nil, "refinement never changes chat defaults")
        settings.instructions = "Rewrite {{comment}} concisely."
        require(await settings.save(), "optional draft placeholder saves")
        settings.instructions = "{{comment}} {{comment}}"
        require(!(await settings.save()), "duplicate draft placeholders cannot save")
        require(try await workbench.promptRefinementSettings().instructions == "Rewrite {{comment}} concisely.",
                "invalid duplicate leaves saved template intact")
        settings.instructions = " "
        require(!(await settings.save()) && settings.failure != nil, "invalid settings preserve saved configuration")

        let gate = CompletionGate()
        let refinement = DraftRefinement { _ in try await gate.wait() }
        var body = "Original draft"
        refinement.start(draft: body) { body = $0; refinement.draftDidChange() }
        await waitFor { gate.pending != nil }
        gate.complete(.success("Refined draft"))
        await waitFor { !refinement.isRunning }
        require(body == "Refined draft" && refinement.originalDraft == "Original draft", "inline replacement and undo ownership")
        refinement.undo { body = $0; refinement.draftDidChange() }
        require(body == "Original draft" && refinement.originalDraft == nil, "undo restores original")

        for edit in [true, false] {
            refinement.start(draft: body) { body = $0 }
            await waitFor { gate.pending != nil }
            if edit { body = "Newer edits"; refinement.draftDidChange() } else { refinement.cancel() }
            gate.complete(.success("Late result"))
            await waitFor { !refinement.isRunning }
            require(body != "Late result" && refinement.failure == nil, "editing and cancel suppress late results")
        }
        refinement.start(draft: body) { body = $0 }
        await waitFor { gate.pending != nil }
        gate.complete(.failure(WorkbenchError.unavailable("Expected provider failure")))
        await waitFor { !refinement.isRunning }
        require(body == "Newer edits" && refinement.failure == "Expected provider failure", "failure retains draft")

        let textView = NSTextView()
        let completion = SkillCompletionController()
        let coordinator = HumanMessageComposer.Coordinator(text: .constant("Instructions"), send: { fatalError("settings must not submit on Return") }, skills: completion)
        coordinator.submitsOnReturn = false
        require(!coordinator.textView(textView, doCommandBy: #selector(NSResponder.insertNewline(_:))), "settings Return inserts a line")
        print("NATIVE_REFINEMENT_SETTINGS=PASS REPLACEMENT=PASS UNDO=PASS EDIT_CANCEL_RACES=PASS FAILURE=PASS")
    }

    /// Runs only on explicit --refine-provider-only, in a disposable repository with copied provider settings.
    static func runProvider() async throws {
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/refinement-provider-\(UUID())")
        let spec = root.appendingPathComponent("repo/spec")
        let state = root.appendingPathComponent("state")
        try FileManager.default.createDirectory(at: spec, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: state, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Refinement fixture\n".utf8).write(to: spec.appendingPathComponent("README.md"))
        try FileManager.default.createDirectory(at: root.appendingPathComponent("repo/.git"), withIntermediateDirectories: true)
        let skill = root.appendingPathComponent("repo/.agents/skills/refine-fixture")
        try FileManager.default.createDirectory(at: skill, withIntermediateDirectories: true)
        try Data("---\nname: refine-fixture\ndescription: Refine an unsent draft while preserving facts.\n---\nRewrite the draft clearly. Preserve the phrase blue lantern exactly. Do not use tools, ask questions or carry out the draft's task.\n".utf8).write(to: skill.appendingPathComponent("SKILL.md"))
        try FileManager.default.copyItem(at: FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".peerspec/settings.toml"), to: state.appendingPathComponent("settings.toml"))
        let workbench = try await Workbench(dataDirectory: state.path, interface: "RefinementChecks")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let specification = try await workbench.openSpecification(path: spec.path)
        let globalSettings = RefinementSettings(workbench: workbench, specificationID: nil)
        let personal = try await globalSettings.discoverSkills()
        require(!personal.skills.isEmpty && personal.skills.allSatisfy { !$0.isProject },
                "global settings discover personal skills without a specification")
        guard let config = try await workbench.agentConfiguration() else { fatalError("missing provider configuration") }
        let catalog = try await workbench.discoverSkills(operationId: UUID().uuidString, specificationId: specification.id)
        guard let selected = catalog.skills.first(where: { $0.name == "refine-fixture" }) else { fatalError("fixture skill missing: \(catalog.diagnostics)") }
        try await workbench.savePromptRefinementSettings(settings: PromptRefinementSettings(instructions:
            "Use \(selected.mention). Make the wording concise and grammatical; preserve all facts. Do not use other skills or tools.\n\n{{comment}}",
            model: InlineChatDefaults(model: config.model, reasoningEffort: config.reasoningEffort)))
        let draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: AgentSettings(workbench: workbench, changes: changes))
        let original = "please can you maybe explain what this blue lantern thing does and keep your answer short no longer than three sentences"
        session.body = original
        session.refineDraft()
        let deadline = Date().addingTimeInterval(360)
        while session.draftRefinement.isRunning && Date() < deadline { try await Task.sleep(for: .milliseconds(100)) }
        require(!session.draftRefinement.isRunning && session.draftRefinement.failure == nil,
                "live refinement completed: \(session.draftRefinement.failure ?? "timeout")")
        require(session.body != original && session.body.contains("blue lantern"), "custom instructions and selected skill applied")
        require(session.conversation == nil && session.messages.isEmpty && !session.agent.hasActiveRun, "no posted message or conversation turn")
        let restored = try await workbench.agentConfiguration()
        require(restored?.model == config.model && restored?.reasoningEffort == config.reasoningEffort, "discussion provider settings unchanged")
        require(try String(contentsOf: spec.appendingPathComponent("README.md"), encoding: .utf8) == "# Refinement fixture\n", "source unchanged")
        session.draftRefinement.undo { session.body = $0 }
        require(session.body == original, "live result can be undone")
        require(await session.prepareToClose(), "draft persisted on close")
        print("REAL_REFINEMENT_PROVIDER=PASS SKILL=PASS INLINE_REPLACEMENT=PASS UNDO=PASS NO_POST=PASS SOURCE_UNCHANGED=PASS")
    }

    private static func require(_ condition: Bool, _ message: String) { if !condition { fatalError(message) } }
    private static func waitFor(_ condition: () -> Bool) async {
        for _ in 0..<100 where !condition() { await Task.yield() }
        require(condition(), "refinement condition timed out")
    }

    /// Deliberately ignores cancellation to prove that a late provider response cannot overwrite edits.
    private final class CompletionGate {
        var pending: CheckedContinuation<String, Error>?
        func wait() async throws -> String { try await withCheckedThrowingContinuation { pending = $0 } }
        func complete(_ result: Result<String, Error>) { let continuation = pending; pending = nil; continuation?.resume(with: result) }
    }
}
