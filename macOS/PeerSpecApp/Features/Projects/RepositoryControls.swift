import SwiftUI

/// Project-scoped Git entry point anchored in the sidebar, outside document navigation.
struct RepositorySidebarControl: View {
    @ObservedObject var workspace: RepositoryWorkspace
    let project: ProjectRow
    @State private var isHovered = false

    var body: some View {
        if let snapshot = workspace.snapshots[project.id] {
            control(title: snapshot.branch ?? snapshot.head.map { "Detached · " + String($0.prefix(7)) } ?? "No commits")
        } else if workspace.loadingIDs.contains(project.id) || workspace.failures[project.id] != nil {
            control(title: workspace.loadingIDs.contains(project.id) ? "Git…" : "Git unavailable")
        }
    }

    private func control(title: String) -> some View {
        VStack(spacing: 0) {
            Divider()
            Button { workspace.browserProjectID = project.id } label: {
                HStack(spacing: 8) {
                    RepositoryLocationIcon(linked: workspace.snapshots[project.id]?.isLinkedWorktree == true)
                        .frame(width: 16)
                    Text(title).lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 0)
                    if workspace.snapshots[project.id]?.hasChanges == true {
                        Circle().fill(.orange).frame(width: 5, height: 5).accessibilityLabel("Local changes")
                    }
                    Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold))
                }
                .font(.callout)
                .foregroundStyle(isHovered ? .primary : .secondary)
                .padding(.horizontal, 8).padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
                .background(isHovered ? Color.primary.opacity(0.06) : .clear, in: RoundedRectangle(cornerRadius: 5))
            }
            .buttonStyle(.plain)
            .onHover { isHovered = $0 }
            .help("Git branches and worktrees · \(project.label)\n\(workspace.snapshots[project.id]?.root ?? project.path)")
            .accessibilityLabel("Git branches and worktrees for \(project.label), \(title)")
            .accessibilityIdentifier("repository-control")
            .padding(.horizontal, 8).padding(.vertical, 4)
        }
    }

}

