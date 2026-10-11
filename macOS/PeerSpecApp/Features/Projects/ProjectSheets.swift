import SwiftUI

/// Collects the explicit project path and user-facing label before calling the core.
struct AddProjectSheet: View {
    @ObservedObject var model: WorkbenchViewModel
    @Environment(\.dismiss) private var dismiss
    @FocusState private var focusedField: Field?

    /// Names the form field that receives initial keyboard focus.
    private enum Field { case label, path }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Add project")
                .font(.title2.bold())

            Form {
                TextField("Name", text: $model.addProjectDraft.label)
                    .focused($focusedField, equals: .label)
                    .accessibilityIdentifier("add-project-label")
                HStack {
                    TextField("Folder", text: $model.addProjectDraft.path)
                        .focused($focusedField, equals: .path)
                        .accessibilityIdentifier("add-project-path")
                    Button("Choose…") { model.chooseProjectDirectory() }
                        .buttonStyle(.bordered)
                }
                Picker("Do you trust the files in this folder?", selection: $model.addProjectDraft.trust) {
                    Text("Keep untrusted").tag(ProjectTrust.untrusted)
                    Text("Trust project").tag(ProjectTrust.trusted)
                }
                .pickerStyle(.radioGroup)
                .accessibilityIdentifier("add-project-trust")
                InfoHelp("Project trust", details: "Untrusted projects remain readable. Trust allows agent work and Git fetch, branch switching and worktree creation. You can change trust from the project menu; stopping trust does not stop work already running.")
            }
            .formStyle(.grouped)

            if let failure = model.addProjectFailure {
                InlineNotice(message: failure)
                    .accessibilityIdentifier("add-project-error")
            }

            HStack {
                if model.isAddingProject {
                    ProgressView().controlSize(.small)
                    Text("Scanning project…").font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                // While the project scans, Cancel stops the scan and keeps the form; otherwise it closes the form.
                Button("Cancel", role: .cancel) {
                    if model.isAddingProject { model.cancelAddProject() } else { dismiss() }
                }
                .buttonStyle(.bordered)
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier("add-project-cancel")
                Button("Add") {
                    Task { await model.addProject() }
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(
                    model.isAddingProject
                        || model.addProjectDraft.path.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        || model.addProjectDraft.label.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                )
                .accessibilityIdentifier("add-project-submit")
            }
        }
        .padding(20)
        .frame(width: 520)
        .interactiveDismissDisabled(model.isAddingProject)
        .onAppear { focusedField = .label }
    }
}

