import SwiftUI

/// Hosts the native project tree and active reader in one window.
struct WorkbenchView: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        NavigationSplitView {
            CatalogSidebar(model: model)
                .navigationSplitViewColumnWidth(min: 250, ideal: 310, max: 440)
        } detail: {
            if model.isChatVisible, let specification = model.selectedSpecification,
               let conversations = model.conversations {
                ConversationsView(workspace: conversations, specificationID: specification.id)
            } else {
                WorkbenchDetail(model: model)
            }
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
        .sheet(item: $model.renameProjectDraft) { _ in
            RenameProjectSheet(model: model)
        }
        .alert(item: $model.alert) { alert in
            Alert(
                title: Text(alert.title),
                message: Text(alert.message),
                dismissButton: .default(Text(alert.dismissTitle))
            )
        }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            Toggle("Chat", isOn: $model.isChatVisible)
                .disabled(model.selectedSpecification == nil)
                .help("Show saved chats for this specification")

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
                Label("Add Specification", systemImage: "doc.badge.plus")
            }
            .help("Add Specification")
            .disabled(!model.canStartCreation)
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
                         ? "Add a project or open a specification to begin."
                         : "The current scope has no matching projects or specifications.")
                } actions: {
                    if model.query.isEmpty {
                        Button("Add Project…") { model.showAddProject() }
                            .buttonStyle(.borderedProminent)
                    } else {
                        Button("Clear Search") { model.setSearchQuery("") }
                            .buttonStyle(.bordered)
                    }
                }
            } else {
                CatalogTreeView(model: model)
            }
        }
        .navigationTitle("Peer Spec")
    }
}
