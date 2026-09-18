import AppKit

/// Presents the exact core-owned deletion scope before the workspace performs its token-checked mutation.
@MainActor
enum DiscussionDeletion {
    case discussion(DiscussionDeletionPreview)
    case draft(DraftDeletionPreview)
    case alreadyDeleted(Draft)

    func confirm() async -> Bool {
        switch self {
        case let .discussion(preview): return await Self.confirm(preview)
        case let .draft(preview): return await Self.confirm(preview)
        case let .alreadyDeleted(draft):
            let alert = NSAlert()
            alert.messageText = "Close deleted discussion?"
            alert.informativeText = "This \(Self.scopeLabel(draft.scope)) discussion has already been deleted. Close its remaining editors and discard any input still shown here? Source files stay unchanged."
            alert.alertStyle = .warning
            alert.addButton(withTitle: "Discard and close").hasDestructiveAction = true
            alert.addButton(withTitle: "Cancel")
            return await Self.response(for: alert) == .alertFirstButtonReturn
        }
    }

    private static func confirm(_ preview: DiscussionDeletionPreview) async -> Bool {
        let alert = NSAlert()
        alert.messageText = "Delete \(displayTitle(preview.title))?"
        alert.informativeText = "This \(scopeLabel(preview.scope)) discussion's \(preview.messageCount) messages and \(preview.draftCount) drafts will be deleted. "
            + "Source files stay unchanged. \(retainedHistory(preview))"
        alert.alertStyle = .warning
        alert.addButton(withTitle: "Delete").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        return await response(for: alert) == .alertFirstButtonReturn
    }

    private static func confirm(_ preview: DraftDeletionPreview) async -> Bool {
        let alert = NSAlert()
        alert.messageText = "Delete \(displayTitle(preview.title))?"
        alert.informativeText = "This unposted \(scopeLabel(preview.scope)) draft has no posted messages. Source files stay unchanged."
        alert.alertStyle = .warning
        alert.addButton(withTitle: "Delete").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        return await response(for: alert) == .alertFirstButtonReturn
    }

    private static func scopeLabel(_ scope: DiscussionScope) -> String {
        switch scope {
        case .global: "global"
        case .inline: "inline"
        }
    }

    private static func displayTitle(_ title: String) -> String {
        title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "untitled discussion" : "“\(title)”"
    }

    private static func retainedHistory(_ preview: DiscussionDeletionPreview) -> String {
        let parts = [
            preview.retainedRunCount > 0 ? "\(preview.retainedRunCount) agent runs" : nil,
            preview.retainedProposalCount > 0 ? "\(preview.retainedProposalCount) suggestions" : nil,
            preview.retainedSourceOperationCount > 0 ? "\(preview.retainedSourceOperationCount) source operations" : nil
        ].compactMap { $0 }
        return parts.isEmpty ? "" : "Retained history: \(parts.joined(separator: ", "))."
    }

    private static func response(for alert: NSAlert) async -> NSApplication.ModalResponse {
        guard let window = NSApp.keyWindow ?? NSApp.mainWindow else { return alert.runModal() }
        return await withCheckedContinuation { continuation in
            alert.beginSheetModal(for: window) { response in
                continuation.resume(returning: response)
            }
        }
    }
}
