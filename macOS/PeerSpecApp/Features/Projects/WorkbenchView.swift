import SwiftUI

/// Hosts the native project tree and active reader in one window.
struct WorkbenchView: View {
    @ObservedObject var model: WorkbenchViewModel
    @State private var usesCompactToolbar = false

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
        .background {
            GeometryReader { geometry in
                Color.clear
                    .onAppear { usesCompactToolbar = geometry.size.width < 1100 }
                    .onChange(of: geometry.size.width) { _, width in usesCompactToolbar = width < 1100 }
            }
        }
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
            WorkbenchTitle(model: model, maximumWidth: usesCompactToolbar ? 80 : 160)
        }
        ToolbarItem(placement: .automatic) {
            Spacer()
        }
        ToolbarItem(placement: .primaryAction) {
            if model.selectedSpecification != nil { DocumentSwitcher(model: model, isCompact: usesCompactToolbar) }
        }
        ToolbarItem(placement: .primaryAction) {
            if model.selectedSpecification != nil {
                Button { model.isChatVisible.toggle() } label: {
                    Label("Discussions", systemImage: "bubble.left.and.bubble.right")
                }
                .help(model.isChatVisible ? "Show document (⇧⌘D)" : "Show discussions (⇧⌘D)")
                .accessibilityIdentifier("toggle-discussions")
                .accessibilityValue(model.isChatVisible ? "Shown" : "Hidden")
                .tint(model.isChatVisible ? .accentColor : nil)
            }
        }
        ToolbarItem(placement: .primaryAction) {
            if let inbox = model.discussionInbox { NativeAgentStatus(inbox: inbox, model: model) }
        }
        ToolbarItem(placement: .primaryAction) {
            if model.selectedDocument != nil, !model.isChatVisible { ReaderViewMenu(model: model) }
        }
        ToolbarItem(placement: .primaryAction) {
            if model.selectedDocument != nil, !model.isChatVisible {
                DocumentInventoryWarnings(warnings: model.documentInventoryWarnings)
            }
        }
    }
}

/// Names the selected specification while document navigation has its own native control.
private struct WorkbenchTitle: View {
    @ObservedObject var model: WorkbenchViewModel
    let maximumWidth: CGFloat
    var body: some View {
        Text(model.selectedSpecification?.title ?? model.selectedProject?.label ?? "Peer Spec")
            .font(.headline).lineLimit(1).truncationMode(.middle)
            .frame(minWidth: 40, idealWidth: maximumWidth, maxWidth: maximumWidth, alignment: .leading)
            .help(model.selectedSpecification?.path ?? model.selectedProject?.path ?? "Peer Spec")
            .accessibilityIdentifier("workbench-title")
    }
}

/// Displays the filtered catalog projection while retaining selection in the window model.
private struct CatalogSidebar: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        VStack(spacing: 0) {
            Button { model.select(nil) } label: {
                HStack {
                    Label("Home", systemImage: "house")
                    Spacer()
                    if let inbox = model.discussionInbox { HomeWaitingCount(inbox: inbox) }
                }.padding(.horizontal, 16).padding(.vertical, 10)
            }.buttonStyle(.plain).help("Waiting for you")
                .background(model.selection == nil ? Color.accentColor.opacity(0.12) : Color.clear)
                .accessibilityAddTraits(model.selection == nil ? .isSelected : [])
                .accessibilityIdentifier("catalog-home")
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

/// Observes the inbox separately from the window model so live counts update without navigation.
private struct HomeWaitingCount: View {
    @ObservedObject var inbox: DiscussionInbox
    var body: some View {
        if inbox.waitingCount > 0 { Text(String(inbox.waitingCount)).font(.caption).foregroundStyle(.secondary) }
    }
}
