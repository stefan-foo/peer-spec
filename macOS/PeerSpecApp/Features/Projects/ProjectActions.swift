import SwiftUI

/// Reserves a visible native menu control beside the project name in sidebar rows.
struct ProjectActionsMenu: View {
    @ObservedObject var model: WorkbenchViewModel
    let project: ProjectRow

    var body: some View {
        Menu {
            ProjectRowActions(model: model, project: project)
        } label: {
            Image(systemName: "ellipsis")
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(.secondary)
                .frame(width: 28, height: 24)
                .contentShape(Rectangle())
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .frame(width: 28, height: 24)
        .help("Actions for \(project.label)")
        .accessibilityLabel("Actions for \(project.label)")
        .accessibilityIdentifier("project-actions-\(project.id)")
    }
}

/// Shares native actions between the visible project menu and its context menu.
struct ProjectRowActions: View {
    @ObservedObject var model: WorkbenchViewModel
    let project: ProjectRow

    var body: some View {
        Group {
            Button("Rename…") { model.showRenameProject(project) }
                .accessibilityIdentifier("rename-project-\(project.id)")
            Button("Close Project") { Task { await model.removeProject(project) } }
                .accessibilityIdentifier("remove-project-\(project.id)")
            Divider()
            Button("Add Specification…") { model.showCreation(for: project) }
                .disabled(project.roots.isEmpty)
            Button(project.roots.isEmpty ? "Configure Specification Locations…" : "Specification Locations…") {
                model.showRootSettings(for: project)
            }
            Button("Git branches and worktrees…", systemImage: "arrow.triangle.branch") { Task { await model.repositories.showBrowser(project: project) } }
            Button("Visible specifications…") { model.repositories.showVisibility(project: project) }
            Button("Refresh") { model.refreshProject(projectID: project.id) }
            Divider()
            Button(project.trust == .trusted ? "Stop trusting project" : "Trust project") {
                Task { await model.setProjectTrust(projectID: project.id,
                    trust: project.trust == .trusted ? .untrusted : .trusted) }
            }
            .disabled(model.updatingProjectTrustIDs.contains(project.id))
            .accessibilityIdentifier("project-trust-\(project.id)")
        }
        .disabled(model.removingProjectIDs.contains(project.id) || model.repositories.isWorking)
    }
}

/// Edits only the catalog label; the captured project version is rechecked by Rust.
struct RenameProjectSheet: View {
    @ObservedObject var model: WorkbenchViewModel
    @Environment(\.dismiss) private var dismiss
    @FocusState private var isNameFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Rename Project").font(.title2.bold())
            TextField("Name", text: Binding(
                get: { model.renameProjectDraft?.label ?? "" },
                set: { model.renameProjectDraft?.label = $0 }
            ))
            .textFieldStyle(.roundedBorder)
            .focused($isNameFocused)
            .disabled(model.isRenamingProject)
            .accessibilityIdentifier("rename-project-label")
            if let failure = model.renameProjectFailure {
                InlineNotice(message: failure)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(model.isRenamingProject)
                Button("Rename") { Task { await model.renameProject() } }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(model.isRenamingProject || model.renameProjectDraft?.label
                        .trimmingCharacters(in: .whitespacesAndNewlines).isEmpty != false)
                    .accessibilityIdentifier("rename-project-submit")
            }
        }
        .padding(20)
        .frame(width: 440)
        .interactiveDismissDisabled(model.isRenamingProject)
        .onAppear { isNameFocused = true }
    }
}

/// Edits a persistent display name through the main-actor workbench model.
struct RenameSpecificationSheet: View {
    @ObservedObject var model: WorkbenchViewModel
    @Environment(\.dismiss) private var dismiss
    @FocusState private var isNameFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Rename specification").font(.title2.bold())
            TextField("Name", text: Binding(
                get: { model.renameSpecificationDraft?.title ?? "" },
                set: { model.renameSpecificationDraft?.title = $0 }
            ))
            .textFieldStyle(.roundedBorder)
            .focused($isNameFocused)
            .disabled(model.isRenamingSpecification)
            .accessibilityIdentifier("rename-specification-label")
            if let failure = model.renameSpecificationFailure {
                InlineNotice(message: failure)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(model.isRenamingSpecification)
                Button("Rename") { Task { await model.renameSpecification() } }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(model.isRenamingSpecification || model.renameSpecificationDraft?.title
                        .trimmingCharacters(in: .whitespacesAndNewlines).isEmpty != false)
                    .accessibilityIdentifier("rename-specification-submit")
            }
        }
        .padding(20)
        .frame(width: 440)
        .interactiveDismissDisabled(model.isRenamingSpecification)
        .onAppear { isNameFocused = true }
    }
}
