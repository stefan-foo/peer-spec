import SwiftUI

/// Hosts the native project tree and active reader in one window.
struct WorkbenchView: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        VStack(spacing: 0) {
            WorkbenchFailureBanner(model: model)
            FreshStartArchiveBanner(model: model)
            if let refusal = model.storeRefusal {
                StoreRefusalView(model: model, refusal: refusal)
            } else {
                NavigationSplitView {
                    CatalogSidebar(model: model)
                        .navigationSplitViewColumnWidth(min: 250, ideal: 310, max: 440)
                } detail: {
                    WorkbenchDetail(model: model)
                        .toolbar { toolbar }
                }
            }
        }
        .textSelection(.enabled)
        .sheet(isPresented: $model.isShowingAddProject) {
            AddProjectSheet(model: model)
        }
        .sheet(isPresented: $model.isShowingArchive) {
            SpecificationArchive(model: model)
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
        .sheet(item: $model.renameSpecificationDraft) { _ in
            RenameSpecificationSheet(model: model)
        }
        .background { RepositoryPresentationHost(workspace: model.repositories) }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            WorkbenchTitle(model: model)
        }
        ToolbarItem(placement: .automatic) {
            Spacer()
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Button {
                model.isChatVisible.toggle()
            } label: {
                Label("Discussions", systemImage: "bubble.left.and.bubble.right")
            }
            .disabled(model.selectedSpecification == nil)
            .help(model.isChatVisible ? "Hide discussions (Escape)" : "Browse global and inline discussions")
            .accessibilityIdentifier("toggle-discussions")
            .accessibilityValue(model.isChatVisible ? "Shown" : "Hidden")
            .tint(model.isChatVisible ? .accentColor : nil)
            if let conversations = model.conversations {
                AgentNotificationBell(workspace: conversations) { await model.openNotification($0) }
            }
            if let specification = model.selectedSpecification, let settings = model.conversations?.agentSettings {
                EditingActivityButton(activity: settings.editingActivity(for: specification.id))
            }
            if let specification = model.selectedSpecification,
               specification.available,
               let document = model.selectedDocument {
                ExternalFileOpenButton(fileURL: URL(fileURLWithPath: specification.path, isDirectory: true)
                    .appendingPathComponent(document.relativePath), model: model,
                    useDefaultApplication: document.kind == .unsupported)
            }
            Picker("Presentation", selection: Binding(
                get: { model.readerMode },
                set: { value in model.setReaderMode(value) }
            )) {
                ForEach(ReaderMode.allCases) { mode in
                    Text(mode.rawValue).tag(mode)
                }
            }
            .pickerStyle(.segmented)
            .frame(width: 150)
            .disabled(model.documentSnapshot == nil || model.selectedDocument?.kind == .sourceText)
            .accessibilityIdentifier("reader-mode")
            ReaderZoomControls(model: model)
            Button {
                model.isOutlineVisible.toggle()
            } label: {
                Label("Outline", systemImage: "list.bullet.indent")
            }
            .help(model.isOutlineVisible ? "Hide outline" : "Show outline")
            .disabled(model.documentSnapshot?.outline.isEmpty != false)
            .accessibilityIdentifier("toggle-outline")
        }
    }
}

/// Presents the active repository and specification as a compact title-bar breadcrumb.
private struct WorkbenchTitle: View {
    @ObservedObject var model: WorkbenchViewModel

    private var specification: SpecificationRow? { model.selectedSpecification }
    private var document: DocumentEntry? { model.selectedDocument }

    private var repository: ProjectRow? {
        if let selected = model.selectedProject { return selected }
        guard let projectID = specification?.projectId else { return nil }
        return model.catalog?.projects.first { $0.id == projectID }
    }

    private var accessibilityTitle: String {
        ["Peer Spec", repository?.label, specification?.title, document?.title]
            .compactMap { $0 }
            .joined(separator: ", ")
    }

