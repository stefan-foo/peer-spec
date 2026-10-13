import AppKit
import Foundation

/// Exercises provider identity and independent settings against disposable core state, without model calls.
@MainActor
enum ProviderSelectionChecks {
    static func run() async throws {
        _ = NSApplication.shared
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("peer-native-providers-\(UUID())")
        let spec = root.appendingPathComponent("spec")
        try FileManager.default.createDirectory(at: spec, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("# Provider selection\n".utf8).write(to: spec.appendingPathComponent("README.md"))
        let workbench = try await Workbench(dataDirectory: root.appendingPathComponent("state").path, interface: "ProviderSelectionChecks")
        let changes = WorkbenchChanges(workbench: workbench)
        defer { changes.stop() }
        let settings = AgentSettings(workbench: workbench, changes: changes)
        await settings.loadConfiguration()
        require(settings.codexSettings?.enabled == true && settings.claudeSettings?.enabled == false, "default provider switches")
        require(await settings.saveProviderInstallation(.codex, enabled: false, path: ""), "disable Codex")
        let missing = root.appendingPathComponent("missing-claude").path
        require(await settings.saveProviderInstallation(.claudeCode, enabled: true, path: missing), "enable Claude")
        settings.discover()
        let deadline = ContinuousClock.now.advanced(by: .seconds(10))
        while settings.isDiscovering && ContinuousClock.now < deadline { try await Task.sleep(for: .milliseconds(10)) }
        guard let setup = settings.setup, let claude = setup.models.first(where: { $0.provider == .claudeCode }) else {
            fatalError("Claude models must be independent of Codex: \(settings.failure ?? "missing setup")")
        }
        require(!setup.available && setup.models.allSatisfy { $0.provider == .claudeCode }, "Codex availability is not all-provider availability")
        require(setup.providers.first { $0.provider == .claudeCode }?.state == .notInstalled, "missing executable state")
        settings.selectDefaultModel(claude.selectionID)
        require(settings.canSaveProviderSettings, "Claude-only defaults can save")
        require(await settings.saveProviderSettings(), "save Claude defaults")
        require(try await workbench.inlineChatDefaults()?.model == claude.reference, "defaults retain provider")
        require(try await workbench.codexSettings().enabled == false, "default save preserves disabled Codex")
        let specification = try await workbench.openSpecification(path: spec.path)
        let draft = try await workbench.startChatDraft(specificationId: specification.id, draftId: UUID().uuidString)
        let session = ConversationSession(workbench: workbench, draft: draft, agentSettings: settings)
        session.selectModel(claude.selectionID)
        guard let effort = claude.reasoningEfforts.last else { fatalError("missing Claude effort") }
        session.selectReasoningEffort(effort)
        require(session.modelSelection?.model == claude.reference && session.selectedModel?.provider == .claudeCode, "session choices retain Claude")
        require(await session.prepareToClose(), "save session selection")
        require(try await workbench.readDraft(draftId: draft.id).composerPreferences.model?.model == claude.reference, "session identity persists")
        settings.selectDiagramRepairModel(claude.selectionID)
        require(await settings.saveDiagramRepairSettings(), "save diagram choice")
        require(try await workbench.diagramRepairDefaults()?.model == claude.reference, "diagram repair retains provider")
        let collision = [
            AgentModel(provider: .codex, id: "same", displayName: "Codex", description: "", reasoningEfforts: ["low"], defaultReasoningEffort: "low"),
            AgentModel(provider: .claudeCode, id: "same", displayName: "Claude", description: "", reasoningEfforts: ["high"], defaultReasoningEffort: "high")
        ]
        require(collision.model(for: "same") == nil && collision.model(for: "claude:same")?.provider == .claudeCode, "colliding IDs require provider")
        require(!(await settings.saveProviderInstallation(.claudeCode, enabled: true, path: "relative")), "relative path rejected")
        require(try await workbench.claudeCodeSettings().executablePath == missing, "invalid path preserves saved choice")
        require(await settings.saveProviderInstallation(.claudeCode, enabled: false, path: missing), "disable Claude")
        require(!settings.canSaveProviderSettings, "disabled provider cannot save a default")
        require(try await workbench.inlineChatDefaults()?.model == claude.reference, "turning off keeps saved selection")
        let restored = AgentSettings(workbench: workbench, changes: changes)
        await restored.loadConfiguration()
        require(restored.defaultModelReference == claude.reference && restored.modelReference == claude.reference, "startup restores provider")
        print("NATIVE_PROVIDER_SELECTION=PASS CLAUDE_ONLY=PASS SESSION_PERSISTENCE=PASS COLLISION=PASS DISABLED=PASS INVALID_PATH=PASS NO_MODEL_CALL=PASS")
    }

    private static func require(_ condition: Bool, _ message: String) { if !condition { fatalError(message) } }
}