/// Native Git browser with selectable rows and persistent actions outside the scrolling list.
/// Selection and filtering are presentation-only; every checkout requires an explicit button action.
private struct RepositoryBrowserSheet: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var workspace: RepositoryWorkspace
    let project: ProjectRow
    let openBranch: (String) -> Void
    @State private var tab = RepositoryBrowserTab.branches
    @State private var query = ""
    @State private var selectedReference: String?
    @State private var selectedWorktree: String?
    @State private var isCreatingBranch = false
    @State private var newBranch = ""

    private var snapshot: RepositorySnapshot? { workspace.snapshots[project.id] }
    private var branches: [RepositoryBranch] {
        (snapshot?.branches ?? []).filter { query.isEmpty || $0.name.localizedStandardContains(query) }
    }
    private var selectedBranch: RepositoryBranch? {
        branches.first { $0.reference == selectedReference }
    }
    private var worktrees: [RepositoryWorktree] {
        (snapshot?.worktrees ?? []).filter {
            query.isEmpty || $0.path.localizedStandardContains(query) || $0.branch?.localizedStandardContains(query) == true
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Git", systemImage: "arrow.triangle.branch").font(.headline)
                Text(project.label).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                Spacer()
                InfoHelp("Working with Git worktrees", details: "Switch branch changes files in this worktree. New worktree creates a separate folder and keeps your current branch and local edits in place. Open worktree opens an existing folder as a project. Each worktree keeps its own specifications and discussions. Closing a project keeps its Git folder on disk.")
                Button { Task { await workspace.refresh(project: project) } } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .help("Refresh branches and worktrees").accessibilityLabel("Refresh branches and worktrees")
                .accessibilityIdentifier("refresh-repository")
                .disabled(workspace.isWorking || workspace.loadingIDs.contains(project.id))
            }
            if let snapshot {
                currentCheckout(snapshot)
                Picker("Repository view", selection: $tab) {
                    Text("Branches").tag(RepositoryBrowserTab.branches)
                    Text("Worktrees (\(snapshot.worktrees.count))").tag(RepositoryBrowserTab.worktrees)
                }.pickerStyle(.segmented).labelsHidden().accessibilityIdentifier("repository-view")
                TextField(tab == .branches ? "Find branch" : "Find worktree", text: $query)
                    .textFieldStyle(.roundedBorder).accessibilityIdentifier("repository-search")
                if tab == .branches { branchList(snapshot) } else { worktreeList(snapshot) }
            } else if workspace.loadingIDs.contains(project.id) {
                ProgressView("Reading repository…")
            }
            if let failure = workspace.failures[project.id] {
                ScrollView {
                    InlineNotice(message: failure)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }.frame(maxHeight: 70).accessibilityIdentifier("repository-error")
            }
            Divider()
            HStack {
                Button("Fetch branches", systemImage: "arrow.down") { Task { await workspace.fetchBranches(project: project) } }
                    .disabled(workspace.isWorking).accessibilityIdentifier("fetch-repository-branches")
                Spacer()
                if workspace.loadingIDs.contains(project.id) || workspace.isWorking {
                    if let progress = workspace.operationProgress {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(progress.phase).font(.caption).lineLimit(1)
                            if let total = progress.total, total > 0 {
                                ProgressView(value: Double(progress.completed), total: Double(total))
                            } else { ProgressView().controlSize(.small) }
                        }.frame(maxWidth: 220)
                        .accessibilityIdentifier("repository-operation-progress")
                    } else {
                        ProgressView().controlSize(.small)
                        Text(workspace.isWorking ? "Updating Git…" : "Refreshing…").font(.caption).foregroundStyle(.secondary)
                    }
                }
                if workspace.runningOperationID != nil {
                    Button("Cancel") { workspace.cancelRunningOperation() }
                        .keyboardShortcut(.cancelAction)
                        .help("Stop the running Git command")
                        .accessibilityIdentifier("cancel-repository-operation")
                }
                Button("Done") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(workspace.isWorking)
                    .accessibilityIdentifier("close-git-browser")
            }
        }
        .buttonStyle(.bordered).controlSize(.regular)
        .padding(20).frame(width: 600)
        .task {
            await workspace.refresh(project: project)
            selectedReference = snapshot?.branches.first { !$0.remote && $0.name == snapshot?.branch }?.reference
            selectedWorktree = snapshot?.root
        }
        .onChange(of: tab) { _, _ in query = ""; isCreatingBranch = false }
        .alert("Delete worktree?", isPresented: Binding(
            get: { workspace.deletionDraft != nil },
            set: { if !$0 { workspace.deletionDraft = nil } }
        ), presenting: workspace.deletionDraft) { draft in
            Button("Cancel", role: .cancel) { workspace.deletionDraft = nil }
            Button("Delete worktree", role: .destructive) {
                Task { await workspace.deleteWorktree(draft) }
            }
        } message: { draft in
            Text("Permanently remove this worktree folder?\n\n\(draft.target.root)\n\nIts Git branch and Peer Spec discussion history will be kept. The project will close.")
        }
    }

    private func currentCheckout(_ snapshot: RepositorySnapshot) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack {
                Text("Current branch").font(.caption).foregroundStyle(.secondary)
                Spacer()
                Label(snapshot.hasChanges ? "Local changes" : "Clean", systemImage: snapshot.hasChanges ? "circle.fill" : "checkmark.circle")
                    .font(.caption).foregroundStyle(snapshot.hasChanges ? Color.orange : Color.secondary)
            }
            Text(snapshot.branch ?? snapshot.head.map { "Detached at " + String($0.prefix(7)) } ?? "No commits")
                .font(.body.weight(.medium)).lineLimit(1).truncationMode(.middle)
                .help(snapshot.branch ?? "Detached HEAD")
            Text(snapshot.root).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).help(snapshot.root)
        }
        .padding(10).frame(maxWidth: .infinity, alignment: .leading)
        .background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 8))
    }

    private func branchList(_ snapshot: RepositorySnapshot) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            List(selection: $selectedReference) {
                branchSection("Local branches", remote: false, snapshot: snapshot)
                branchSection("Remote branches", remote: true, snapshot: snapshot)
            }
            .listStyle(.inset).frame(height: isCreatingBranch ? 150 : 190)
            .overlay { if branches.isEmpty { Text(query.isEmpty ? "No branches yet" : "No matching branches").foregroundStyle(.secondary) } }
            .accessibilityIdentifier("repository-branches")
            HStack {
                if let branch = selectedBranch {
                    Text(branch.name).font(.callout.weight(.medium)).lineLimit(1).truncationMode(.middle).help(branch.name)
                } else {
                    Text("Select a branch").foregroundStyle(.secondary)
                }
                Spacer()
                if selectedBranch?.worktreePath != nil {
                    Button("Open worktree…") {
                        guard let branch = selectedBranch else { return }
                        openBranch(branch.reference)
                    }.disabled(workspace.isWorking).accessibilityIdentifier("open-selected-worktree")
                } else {
                    Button("Switch branch") {
                        guard let branch = selectedBranch else { return }
                        Task { await workspace.switchBranch(project: project, reference: branch.reference) }
                    }
                    .disabled(workspace.isWorking || selectedBranch == nil)
                    .help("Switch files in the current worktree to the selected branch")
                    .accessibilityIdentifier("switch-selected-branch")
                }
                Button("New worktree…") { newWorktree(reference: selectedBranch?.reference) }
                    .buttonStyle(.borderedProminent)
                    .disabled(workspace.isWorking || selectedBranch == nil)
                    .accessibilityIdentifier("new-worktree")
            }
            if let current = snapshot.branches.first(where: { !$0.remote && $0.name == snapshot.branch }) {
                DisclosureGroup("New branch in current worktree", isExpanded: $isCreatingBranch) {
                    HStack {
                        TextField("New branch name", text: $newBranch).textFieldStyle(.roundedBorder)
                            .accessibilityIdentifier("new-branch-name")
                        Button("Create and switch") {
                            Task {
                                await workspace.switchBranch(project: project, reference: current.reference, newBranch: newBranch)
                                if workspace.failures[project.id] == nil { newBranch = ""; isCreatingBranch = false }
                            }
                        }
                        .disabled(workspace.isWorking || newBranch.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }.padding(.top, 6)
                }
            }
        }
    }

    @ViewBuilder
    private func branchSection(_ title: String, remote: Bool, snapshot: RepositorySnapshot) -> some View {
        let matches = branches.filter { $0.remote == remote }
        if !matches.isEmpty {
            Section(title) {
                ForEach(matches, id: \.reference) { branch in
                    HStack(spacing: 8) {
                        Image(systemName: remote ? "network" : "arrow.triangle.branch").foregroundStyle(.secondary)
                        Text(branch.name).lineLimit(1).truncationMode(.middle).help(branch.name)
                        Spacer(minLength: 4)
                        if let path = branch.worktreePath {
                            Text(path == snapshot.root ? "Current" : "In worktree").font(.caption).foregroundStyle(.secondary)
                        }
                    }.padding(.vertical, 4).tag(branch.reference)
                }
            }
        }
    }

    private func worktreeList(_ snapshot: RepositorySnapshot) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            List(worktrees, id: \.path, selection: $selectedWorktree) { tree in
                HStack(spacing: 10) {
                    RepositoryLocationIcon(linked: tree.path != snapshot.worktrees.first?.path)
                        .foregroundStyle(.secondary)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(tree.branch ?? tree.head.map { "Detached at " + String($0.prefix(7)) } ?? "Bare repository")
                            .lineLimit(1).truncationMode(.middle)
                        Text(tree.path).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).help(tree.path)
                    }
                    Spacer(minLength: 6)
                    if tree.path == snapshot.root { Text("Current").font(.caption).foregroundStyle(.secondary) }
                    if tree.prunable { Text("Missing").font(.caption).foregroundStyle(.secondary) }
                    if tree.locked { Image(systemName: "lock").accessibilityLabel("Locked worktree") }
                }.padding(.vertical, 4).tag(tree.path)
            }
            .listStyle(.inset).frame(height: 190)
            .overlay { if worktrees.isEmpty { Text("No matching worktrees").foregroundStyle(.secondary) } }
            .accessibilityIdentifier("repository-worktrees")
            HStack {
                Button("Delete worktree…", role: .destructive) {
                    guard let path = selectedWorktree else { return }
                    Task { await workspace.showDeletion(project: project, path: path) }
                }
                .disabled(workspace.isWorking || deletionUnavailableReason(snapshot) != nil)
                .help(deletionUnavailableReason(snapshot) ?? "Delete the selected worktree folder; keep its branch and discussion history")
                .accessibilityIdentifier("delete-selected-worktree")
                Spacer()
                Button("Open worktree") {
                    guard let path = selectedWorktree else { return }
                    Task { await workspace.openWorktree(project: project, path: path) }
                }
                .disabled(workspace.isWorking || !worktrees.contains { $0.path == selectedWorktree && !$0.bare && !$0.prunable })
                .accessibilityIdentifier("open-selected-worktree")
                Button("New worktree…") {
                    newWorktree(reference: snapshot.branches.first { !$0.remote && $0.name == snapshot.branch }?.reference ?? snapshot.branches.first?.reference)
                }
                .buttonStyle(.borderedProminent).disabled(workspace.isWorking || snapshot.branches.isEmpty)
                .accessibilityIdentifier("new-worktree")
            }
        }
    }

    private func deletionUnavailableReason(_ snapshot: RepositorySnapshot) -> String? {
        guard let tree = worktrees.first(where: { $0.path == selectedWorktree }) else { return "Select a worktree" }
        if tree.path == snapshot.root { return "Open another worktree before deleting the current worktree" }
        if tree.path == snapshot.worktrees.first?.path || tree.bare { return "The main worktree cannot be deleted here" }
        if tree.locked { return "Unlock this worktree in Git before deleting it" }
        if tree.prunable { return "Use Git worktree prune to clean up missing worktrees" }
        return nil
    }

    private func newWorktree(reference: String?) {
        guard let reference else { return }
        openBranch(reference)
        workspace.checkoutDraft?.useExisting = false
    }
}

