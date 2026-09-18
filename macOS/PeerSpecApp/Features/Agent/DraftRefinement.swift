import SwiftUI

/// Main-actor owner of one background draft rewrite. Edits and closure invalidate late results.
@MainActor
final class DraftRefinement: ObservableObject {
    typealias Operation = @MainActor (String, OperationCancellation) async throws -> String
    private let operation: Operation
    private var cancellation: OperationCancellation?
    private var task: Task<Void, Never>?
    private var generation: UInt64 = 0
    @Published private(set) var isRunning = false
    @Published private(set) var failure: String?
    @Published private(set) var originalDraft: String?

    init(operation: @escaping Operation) { self.operation = operation }

    convenience init(workbench: Workbench, specificationID: String) {
        self.init { draft, cancellation in
            try await workbench.refinePrompt(specificationId: specificationID, draft: draft, cancellation: cancellation)
        }
    }

    /// Any intervening edit, including clearing after Send, invalidates the captured draft.
    func draftDidChange() {
        originalDraft = nil
        cancel()
    }

    func cancel() {
        generation &+= 1
        cancellation?.cancel()
        task?.cancel()
    }

    /// Applies only a completed result for the unchanged draft, then retains one explicit undo.
    func start(draft: String, replace: @escaping @MainActor (String) -> Void) {
        guard !isRunning, !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        generation &+= 1
        let capturedGeneration = generation
        let signal = OperationCancellation()
        cancellation = signal
        isRunning = true
        failure = nil
        task = Task {
            defer { isRunning = false; cancellation = nil; task = nil }
            do {
                let refined = try await operation(draft, signal)
                guard !Task.isCancelled, generation == capturedGeneration else { return }
                // Clear cancellation ownership before the replacement triggers the normal draft observer.
                cancellation = nil
                task = nil
                isRunning = false
                replace(refined)
                originalDraft = draft
            } catch {
                if !Task.isCancelled, generation == capturedGeneration {
                    failure = WorkbenchErrorPresentation.describe(error)
                }
            }
        }
    }

    func undo(replace: (String) -> Void) {
        guard !isRunning, let originalDraft else { return }
        self.originalDraft = nil
        replace(originalDraft)
    }

    /// Quit/deletion waits for provider teardown before releasing the owning session.
    func finishClosing() async { cancel(); await task?.value }
}

/// Compact shared controls used in inline, docked and detached discussion composers.
struct DraftRefinementControls: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var refinement: DraftRefinement

    var body: some View {
        HStack(spacing: 6) {
            if refinement.isRunning {
                ProgressView().controlSize(.mini).accessibilityLabel("Refining prompt")
                Button { refinement.cancel() } label: {
                    Label("Cancel prompt refinement", systemImage: "xmark").labelStyle(.iconOnly)
                }.help("Cancel prompt refinement and keep the draft")
            } else {
                Button("Refine") { session.refineDraft() }
                    .disabled(!session.canSend)
                    .help("Refine this draft using your global instructions and model")
                    .accessibilityIdentifier("refine-prompt")
            }
            if refinement.originalDraft != nil {
                Button { refinement.undo { session.body = $0 } } label: {
                    Label("Undo refinement", systemImage: "arrow.uturn.backward").labelStyle(.iconOnly)
                }
                .disabled(refinement.isRunning || session.isClosing || session.isPosting)
                .help("Undo refinement")
            }
        }
        .buttonStyle(.bordered).controlSize(.small).fixedSize()
    }
}

/// Observes refinement errors without relaying background state through the full conversation transcript.
struct DraftRefinementFailure: View {
    @ObservedObject var refinement: DraftRefinement
    var body: some View {
        if let failure = refinement.failure {
            Text(failure).font(.caption).foregroundStyle(.red).textSelection(.enabled)
        }
    }
}