    var body: some View {
        HStack(spacing: 7) {
            Text("Peer Spec")
                .font(.headline)
                .fixedSize()

            if repository != nil || specification != nil || document != nil {
                Divider()
                    .frame(height: 14)
                    .padding(.horizontal, 2)
            }
            if let repository {
                Image(systemName: "folder")
                    .foregroundStyle(.tertiary)
                Text(repository.label)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .foregroundStyle(.secondary)
            }
            if let specification {
                BreadcrumbSeparator()
                Image(systemName: "doc")
                    .foregroundStyle(.tertiary)
                Text(specification.title)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .foregroundStyle(.secondary)
            }
            if let document {
                BreadcrumbSeparator()
                Image(systemName: "doc.text")
                    .foregroundStyle(.tertiary)
                Text(document.title)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .fontWeight(.medium)
                    .layoutPriority(1)
            }
        }
        .font(.subheadline)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityTitle)
        .accessibilityIdentifier("workbench-title")
        .help(accessibilityTitle)
    }
}

/// Separates levels in the title-bar location without adding decorative file-type icons.
private struct BreadcrumbSeparator: View {
    var body: some View {
        Image(systemName: "chevron.right")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(.tertiary)
            .accessibilityHidden(true)
    }
}

/// Displays the filtered catalog projection while retaining selection in the window model.
private struct CatalogSidebar: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        VStack(spacing: 0) {
            CatalogSidebarHeader(model: model)
            CatalogSearch(model: model)

            Group {
                if model.isLoadingCatalog && model.visibleCatalog == nil {
                    ProgressView("Loading projects…")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let failure = model.catalogFailure, model.visibleCatalog == nil {
                    ContentUnavailableView {
                        Label("Projects unavailable", systemImage: "exclamationmark.triangle")
                    } description: {
                        InlineNotice(message: failure)
                    } actions: {
                        Button("Try again") { Task { await model.start() } }
                    }
                } else if let catalog = model.visibleCatalog,
                          catalog.projects.isEmpty,
                          catalog.standaloneSpecs.isEmpty {
                    ContentUnavailableView {
                        Label(model.query.isEmpty ? "No Projects" : "No Matches", systemImage: "folder")
                    } description: {
                        Text(model.query.isEmpty
                             ? "Add a project or open a specification to begin."
                             : "No matching projects or specifications.")
                    } actions: {
                        if model.query.isEmpty {
                            Button("Add Project…") { model.showAddProject() }
                                .buttonStyle(.borderedProminent)
                        } else {
                            Button("Clear Search") { model.dismissCatalogSearch() }
                                .buttonStyle(.bordered)
                        }
                    }
                } else {
                    CatalogTreeView(model: model)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            if let project = model.repositoryProject {
                RepositorySidebarControl(workspace: model.repositories, project: project)
                    .id(project.id)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

/// Provides compact native actions for the catalog sidebar.
private struct CatalogSidebarHeader: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        HStack(spacing: 6) {
            Text("Projects")
                .font(.callout)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
            CatalogSearchButton(model: model)
            Menu {
                CatalogSortMenus(model: model)
                    .disabled(!model.preferencesLoaded || model.isSavingPreferences)
                Divider()
                Button("Specification Archive…") { model.isShowingArchive = true }
                    .accessibilityIdentifier("open-specification-archive")
                Divider()
                Button("Open Specification…") { model.chooseAndOpenSpecification() }
                    .accessibilityIdentifier("open-specification")
                Button("Add Specification…") { model.showCreation() }
                    .disabled(!model.canStartCreation)
                    .accessibilityIdentifier("new-specification")
                if let project = model.selectedProject {
                    Divider()
                    Button("Rename…") { model.showRenameProject(project) }
                    Button("Close Project") { Task { await model.removeProject(project) } }
                }
                if model.selectedProject != nil || model.selectedSpecification?.projectId != nil {
                    Divider()
                    Button("Refresh Project") { model.refreshSelectedProject() }
                        .accessibilityIdentifier("refresh-project")
                }
            } label: { Image(systemName: "ellipsis") }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .frame(width: 24, height: 24)
                .help("Project actions")
                .accessibilityLabel("Project actions")
                .accessibilityIdentifier("projects-actions")
            Button { model.showAddProject() } label: { Image(systemName: "plus") }
                .buttonStyle(.borderless)
                .frame(width: 24, height: 24)
                .help("Open Folder…")
                .accessibilityLabel("Open Folder")
                .accessibilityIdentifier("add-project")
        }
        .padding(.horizontal)
        .padding(.top, 10)
        .padding(.bottom, 4)
    }
}