/// The two repository inventories share search and retain independent row selections.
private enum RepositoryBrowserTab { case branches, worktrees }

/// Explicit branch, committed-spec subset and worktree destination selection in one native sheet.
struct WorktreeCheckoutSheet: View {
    @ObservedObject var workspace: RepositoryWorkspace
    @Environment(\.dismiss) private var dismiss

    private var draft: WorktreeCheckoutDraft? { workspace.checkoutDraft }
    private var branch: RepositoryBranch? { draft?.snapshot.branches.first { $0.reference == draft?.reference } }
    private var existingPath: String? {
        guard draft?.useExisting == true, draft?.newBranch.isEmpty == true, draft?.detached == false else { return nil }
        return branch?.worktreePath
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Label(existingPath == nil ? "New Git worktree" : "Open Git worktree", systemImage: "arrow.triangle.branch").font(.title2.bold())
                Spacer()
                InfoHelp("Worktree checkout", details: "The preview lists committed specs on the chosen branch. Peer Spec creates the new worktree folder automatically in its data directory and leaves your current feature and local edits in place. Choose only the specs you want in the sidebar. If a branch is already checked out, open that worktree, create a new branch from it, or use an explicit detached copy.")
            }
            if let draft {
                WorktreeBranchPicker(branches: draft.snapshot.branches, reference: draft.reference) { value in
                    workspace.checkoutDraft?.reference = value
                    Task { await workspace.previewBranch() }
                }
                if branch?.worktreePath != nil {
                    Toggle("Use existing worktree", isOn: binding(\.useExisting, default: true))
                        .disabled(draft.detached || !draft.newBranch.isEmpty)
                        .accessibilityIdentifier("use-existing-worktree")
                }
                if let existingPath {
                    LabeledContent("Worktree") { Text(existingPath).lineLimit(2).truncationMode(.middle).textSelection(.enabled) }
                } else {
                    if branch?.worktreePath != nil && draft.newBranch.isEmpty && !draft.detached {
                        Label("This branch is already checked out. Enter a new branch name or choose Detached HEAD.", systemImage: "info.circle")
                            .font(.callout).fixedSize(horizontal: false, vertical: true)
                    }
                    HStack {
                        TextField("New branch name (optional)", text: binding(\.newBranch, default: ""))
                            .textFieldStyle(.roundedBorder).disabled(draft.detached)
                            .accessibilityIdentifier("worktree-new-branch")
                        Toggle("Detached HEAD", isOn: binding(\.detached, default: false))
                            .disabled(!draft.newBranch.isEmpty).accessibilityIdentifier("detached-worktree")
                    }
                }
                HStack {
                    Text("Visible specifications").font(.headline)
                    Spacer()
                    Toggle("All specifications", isOn: binding(\.showAll, default: false))
                        .accessibilityIdentifier("checkout-all-specifications")
                }
                if workspace.isLoadingPreview {
                    ProgressView("Reading specifications on branch…").frame(maxWidth: .infinity, minHeight: 170)
                } else if let preview = workspace.branchPreview {
                    List(preview.relativePaths, id: \.self) { path in
                        Toggle(isOn: Binding(get: { draft.showAll || workspace.checkoutDraft?.selectedPaths.contains(path) == true }, set: { value in
                            if value { workspace.checkoutDraft?.selectedPaths.insert(path) }
                            else { workspace.checkoutDraft?.selectedPaths.remove(path) }
                        })) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(URL(fileURLWithPath: path).lastPathComponent)
                                Text(path).font(.caption).foregroundStyle(.secondary)
                            }
                        }.disabled(draft.showAll).accessibilityIdentifier("checkout-spec-\(path)")
                    }.frame(height: 210)
                    if preview.relativePaths.isEmpty { Text("No committed specifications in the configured locations on this branch.").foregroundStyle(.secondary) }
                }
            }
            if let failure = workspace.checkoutFailure { InlineNotice(message: failure).accessibilityIdentifier("checkout-error") }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(existingPath == nil ? "Create worktree" : "Open worktree") { Task { await workspace.submitCheckout() } }
                    .buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
                    .disabled(workspace.isLoadingPreview || workspace.branchPreview == nil ||
                              (existingPath == nil && branch?.worktreePath != nil && draft?.newBranch.isEmpty == true && draft?.detached == false) ||
                              (draft?.showAll != true && draft?.selectedPaths.isEmpty != false))
                    .accessibilityIdentifier("checkout-worktree-submit")
            }
        }
        .padding(20).frame(width: 620).disabled(workspace.isWorking)
        .overlay(alignment: .bottomLeading) {
            if workspace.isWorking {
                HStack(spacing: 12) {
                    ProgressView("Opening worktree…")
                    if workspace.runningOperationID != nil {
                        Button("Cancel") { workspace.cancelRunningOperation() }
                            .keyboardShortcut(.cancelAction)
                            .help("Stop opening the worktree")
                            .accessibilityIdentifier("cancel-worktree-operation")
                    }
                }
                .padding(22)
            }
        }
        .interactiveDismissDisabled(workspace.isWorking)
    }

    private func binding<T>(_ keyPath: WritableKeyPath<WorktreeCheckoutDraft, T>, default defaultValue: T) -> Binding<T> {
        Binding(get: { workspace.checkoutDraft?[keyPath: keyPath] ?? defaultValue }, set: { workspace.checkoutDraft?[keyPath: keyPath] = $0 })
    }
}

