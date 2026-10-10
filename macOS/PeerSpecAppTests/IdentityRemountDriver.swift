import Foundation

/// Exercises project identity and retained source/history across a macOS volume remount.
///
/// The setup invocation creates one project and discussion, then writes only the
/// observed identifiers and source evidence to the caller-provided JSON file. The
/// verify invocation reopens that same path through `addProject` and checks that
/// the existing records are reused after the volume's device number changes.
@main
struct IdentityRemountDriver {
    private struct Baseline: Codable {
        let projectID: String
        let specificationID: String
        let documentRevision: String
        let documentSource: String
        let conversationID: String
        let messageID: String
        let messageBody: String
    }

    static func main() async throws {
        let arguments = CommandLine.arguments
        guard arguments.count == 5 else {
            throw DriverError.usage
        }

        let mode = arguments[1]
        let projectPath = arguments[2]
        let dataDirectory = arguments[3]
        let baselinePath = URL(fileURLWithPath: arguments[4], isDirectory: false)

        switch mode {
        case "setup":
            try await setup(
                projectPath: projectPath,
                dataDirectory: dataDirectory,
                baselinePath: baselinePath
            )
        case "verify":
            try await verify(
                projectPath: projectPath,
                dataDirectory: dataDirectory,
                baselinePath: baselinePath
            )
        default:
            throw DriverError.usage
        }
    }

    private static func setup(
        projectPath: String,
        dataDirectory: String,
        baselinePath: URL
    ) async throws {
        let projectURL = URL(fileURLWithPath: projectPath, isDirectory: true)
        let specificationURL = projectURL
            .appendingPathComponent(".specs", isDirectory: true)
            .appendingPathComponent("example", isDirectory: true)
        try FileManager.default.createDirectory(at: specificationURL, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(
            at: projectURL.appendingPathComponent("specs", isDirectory: true),
            withIntermediateDirectories: true
        )
        let source = "# Remount Fixture\n\nStable source evidence.\n"
        try Data(source.utf8).write(
            to: specificationURL.appendingPathComponent("README.md"),
            options: .atomic
        )

        let workbench = try await Workbench(dataDirectory: dataDirectory, interface: "IdentityRemountDriver")
        let added = try await workbench.addProject(operationId: UUID().uuidString, path: projectPath, label: "Remount Fixture", trust: .trusted)
        guard let project = added.catalog.projects.first(where: { $0.id == added.projectId }),
              project.specifications.count == 1,
              let specification = project.specifications.first else {
            throw DriverError.failure("setup catalog did not contain exactly one project/specification")
        }

        let document = try await workbench.readDocument(
            operationId: UUID().uuidString,
            specificationId: specification.id,
            relativePath: "README.md"
        )
        guard document.source == source else {
            throw DriverError.failure("setup source changed during capture")
        }

        let draftID = UUID().uuidString
        let draft = try await workbench.startDiscussionDraft(
            specificationId: specification.id,
            draftId: draftID,
            relativePath: "README.md",
            expectedRevision: document.revision,
            startUtf16: 0,
            endUtf16: 6
        )
        let savedDraft = try await workbench.saveDraft(
            draftId: draft.id,
            expectedRevision: draft.revision,
            title: "Remount discussion",
            body: "Confirm the source survives a volume remount."
        )
        let submission = try await workbench.submitAndAct(request: SubmitRequest(
            draftId: savedDraft.id,
            draftRevision: savedDraft.revision,
            submissionId: UUID().uuidString,
            contentDigest: "fixture",
            mode: .post, targetRun: nil, choice: nil, refinementId: nil
        ))
        let messages = try await workbench.listMessages(
            conversationId: submission.conversationId,
            after: 0
        )
        guard messages.count == 1, let message = messages.first,
              message.id == submission.messageId else {
            throw DriverError.failure("setup discussion submission was not retained")
        }

        let baseline = Baseline(
            projectID: project.id,
            specificationID: specification.id,
            documentRevision: document.revision,
            documentSource: document.source,
            conversationID: submission.conversationId,
            messageID: message.id,
            messageBody: message.body
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(baseline).write(to: baselinePath, options: .atomic)
        print("IDENTITY_REMOUNT_SETUP=PASS")
    }

    private static func verify(
        projectPath: String,
        dataDirectory: String,
        baselinePath: URL
    ) async throws {
        let baselineData = try Data(contentsOf: baselinePath)
        let baseline = try JSONDecoder().decode(Baseline.self, from: baselineData)
        let workbench = try await Workbench(dataDirectory: dataDirectory, interface: "IdentityRemountDriver")
        let reopened = try await workbench.addProject(operationId: UUID().uuidString, path: projectPath, label: "Should Not Replace Label", trust: .trusted)
        guard reopened.projectId == baseline.projectID else {
            throw DriverError.failure("addProject returned a new project identity after remount")
        }

        let catalog = try await workbench.listCatalog()
        guard catalog.projects.count == 1,
              catalog.standaloneSpecs.isEmpty,
              let project = catalog.projects.first,
              project.id == baseline.projectID,
              project.specifications.count == 1,
              project.specifications[0].id == baseline.specificationID else {
            throw DriverError.failure("remount catalog did not retain exactly one project/specification")
        }

        let document = try await workbench.readDocument(
            operationId: UUID().uuidString,
            specificationId: baseline.specificationID,
            relativePath: "README.md"
        )
        guard document.revision == baseline.documentRevision,
              document.source == baseline.documentSource else {
            throw DriverError.failure("remount source revision or text changed")
        }

        let messages = try await workbench.listMessages(
            conversationId: baseline.conversationID,
            after: 0
        )
        guard messages.count == 1,
              messages[0].id == baseline.messageID,
              messages[0].body == baseline.messageBody else {
            throw DriverError.failure("remount message identity or body changed")
        }
        let history = try await workbench.messageHistory(messageId: baseline.messageID, afterVersion: 0)
        guard history.contains(where: { $0.id == baseline.messageID }) else {
            throw DriverError.failure("remount message history no longer contains the submitted message")
        }
        print("IDENTITY_REMOUNT_VERIFY=PASS")
    }

    private enum DriverError: LocalizedError {
        case usage
        case failure(String)

        var errorDescription: String? {
            switch self {
            case .usage:
                return "usage: identity-remount-driver setup|verify PROJECT_PATH DATA_DIRECTORY BASELINE_JSON"
            case let .failure(message):
                return message
            }
        }
    }
}