/// Edits one project's discovery roots and submits them atomically to the Rust workbench.
struct RootSettingsSheet: View {
    @ObservedObject var model: WorkbenchViewModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("Specification locations")
                    .font(.title2.bold())
                InfoHelp("Complete a specification location", details: "Locations are relative to the project folder. Press Tab to complete a folder name, then Tab again to continue into it. For multiple matches, use the arrow keys and Return to choose, or Escape to dismiss. Shift-Tab moves to the previous control. Save applies your locations.")
            }
            if let draft = model.rootSettingsDraft {
                Text(draft.roots.isEmpty
                     ? "Automatic discovery is disabled for **\(draft.projectLabel)**. Add a relative location to enable it."
                     : "Peer Spec searches these locations inside **\(draft.projectLabel)**. Existing catalog entries remain visible if a scan fails.")
                    .foregroundStyle(.secondary)

                List {
                    ForEach(draft.roots.indices, id: \.self) { index in
                        HStack {
                            LocationCompletionField(text: rootBinding(index), identifier: "discovery-root-\(index)") { prefix in
                                guard let workbench = model.workbench else {
                                    throw WorkbenchError.unavailable("The workbench is unavailable.")
                                }
                                return try await workbench.completeProjectLocation(projectId: draft.projectID, prefix: prefix)
                            } onFailure: { error in
                                model.rootSettingsFailure = error.map(WorkbenchErrorPresentation.describe)
                            }
                            Button {
                                model.rootSettingsDraft?.roots.remove(at: index)
                            } label: {
                                Image(systemName: "minus.circle")
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .help("Remove location")
                            .accessibilityLabel("Remove \(draft.roots[index])")
                        }
                    }
                    Button {
                        model.rootSettingsDraft?.roots.append("")
                    } label: {
                        Label("Add location", systemImage: "plus")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
                .frame(minHeight: 180)
                .disabled(model.isSavingRoots)
            }

            if let failure = model.rootSettingsFailure {
                InlineNotice(message: failure)
                    .accessibilityIdentifier("root-settings-error")
            }

            HStack {
                if model.isSavingRoots {
                    ProgressView().controlSize(.small)
                    Text("Scanning locations…").font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                // While the locations are saved and scanned, Cancel stops the scan and keeps the draft.
                Button("Cancel", role: .cancel) {
                    if model.isSavingRoots { model.cancelSaveRootSettings() } else { dismiss() }
                }
                .buttonStyle(.bordered)
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier("root-settings-cancel")
                Button("Save") { Task { await model.saveRootSettings() } }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(model.isSavingRoots || !hasValidRoots)
                    .accessibilityIdentifier("save-discovery-roots")
            }
        }
        .padding(20)
        .frame(width: 540, height: 390)
        .interactiveDismissDisabled(model.isSavingRoots)
    }

    private var hasValidRoots: Bool {
        guard let roots = model.rootSettingsDraft?.roots else { return false }
        return roots.allSatisfy {
            !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
    }

    private func rootBinding(_ index: Int) -> Binding<String> {
        Binding(
            get: { model.rootSettingsDraft?.roots[index] ?? "" },
            set: { model.rootSettingsDraft?.roots[index] = $0 }
        )
    }
}

/// Displays the core-produced destination plan before granting one exclusive creation action.
struct NewSpecificationSheet: View {
    @ObservedObject var model: WorkbenchViewModel
    @Environment(\.dismiss) private var dismiss
    @FocusState private var focusedField: Field?

    /// Names the creation field that receives initial keyboard focus.
    private enum Field { case title, folder }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Add Specification")
                .font(.title2.bold())

            Form {
                Picker("Project", selection: creationBinding(\.projectID)) {
                    ForEach(model.catalog?.projects.filter { !$0.roots.isEmpty } ?? [], id: \.id) { project in
                        Text(project.label).tag(project.id)
                    }
                }
                .onChange(of: model.creationDraft.projectID) { _, _ in
                    let roots = model.rootsForCreationProject()
                    if !roots.contains(model.creationDraft.root) {
                        model.updateCreationDraft { $0.root = roots.first ?? "" }
                    }
                }

                Picker("Location", selection: creationBinding(\.root)) {
                    ForEach(model.rootsForCreationProject(), id: \.self) { root in
                        Text(root).tag(root)
                    }
                }

                TextField("Title", text: creationBinding(\.title))
                    .focused($focusedField, equals: .title)
                    .accessibilityIdentifier("new-specification-title")

                TextField("Name", text: creationBinding(\.folder))
                    .focused($focusedField, equals: .folder)
                    .accessibilityIdentifier("new-specification-folder")
            }
            .formStyle(.grouped)
            .disabled(model.isCreatingSpecification)

            GroupBox("Destination Preview") {
                VStack(alignment: .leading, spacing: 8) {
                    if model.isPreviewingCreation {
                        ProgressView("Checking destination…")
                    } else if let plan = model.creationPlan {
                        LabeledContent("Destination") {
                            Text(plan.destination)
                                .textSelection(.enabled)
                                .multilineTextAlignment(.trailing)
                        }
                        if !plan.parentsToCreate.isEmpty {
                            Text("Parent folders to create")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.secondary)
                            ForEach(plan.parentsToCreate, id: \.self) { path in
                                Label(path, systemImage: "folder.badge.plus")
                                    .font(.caption)
                                    .textSelection(.enabled)
                            }
                        }
                    } else {
                        Text("Enter a name to preview the exact destination before creating the specification.")
                            .foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityIdentifier("creation-destination-preview")

            if let failure = model.creationFailure {
                InlineNotice(message: failure)
                    .accessibilityIdentifier("new-specification-error")
            }
            if let recovery = model.recoveryBlockers {
                RecoveryBlockerList(recovery: recovery, scope: .project(model.creationDraft.projectID), padding: 0)
            }

            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .buttonStyle(.bordered)
                    .keyboardShortcut(.cancelAction)
                    .disabled(model.isCreatingSpecification)
                Button("Create") { Task { await model.createSpecification() } }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!model.canCreateSpecification)
                    .accessibilityIdentifier("new-specification-submit")
            }
        }
        .padding(20)
        .frame(width: 620, height: 570)
        .interactiveDismissDisabled(model.isCreatingSpecification)
        .onAppear { focusedField = .title }
    }

    private func creationBinding(_ keyPath: WritableKeyPath<CreationDraft, String>) -> Binding<String> {
        Binding(
            get: { model.creationDraft[keyPath: keyPath] },
            set: { value in model.updateCreationDraft { $0[keyPath: keyPath] = value } }
        )
    }
}
