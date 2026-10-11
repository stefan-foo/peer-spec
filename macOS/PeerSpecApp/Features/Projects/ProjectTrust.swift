import SwiftUI

extension WorkbenchViewModel {
    /// Persists an explicit trust choice, then refreshes badges and actions from the core catalog.
    /// Revocation affects admission of new work; existing agent work retains its lifecycle.
    func setProjectTrust(projectID: String, trust: ProjectTrust) async {
        guard let workbench, !updatingProjectTrustIDs.contains(projectID) else { return }
        updatingProjectTrustIDs.insert(projectID)
        defer { updatingProjectTrustIDs.remove(projectID) }
        do {
            _ = try await workbench.setProjectTrust(projectId: projectID, trust: trust)
            await reloadCatalog()
        } catch {
            alert = WorkbenchAlert(title: "Unable to change project trust",
                                   message: WorkbenchErrorPresentation.describe(error))
        }
    }
}