/// Main-actor source-branch selection keeps filtering separate from committed-spec preview changes.
/// The bounded native popover preserves the checkout form and supports keyboard selection.
struct WorktreeBranchPicker: View {
    let branches: [RepositoryBranch]
    let reference: String
    let select: (String) -> Void
    @State private var isPresented = false
    @State private var query = ""
    @State private var highlightedReference: String?
    @FocusState private var isSearchFocused: Bool

    private var matches: [RepositoryBranch] {
        branches.filter { query.isEmpty || $0.name.localizedStandardContains(query) }
    }

    var body: some View {
        HStack {
            Text("Source branch")
            Button {
                query = ""
                highlightedReference = reference
                isPresented = true
            } label: {
                HStack {
                    Text(branches.first { $0.reference == reference }?.name ?? reference)
                        .lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 8)
                    Image(systemName: "chevron.up.chevron.down").font(.caption)
                }.frame(maxWidth: .infinity)
            }
            .accessibilityLabel("Source branch")
            .accessibilityValue(branches.first { $0.reference == reference }?.name ?? reference)
            .accessibilityIdentifier("checkout-branch")
            .popover(isPresented: $isPresented, arrowEdge: .bottom) {
                VStack(alignment: .leading, spacing: 10) {
                    TextField("Find branch", text: $query)
                        .textFieldStyle(.roundedBorder)
                        .accessibilityIdentifier("checkout-branch-search")
                        .focused($isSearchFocused)
                        .onSubmit { chooseHighlightedBranch() }
                        .onKeyPress(.downArrow) { moveHighlight(by: 1); return .handled }
                        .onKeyPress(.upArrow) { moveHighlight(by: -1); return .handled }
                    ScrollViewReader { proxy in
                        ScrollView {
                            LazyVStack(alignment: .leading, spacing: 2) {
                                branchSection("Local branches", remote: false)
                                branchSection("Remote branches", remote: true)
                            }.padding(4)
                        }
                        .onChange(of: highlightedReference) { _, value in
                            if let value { proxy.scrollTo(value) }
                        }
                    }
                    .frame(height: 240)
                    .onKeyPress(.return) { chooseHighlightedBranch(); return .handled }
                    .overlay {
                        if matches.isEmpty {
                            Text("No matching branches").foregroundStyle(.secondary)
                                .accessibilityIdentifier("checkout-branch-no-matches")
                        }
                    }
                    .accessibilityIdentifier("checkout-branch-results")
                }
                .padding(12).frame(width: 460)
                .onAppear { isSearchFocused = true }
                .onChange(of: query) { _, _ in
                    if !matches.contains(where: { $0.reference == highlightedReference }) {
                        highlightedReference = matches.first?.reference
                    }
                }
                .onExitCommand { isPresented = false }
            }
        }
    }

    @ViewBuilder
    private func branchSection(_ title: String, remote: Bool) -> some View {
        let branches = matches.filter { $0.remote == remote }
        if !branches.isEmpty {
            Text(title).font(.caption).foregroundStyle(.secondary).padding(.horizontal, 8).padding(.vertical, 6)
            ForEach(branches, id: \.reference) { branch in
                Button { chooseBranch(branch.reference) } label: {
                    HStack(spacing: 8) {
                        Image(systemName: remote ? "network" : "arrow.triangle.branch").foregroundStyle(.secondary)
                        Text(branch.name).lineLimit(1).truncationMode(.middle).help(branch.name)
                        Spacer(minLength: 4)
                        if branch.reference == reference {
                            Image(systemName: "checkmark").accessibilityLabel("Selected source branch")
                        }
                    }
                    .padding(.horizontal, 8).padding(.vertical, 6).contentShape(Rectangle())
                }
                .buttonStyle(.plain).id(branch.reference)
                .background(highlightedReference == branch.reference ? Color.accentColor.opacity(0.16) : .clear,
                            in: RoundedRectangle(cornerRadius: 5))
                .accessibilityLabel(branch.name)
                .accessibilityIdentifier("checkout-branch-\(branch.reference)")
            }
        }
    }

    private func moveHighlight(by offset: Int) {
        let branches = matches
        guard !branches.isEmpty else { return }
        guard let index = branches.firstIndex(where: { $0.reference == highlightedReference }) else {
            highlightedReference = branches.first?.reference
            return
        }
        let next = min(max(index + offset, 0), branches.count - 1)
        highlightedReference = branches[next].reference
    }

    private func chooseHighlightedBranch() {
        guard let highlightedReference, matches.contains(where: { $0.reference == highlightedReference }) else { return }
        chooseBranch(highlightedReference)
    }

    private func chooseBranch(_ value: String) {
        isPresented = false
        if value != reference { select(value) }
    }
}

