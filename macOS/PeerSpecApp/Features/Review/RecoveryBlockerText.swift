import Foundation

/// Native wording and identity for the core's recovery blockers.
///
/// The core decides which actions a blocker offers; this file only explains them. Every confirmation says exactly
/// what happens to the files on disk, because Complete, Revert, Abandon and Discard each leave them differently.
extension RecoveryAction {
    var label: String {
        switch self {
        case .complete: "Complete"
        case .revert: "Revert"
        case .abandon: "Abandon (keep files)"
        case .discard: "Discard"
        }
    }

    /// Revert and Discard change files on disk, so their confirmation uses the destructive role.
    var isDestructive: Bool {
        switch self {
        case .revert, .discard: true
        case .complete, .abandon: false
        }
    }

    var identifier: String {
        switch self {
        case .complete: "complete"
        case .revert: "revert"
        case .abandon: "abandon"
        case .discard: "discard"
        }
    }
}

extension RecoveryBlocker {
    /// The surface that shows this blocker.
    var placement: RecoveryBlockerScope {
        switch scope {
        case let .specification(specificationId): .specification(specificationId)
        case let .project(projectId): .project(projectId)
        case let .discussion(conversationId): .discussion(conversationId)
        }
    }

    /// The source operation or creation an action resolves; nil for blockers that offer no action.
    var operationID: String? {
        switch kind {
        case let .sourceOperation(operationId, _, _), let .creation(operationId, _): operationId
        case .agentRun, .queueActivation: nil
        }
    }

    /// Stable across re-reads, so a shown confirmation and its in-flight action stay attached to their blocker.
    var identity: String {
        switch kind {
        case let .sourceOperation(operationId, _, _), let .creation(operationId, _): operationId
        case let .agentRun(runId): "run-\(runId)"
        case .queueActivation:
            switch scope {
            case let .specification(specificationId): "queue-\(specificationId)"
            case let .project(projectId): "queue-\(projectId)"
            case let .discussion(conversationId): "queue-\(conversationId)"
            }
        }
    }

    /// True for blockers with no action of their own, whose remedy lives in Activity.
    var pointsToActivity: Bool {
        switch kind {
        case .agentRun, .queueActivation: true
        case .sourceOperation, .creation: false
        }
    }

    var title: String {
        switch kind {
        case let .sourceOperation(_, _, recovery):
            switch recovery {
            case .partiallyApplied: "Source change partly applied"
            case .unobservable: "Source change needs a decision"
            }
        case .creation: "Specification creation failed"
        case .agentRun: "A Codex run could not be recovered"
        case .queueActivation: "The editing queue could not be restored"
        }
    }

    /// What happened, as the core diagnosed it, followed by what the person can do about it.
    var message: String {
        diagnostic.isEmpty ? guidance : "\(diagnostic)\n\(guidance)"
    }

    private var guidance: String {
        switch kind {
        case let .sourceOperation(_, _, recovery):
            switch recovery {
            case .partiallyApplied:
                "Some files of an accepted change were installed before it was interrupted. Complete the change, revert it, or keep the files as they are and release the specification."
            case .unobservable:
                "Peer Spec cannot tell which files were installed. You can keep every file as it is and release the specification."
            }
        case let .creation(_, destination):
            destination.isEmpty
                ? "A specification creation did not finish and its record could not be read. Discard it to clear this notice."
                : "Creating \"\(destination)\" did not finish. Discard the failed creation to clear this notice."
        case .agentRun:
            "Peer Spec tries to recover it again at the next launch. Open Activity to see the state of the request."
        case .queueActivation:
            "The queue stays paused. Open Activity to review it, then resume it when you are ready."
        }
    }

    func confirmationTitle(for action: RecoveryAction) -> String {
        switch action {
        case .complete: "Complete this source change?"
        case .revert: "Restore the original files?"
        case .abandon: "Keep the files and release the specification?"
        case .discard: "Discard this failed creation?"
        }
    }

    /// Says exactly what the action does on disk and what it leaves alone.
    func confirmation(for action: RecoveryAction) -> String {
        switch action {
        case .complete:
            "Peer Spec installs the remaining files of the accepted change so every file matches it. Files already installed stay as they are. If a file changed in a way that makes this unsafe, the action is refused and this notice stays with the reason."
        case .revert:
            "Peer Spec swaps the files this change already installed back to their original content and removes its temporary files. If a file changed in a way that makes this unsafe, the action is refused and this notice stays with the reason."
        case .abandon:
            "Peer Spec releases this operation without touching any file. Every file stays exactly as it is now, including files the interrupted change already replaced, so the specification can mix old and new content. The specification can then accept new changes. This cannot be undone."
        case .discard:
            switch kind {
            case let .creation(_, destination) where !destination.isEmpty:
                "Peer Spec removes the creation's private staging folder when it holds only the generated README.md. Any other file is kept exactly as found, including anything at \"\(destination)\". The failed creation then stops blocking this project, and you can create the specification again."
            default:
                "The creation's record could not be read, so Peer Spec keeps every file exactly as found and only releases the record. The failed creation then stops blocking this project."
            }
        }
    }
}
