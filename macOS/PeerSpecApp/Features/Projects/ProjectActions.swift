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
            Button("Remove from Opened Projects") { Task { await model.removeProject(project) } }
                .accessibilityIdentifier("remove-project-\(project.id)")
            Divider()
            Button("Add Specification…") { model.showCreation(for: project) }
                .disabled(project.roots.isEmpty)
            Button(project.roots.isEmpty ? "Configure Specification Locations…" : "Specification Locations…") {
                model.showRootSettings(for: project)
            }
            Button("Refresh") { model.select(.project(project.id)); model.refreshSelectedProject() }
        }
        .disabled(model.removingProjectIDs.contains(project.id))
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
                Label(failure, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red).textSelection(.enabled)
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