/// Selects a separate subset for each worktree, retaining absent paths through later branch merges.
struct SpecificationVisibilitySheet: View {
    @ObservedObject var workspace: RepositoryWorkspace
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("Visible specifications").font(.title2.bold())
                Spacer()
                InfoHelp("Specification visibility", details: "Choose which specs appear under this worktree in the sidebar. Hidden specs keep their source, drafts and history. Your choices use relative paths and remain saved when branches change. Use All specifications to include newly discovered specs too.")
            }
            if let draft = workspace.visibilityDraft {
                Text(draft.project.path).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                Toggle("All specifications", isOn: Binding(get: { workspace.visibilityDraft?.showAll ?? true }, set: { workspace.visibilityDraft?.showAll = $0 }))
                    .accessibilityIdentifier("visibility-all-specifications")
                let paths = Set(draft.project.specifications.map(\.relativePath)).union(draft.selectedPaths).sorted()
                List(paths, id: \.self) { path in
                    Toggle(isOn: Binding(get: { draft.showAll || workspace.visibilityDraft?.selectedPaths.contains(path) == true }, set: { value in
                        if value { workspace.visibilityDraft?.selectedPaths.insert(path) }
                        else { workspace.visibilityDraft?.selectedPaths.remove(path) }
                    })) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(draft.project.specifications.first { $0.relativePath == path }?.title ?? path)
                            Text(path).font(.caption).foregroundStyle(.secondary)
                        }
                    }.disabled(draft.showAll).accessibilityIdentifier("visible-spec-\(path)")
                }.frame(height: 240)
            }
            if let failure = workspace.visibilityFailure { InlineNotice(message: failure) }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Save") { Task { await workspace.saveVisibility() } }
                    .keyboardShortcut(.defaultAction).buttonStyle(.borderedProminent)
                    .accessibilityIdentifier("save-visible-specifications")
            }
        }.padding(20).frame(width: 560).disabled(workspace.isWorking).interactiveDismissDisabled(workspace.isWorking)
    }
}

