import Foundation

extension WorkbenchViewModel {
    /// Navigates only after a person chooses a durable inbox row. Project threads remain explicit
    /// unsupported states at the current native boundary rather than acquiring a false owner.
    @MainActor
    func openInboxDiscussion(_ row: InboxDiscussion) async {
        guard let conversations else { return }
        guard row.specificationId != nil else {
            if let projectID = row.projectId { select(.project(projectID)) }
            alert = WorkbenchAlert(title: "Project discussion", message: "Open this project discussion in the desktop app. Native project discussion editing is not available yet.")
            return
        }
        do { try await conversations.showEditingOrigin(conversationID: row.conversationId) }
        catch { alert = WorkbenchAlert(title: "Discussion unavailable", error: error) }
    }
}
