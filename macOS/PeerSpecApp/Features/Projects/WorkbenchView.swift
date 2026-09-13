import SwiftUI

/// Hosts the native project tree, document list and active reader in one window.
struct WorkbenchView: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        NavigationSplitView {
            CatalogSidebar(model: model)
                .navigationSplitViewColumnWidth(min: 230, ideal: 290, max: 420)
        } content: {
            DocumentColumn(model: model)
                .navigationSplitViewColumnWidth(min: 220, ideal: 280, max: 420)
        } detail: {
            ReaderDetail(model: model)
        }
        .toolbar { toolbar }
        .sheet(isPresented: $model.isShowingAddProject) {
            AddProjectSheet(model: model)
        }
        .sheet(item: $model.rootSettingsDraft) { _ in
            RootSettingsSheet(model: model)
        }
        .sheet(isPresented: $model.isShowingCreation) {
            NewSpecificationSheet(model: model)
        }
        .alert(item: $model.alert) { alert in
            Alert(
                title: Text(alert.title),
                message: Text(alert.message),
                dismissButton: .default(Text("OK"))
            )
        }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            Button {
                model.showAddProject()
            } label: {
                Label("Add Project", systemImage: "folder.badge.plus")
            }
            .help("Add Project")
            .accessibilityIdentifier("add-project")

            Button {
                model.chooseAndOpenSpecification()
            } label: {
                Label("Open Specification", systemImage: "folder")
            }
            .help("Open Specification")
            .accessibilityIdentifier("open-specification")

            Button {
                model.showCreation()
            } label: {
                Label("New Specification", systemImage: "doc.badge.plus")
            }
            .help("New Specification")
            .disabled(model.catalog?.projects.isEmpty != false)
            .accessibilityIdentifier("new-specification")

            Button {
                model.refreshSelectedProject()
            } label: {
                Label("Refresh Project", systemImage: "arrow.clockwise")
            }
            .help("Refresh Project")
            .disabled(model.selectedProject == nil && model.selectedSpecification?.projectId == nil)
            .accessibilityIdentifier("refresh-project")
        }
    }
}

/// Displays the filtered catalog projection while retaining selection in the window model.
private struct CatalogSidebar: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        VStack(spacing: 0) {
            Picker("Search Scope", selection: Binding(
                get: { model.searchScope },
                set: { value in model.setSearchScope(value) }
            )) {
                ForEach(CatalogSearchScope.allCases) { scope in
                    Text(scope.rawValue).tag(scope)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .padding([.horizontal, .top])
            .accessibilityIdentifier("catalog-search-scope")

            TextField("Filter projects and specs", text: Binding(
                get: { model.query },
                set: { value in model.setSearchQuery(value) }
            ))
            .textFieldStyle(.roundedBorder)
            .padding(.horizontal)
            .padding(.vertical, 10)
            .accessibilityIdentifier("catalog-search")

            if model.isLoadingCatalog && model.visibleCatalog == nil {
                ProgressView("Loading projects…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let failure = model.catalogFailure, model.visibleCatalog == nil {
                ContentUnavailableView {
                    Label("Projects Unavailable", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(failure)
                } actions: {
                    Button("Try Again") { Task { await model.start() } }
                }
            } else if let catalog = model.visibleCatalog,
                      catalog.projects.isEmpty,
                      catalog.standaloneSpecs.isEmpty {
                ContentUnavailableView {
                    Label(model.query.isEmpty ? "No Projects" : "No Matches", systemImage: "folder")
                } description: {
                    Text(model.query.isEmpty
                         ? "Add a project or open a specification folder to begin."
                         : "The current scope has no matching projects or specifications.")
                } actions: {
                    if model.query.isEmpty {
                        Button("Add Project…") { model.showAddProject() }
                    }
                }
            } else {
                List(selection: Binding(
                    get: { model.selection },
                    set: { value in model.select(value) }
                )) {
                    if let catalog = model.visibleCatalog {
                        Section("Projects") {
                            ForEach(catalog.projects, id: \.id) { project in
                                ProjectTreeRow(model: model, project: project)
                            }
                        }
                        if !catalog.standaloneSpecs.isEmpty {
                            Section("Opened Specifications") {
                                ForEach(catalog.standaloneSpecs, id: \.id) { specification in
                                    SpecificationLabel(specification: specification)
                                        .tag(CatalogSelection.specification(specification.id))
                                }
                            }
                        }
                    }
                }
                .accessibilityIdentifier("catalog-tree")
            }
        }
        .navigationTitle("Peer Spec")
    }
}

/// Renders one expandable project and its specification children.
private struct ProjectTreeRow: View {
    @ObservedObject var model: WorkbenchViewModel
    let project: ProjectRow

    private var isExpanded: Binding<Bool> {
        Binding(
            get: { !model.query.isEmpty || model.expandedProjectIDs.contains(project.id) },
            set: { expanded in
                guard model.query.isEmpty else { return }
                if expanded {
                    model.expandedProjectIDs.insert(project.id)
                } else {
                    model.expandedProjectIDs.remove(project.id)
                }
            }
        )
    }

    var body: some View {
        DisclosureGroup(isExpanded: isExpanded) {
            ForEach(project.specifications, id: \.id) { specification in
                SpecificationLabel(specification: specification)
                    .tag(CatalogSelection.specification(specification.id))
            }
            ForEach(Array(project.warnings.enumerated()), id: \.offset) { _, warning in
                Label(warning, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .help(warning)
            }
        } label: {
            Label(project.label, systemImage: "folder")
                .contextMenu {
                    Button("New Specification…") { model.showCreation(for: project) }
                    Button("Discovery Roots…") { model.showRootSettings(for: project) }
                    Divider()
                    Button("Refresh") { model.select(.project(project.id)); model.refreshSelectedProject() }
                }
        }
        .tag(CatalogSelection.project(project.id))
    }
}

/// Distinguishes available and retained-unavailable specification rows.
private struct SpecificationLabel: View {
    let specification: SpecificationRow

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 1) {
                Text(specification.title)
                if !specification.relativePath.isEmpty {
                    Text(specification.relativePath)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
        } icon: {
            Image(systemName: specification.available ? "doc.text" : "doc.badge.ellipsis")
                .foregroundStyle(specification.available ? .primary : .secondary)
        }
        .help(specification.available ? specification.path : "Unavailable: \(specification.path)")
        .accessibilityLabel(specification.available
                            ? specification.title
                            : "\(specification.title), unavailable")
    }
}