/// A cached checkout badge distinguishes identically named specifications in separate project rows.
struct ProjectWorktreeBadge: View {
    @ObservedObject var workspace: RepositoryWorkspace
    let projectID: String
    var body: some View {
        if let snapshot = workspace.snapshots[projectID] {
            let checkout = snapshot.branch ?? snapshot.head.map { "Detached at " + String($0.prefix(7)) } ?? "No commits"
            let location = snapshot.isLinkedWorktree ? "Linked worktree" : "Main worktree"
            RepositoryLocationIcon(linked: snapshot.isLinkedWorktree)
                .rotationEffect(.degrees(90))
                .font(.caption2).foregroundStyle(.secondary)
                .frame(width: 20, height: 20).contentShape(Rectangle())
                .help("\(location) · \(checkout)\n\(snapshot.root)")
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(location), \(checkout), \(snapshot.root)")
                .accessibilityAddTraits(.isImage)
                .accessibilityIdentifier("worktree-location-\(projectID)")
        }
    }
}

/// Native vector location marker: diverging arrows identify linked worktrees without requiring
/// a particular SF Symbols release. The surrounding control supplies the accessible description.
private struct RepositoryLocationIcon: View {
    let linked: Bool
    var body: some View {
        if linked {
            LinkedWorktreeArrows()
                .stroke(style: StrokeStyle(lineWidth: 1.2, lineCap: .round, lineJoin: .round))
                .frame(width: 12, height: 12)
        } else {
            Image(systemName: "arrow.triangle.branch")
        }
    }
}

