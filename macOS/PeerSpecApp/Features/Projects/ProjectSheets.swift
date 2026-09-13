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
            Text("Add Project")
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
                }
            }
            .formStyle(.grouped)

            if let failure = model.addProjectFailure {
                Label(failure, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .accessibilityIdentifier("add-project-error")
            }

            HStack {
                Spacer()
                Button("Cancel", role: .cancel) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
                Button("Add") {
                    Task { await model.addProject() }
                }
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
            Text("Discovery Roots")
                .font(.title2.bold())
            if let draft = model.rootSettingsDraft {
                Text("Peer Spec searches these folders inside **\(draft.projectLabel)**. Existing catalog entries remain visible if a scan fails.")
                    .foregroundStyle(.secondary)

                List {
                    ForEach(draft.roots.indices, id: \.self) { index in
                        HStack {
                            TextField("Relative folder", text: rootBinding(index))
                                .accessibilityIdentifier("discovery-root-\(index)")
                            Button {
                                model.rootSettingsDraft?.roots.remove(at: index)
                            } label: {
                                Image(systemName: "minus.circle")
                            }
                            .buttonStyle(.plain)
                            .help("Remove Root")
                            .accessibilityLabel("Remove \(draft.roots[index])")
                        }
                    }
                    Button {
                        model.rootSettingsDraft?.roots.append("")
                    } label: {
                        Label("Add Root", systemImage: "plus")
                    }
                }
                .frame(minHeight: 180)
            }

            if let failure = model.rootSettingsFailure {
                Label(failure, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .accessibilityIdentifier("root-settings-error")
            }

            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Save") { Task { await model.saveRootSettings() } }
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
        return !roots.isEmpty && roots.allSatisfy {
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
            Text("New Specification")
                .font(.title2.bold())

            Form {
                Picker("Project", selection: creationBinding(\.projectID)) {
                    ForEach(model.catalog?.projects ?? [], id: \.id) { project in
                        Text(project.label).tag(project.id)
                    }
                }
                .onChange(of: model.creationDraft.projectID) { _, _ in
                    let roots = model.rootsForCreationProject()
                    if !roots.contains(model.creationDraft.root) {
                        model.updateCreationDraft { $0.root = roots.first ?? "" }
                    }
                }

                Picker("Discovery Root", selection: creationBinding(\.root)) {
                    ForEach(model.rootsForCreationProject(), id: \.self) { root in
                        Text(root).tag(root)
                    }
                }

                TextField("Title", text: creationBinding(\.title))
                    .focused($focusedField, equals: .title)
                    .accessibilityIdentifier("new-specification-title")

                TextField("Folder", text: creationBinding(\.folder))
                    .focused($focusedField, equals: .folder)
                    .accessibilityIdentifier("new-specification-folder")
            }
            .formStyle(.grouped)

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
                        Text("Enter a folder name to preview the exact destination before creating files.")
                            .foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityIdentifier("creation-destination-preview")

            if let failure = model.creationFailure {
                Label(failure, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .accessibilityIdentifier("new-specification-error")
            }

            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Create") { Task { await model.createSpecification() } }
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