/// Scales the reference icon's two rightward arrows to native control bounds.
private struct LinkedWorktreeArrows: Shape {
    func path(in rect: CGRect) -> Path {
        func point(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: rect.minX + rect.width * x, y: rect.minY + rect.height * y)
        }
        return Path { path in
            path.move(to: point(0.12, 0.5))
            path.addLine(to: point(0.86, 0.08))
            path.move(to: point(0.48, 0.08))
            path.addLine(to: point(0.86, 0.08))
            path.addLine(to: point(0.86, 0.42))
            path.move(to: point(0.12, 0.5))
            path.addLine(to: point(0.86, 0.92))
            path.move(to: point(0.48, 0.92))
            path.addLine(to: point(0.86, 0.92))
            path.addLine(to: point(0.86, 0.58))
        }
    }
}

/// Presents Git browsing, checkout and visibility as one native sheet, avoiding competing sheets.
/// The sheet stays attached to the main window even when its sidebar entry is hidden.
struct RepositoryPresentationHost: View {
    @ObservedObject var workspace: RepositoryWorkspace
    private var isPresented: Binding<Bool> {
        Binding(get: {
            workspace.browserProjectID != nil || workspace.checkoutDraft != nil || workspace.visibilityDraft != nil
        }, set: { visible in
            if !visible {
                workspace.browserProjectID = nil
                workspace.checkoutDraft = nil
                workspace.visibilityDraft = nil
            }
        })
    }

    var body: some View {
        Color.clear.frame(width: 0, height: 0)
            .sheet(isPresented: isPresented) {
                RepositorySheetContent(workspace: workspace)
                    .interactiveDismissDisabled(workspace.isWorking)
            }
    }
}

/// Observes transitions inside the same sheet so opening a worktree never depends on dismissal timing.
private struct RepositorySheetContent: View {
    @ObservedObject var workspace: RepositoryWorkspace
    var body: some View {
        if workspace.visibilityDraft != nil {
            SpecificationVisibilitySheet(workspace: workspace)
        } else if workspace.checkoutDraft != nil {
            WorktreeCheckoutSheet(workspace: workspace)
        } else if let project = workspace.model?.catalog?.projects.first(where: { $0.id == workspace.browserProjectID }) {
            RepositoryBrowserSheet(workspace: workspace, project: project) { reference in
                workspace.showCheckout(project: project, reference: reference)
            }
        }
    }
}

extension RepositorySnapshot {
    /// Git's porcelain list places the main (possibly bare) repository before its linked worktrees.
    var isLinkedWorktree: Bool { worktrees.first.map { $0.path != root } ?? false }
}
