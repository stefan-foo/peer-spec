use super::*;
use std::path::PathBuf;

/// Disposable real repository; fixtures never modify the developer's checkout or global Git config.
struct Fixture {
    base: PathBuf,
    repo: PathBuf,
    /// Absent only while `restart` releases the data directory.
    app: Option<Workbench>,
    project_id: String,
}
impl Fixture {
    fn deletion_preview(&self, path: &Path) -> Result<RepositorySnapshot, WorkbenchError> {
        self.app().preview_repository_worktree_deletion(
            &self.project_id,
            path.to_str().unwrap(),
            &Cancellation::new(),
        )
    }
    fn delete(&self, target: &RepositorySnapshot) -> Result<CatalogSnapshot, WorkbenchError> {
        self.app().delete_repository_worktree(
            &self.project_id,
            self.generation(),
            &self.snapshot().revision,
            &target.root,
            &target.revision,
            &Cancellation::new(),
        )
    }
    fn new() -> Self {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-git-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let base = crate::platform::canonicalize(&base).unwrap();
        let repo = base.join("repository with spaces");
        std::fs::create_dir_all(repo.join(".specs/shared")).unwrap();
        std::fs::write(
            repo.join(".specs/shared/README.md"),
            "# Main specification\n",
        )
        .unwrap();
        git(&repo, &["init", "--initial-branch=main"]);
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "Main"]);
        git(&repo, &["switch", "-c", "feature/review"]);
        std::fs::write(
            repo.join(".specs/shared/README.md"),
            "# Feature specification\n",
        )
        .unwrap();
        std::fs::create_dir_all(repo.join(".specs/feature-only")).unwrap();
        std::fs::write(
            repo.join(".specs/feature-only/README.md"),
            "# Feature only\n",
        )
        .unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "Feature"]);
        git(&repo, &["switch", "main"]);
        let app = Workbench::new(base.join("state").to_str().unwrap()).unwrap();
        let project_id = app
            .add_project(
                repo.to_str().unwrap(),
                "Repository",
                crate::ProjectTrust::Trusted,
            )
            .unwrap()
            .project_id;
        Self {
            base,
            repo,
            app: Some(app),
            project_id,
        }
    }
    fn app(&self) -> &Workbench {
        self.app.as_ref().expect("the fixture holds a workbench")
    }
    /// Releases the data directory before reopening it, as a process restart does; a directory
    /// admits one workbench at a time.
    fn restart(&mut self) {
        self.app = None;
        self.app = Some(Workbench::new(self.base.join("state").to_str().unwrap()).unwrap());
    }
    fn snapshot(&self) -> RepositorySnapshot {
        self.app()
            .repository_snapshot(&self.project_id, &Cancellation::new())
            .unwrap()
            .unwrap()
    }
    fn generation(&self) -> u64 {
        self.app()
            .list_catalog()
            .unwrap()
            .projects
            .iter()
            .find(|p| p.id == self.project_id)
            .unwrap()
            .catalog_generation
    }
    fn create(
        &self,
        reference: &str,
        path: &Path,
        new_branch: Option<&str>,
        detached: bool,
    ) -> Result<AddProjectResult, WorkbenchError> {
        self.app().create_repository_worktree(
            &self.project_id,
            self.generation(),
            &self.snapshot().revision,
            reference,
            &self
                .app()
                .repository_branch_preview(&self.project_id, reference, &Cancellation::new())?
                .head,
            None,
            path.to_str(),
            new_branch,
            detached,
            &Cancellation::new(),
        )
    }
}

#[test]
fn repository_managed_worktrees_allocate_unique_folders_and_survive_restart() {
    let mut f = Fixture::new();
    let preview = f
        .app()
        .repository_branch_preview(
            &f.project_id,
            "refs/heads/feature/review",
            &Cancellation::new(),
        )
        .unwrap();
    let mut paths = Vec::new();
    let mut ids = Vec::new();
    for detached in [false, true] {
        let opened = f
            .app()
            .create_repository_worktree(
                &f.project_id,
                f.generation(),
                &f.snapshot().revision,
                &preview.reference,
                &preview.head,
                Some(vec![".specs/feature-only".into()]),
                None,
                None,
                detached,
                &Cancellation::new(),
            )
            .unwrap();
        let project = opened
            .catalog
            .projects
            .iter()
            .find(|p| p.id == opened.project_id)
            .unwrap();
        let path = PathBuf::from(&project.path);
        assert_eq!(path.parent().unwrap(), f.base.join("state/worktrees"));
        assert!(path.join(".specs/feature-only/README.md").is_file());
        assert_eq!(git(&path, &["rev-parse", "HEAD"]), preview.head);
        ids.push(opened.project_id);
        paths.push(path);
    }
    assert_ne!(paths[0], paths[1]);
    assert_ne!(ids[0], ids[1]);
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
    assert!(!f.repo.join(".specs/feature-only").exists());
    f.restart();
    let restarted = f.app();
    let catalog = restarted.list_catalog().unwrap();
    for (id, path) in ids.iter().zip(&paths) {
        assert!(
            catalog
                .projects
                .iter()
                .any(|p| &p.id == id && Path::new(&p.path) == path)
        );
    }
    assert_eq!(
        restarted.project_specification_selections().unwrap().len(),
        2
    );
    // Managed worktrees use the same guarded deletion without removing app state or siblings.
    f.delete(&f.deletion_preview(&paths[0]).unwrap()).unwrap();
    assert!(!paths[0].exists());
    assert!(paths[1].exists());
    assert!(f.base.join("state/workbench.sqlite").exists());
}

#[test]
fn repository_managed_worktrees_refuse_redirected_or_unavailable_storage() {
    let f = Fixture::new();
    let preview = f
        .app()
        .repository_branch_preview(
            &f.project_id,
            "refs/heads/feature/review",
            &Cancellation::new(),
        )
        .unwrap();
    let managed = f.base.join("state/worktrees");
    std::fs::write(&managed, "Keep this file").unwrap();
    let create = || {
        f.app().create_repository_worktree(
            &f.project_id,
            f.generation(),
            &f.snapshot().revision,
            &preview.reference,
            &preview.head,
            None,
            None,
            None,
            false,
            &Cancellation::new(),
        )
    };
    assert!(create().is_err());
    assert_eq!(std::fs::read_to_string(&managed).unwrap(), "Keep this file");
    std::fs::remove_file(&managed).unwrap();
    let outside = f.base.join("outside");
    std::fs::create_dir(&outside).unwrap();
    crate::platform::symlink(&outside, &managed).unwrap();
    assert!(matches!(create(), Err(WorkbenchError::Conflict(_))));
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert_eq!(f.snapshot().worktrees.len(), 1);
}

#[test]
fn deletion_removes_only_linked_files_and_retains_branch_and_catalog_identity() {
    let mut f = Fixture::new();
    let path = f.base.join("finished worktree");
    let added = f
        .create("refs/heads/feature/review", &path, None, false)
        .unwrap();
    let before = f.app().list_catalog().unwrap();
    let target_project = before
        .projects
        .iter()
        .find(|p| p.id == added.project_id)
        .unwrap();
    let ids = target_project
        .specifications
        .iter()
        .map(|s| s.id.clone())
        .collect::<Vec<_>>();
    assert!(!ids.is_empty());
    let preview = f.deletion_preview(&path).unwrap();
    let after = f.delete(&preview).unwrap();
    assert!(!path.exists());
    assert!(f.repo.join(".specs/shared/README.md").exists());
    assert!(after.projects.iter().all(|p| p.id != added.project_id));
    assert_eq!(
        git(&f.repo, &["rev-parse", "refs/heads/feature/review"]),
        preview.head.unwrap()
    );
    assert_eq!(f.snapshot().worktrees.len(), 1);
    let state = f.app().writer().unwrap();
    let retained = state.store.retained_catalog().unwrap();
    let closed = retained
        .projects
        .iter()
        .find(|p| p.id == added.project_id)
        .unwrap();
    assert!(
        closed
            .specifications
            .iter()
            .all(|s| !s.available && ids.contains(&s.id))
    );
    drop(state);
    f.restart();
    let restarted = f.app();
    assert!(
        restarted
            .list_catalog()
            .unwrap()
            .projects
            .iter()
            .all(|p| p.id != added.project_id)
    );
}

#[test]
fn deletion_rechecks_changes_and_refuses_untracked_ignored_and_locked_worktrees() {
    let f = Fixture::new();
    let path = f.base.join("finished worktree");
    f.create("refs/heads/feature/review", &path, None, false)
        .unwrap();
    let preview = f.deletion_preview(&path).unwrap();
    for relative in [".specs/shared/README.md", "untracked.txt", "ignored.cache"] {
        if relative == "ignored.cache" {
            std::fs::write(f.repo.join(".git/info/exclude"), "ignored.cache\n").unwrap();
        }
        let file = path.join(relative);
        let previous = std::fs::read(&file).ok();
        std::fs::write(&file, "Keep my data").unwrap();
        assert!(f.deletion_preview(&path).is_err());
        assert!(f.delete(&preview).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Keep my data");
        if let Some(bytes) = previous {
            std::fs::write(file, bytes).unwrap();
        } else {
            std::fs::remove_file(file).unwrap();
        }
    }
    git(&f.repo, &["worktree", "lock", path.to_str().unwrap()]);
    assert!(f.delete(&preview).is_err());
    git(&f.repo, &["worktree", "unlock", path.to_str().unwrap()]);
    f.delete(&preview).unwrap();
}

#[test]
fn deletion_refuses_main_current_foreign_and_changed_confirmation() {
    let f = Fixture::new();
    let path = f.base.join("finished worktree");
    let added = f
        .create("refs/heads/feature/review", &path, None, false)
        .unwrap();
    assert!(f.deletion_preview(&f.repo).is_err());
    assert!(
        f.app()
            .preview_repository_worktree_deletion(
                &added.project_id,
                f.repo.to_str().unwrap(),
                &Cancellation::new()
            )
            .is_err()
    );
    assert!(
        f.app()
            .preview_repository_worktree_deletion(
                &added.project_id,
                path.to_str().unwrap(),
                &Cancellation::new()
            )
            .is_err()
    );
    let foreign = Fixture::new();
    assert!(f.deletion_preview(&foreign.repo).is_err());
    let preview = f.deletion_preview(&path).unwrap();
    git(
        &path,
        &[
            "commit",
            "--allow-empty",
            "-m",
            "New work after confirmation",
        ],
    );
    assert!(f.delete(&preview).is_err());
    assert!(path.exists());
    let fresh = f.deletion_preview(&path).unwrap();
    let cancelled = Cancellation::new();
    cancelled.cancel();
    assert!(
        f.app()
            .delete_repository_worktree(
                &f.project_id,
                f.generation(),
                &f.snapshot().revision,
                &fresh.root,
                &fresh.revision,
                &cancelled
            )
            .is_err()
    );
    assert!(path.exists());
    f.delete(&fresh).unwrap();
}

#[test]
fn deletion_preserves_unreferenced_detached_commits_and_application_state() {
    let f = Fixture::new();
    let path = f.base.join("detached worktree");
    f.create("refs/heads/feature/review", &path, None, true)
        .unwrap();
    assert!(f.deletion_preview(&path).is_ok());
    git(&path, &["commit", "--allow-empty", "-m", "Detached work"]);
    assert!(f.deletion_preview(&path).is_err());
    git(&path, &["branch", "saved-detached-work"]);
    let preview = f.deletion_preview(&path).unwrap();
    let nested_state = Workbench::new(path.join("app-state").to_str().unwrap()).unwrap();
    let source = nested_state
        .add_project(
            f.repo.to_str().unwrap(),
            "Source",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    assert!(
        nested_state
            .preview_repository_worktree_deletion(
                &source.project_id,
                path.to_str().unwrap(),
                &Cancellation::new()
            )
            .is_err()
    );
    drop(nested_state);
    std::fs::remove_dir_all(path.join("app-state")).unwrap();
    // Where Start fresh needs a sibling lock (Windows, SPEC-008 T1.14), it is application state
    // in the worktree too.
    match std::fs::remove_file(path.join("app-state.start-fresh.lock")) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{error}"),
    }
    f.delete(&preview).unwrap();
    assert!(!git(&f.repo, &["rev-parse", "saved-detached-work"]).is_empty());
}

#[test]
fn deletion_refuses_pending_creation_in_an_affected_project() {
    let f = Fixture::new();
    let path = f.base.join("unfinished worktree");
    let added = f
        .create("refs/heads/feature/review", &path, None, false)
        .unwrap();
    let preview = f.deletion_preview(&path).unwrap();
    {
        let state = f.app().writer().unwrap();
        state.store.connection.execute("INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,manifest) VALUES('pending-delete',?1,'target','stage','preparing','[]','Title',json_array(json_object('relative_path','README.md','digest','digest')))", [&added.project_id]).unwrap();
    }
    assert!(matches!(
        f.delete(&preview),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    assert!(path.exists());
    assert!(
        f.app()
            .list_catalog()
            .unwrap()
            .projects
            .iter()
            .any(|p| p.id == added.project_id)
    );
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}
fn git(root: &Path, args: &[&str]) -> String {
    let out = crate::test_support::git::command(root)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim_end().into()
}

#[cfg_attr(not(unix), ignore = "a newline in a folder name is Unix-only")]
#[test]
fn repository_worktrees_keep_distinct_specs_and_history_and_reopen_without_duplicates() {
    let mut f = Fixture::new();
    let snapshot = f.snapshot();
    assert_eq!(snapshot.branch.as_deref(), Some("main"));
    assert!(!snapshot.has_changes);
    assert_eq!(snapshot.worktrees.len(), 1);
    let path = f.base.join("feature worktree\nwith newline");
    let result = f
        .create("refs/heads/feature/review", &path, None, false)
        .unwrap();
    assert_eq!(result.catalog.projects.len(), 2);
    let feature = result
        .catalog
        .projects
        .iter()
        .find(|p| p.id == result.project_id)
        .unwrap();
    assert_eq!(feature.specifications.len(), 2);
    let main = result
        .catalog
        .projects
        .iter()
        .find(|p| p.id == f.project_id)
        .unwrap();
    assert_eq!(main.specifications.len(), 1);
    let shared = feature
        .specifications
        .iter()
        .find(|s| s.relative_path == ".specs/shared")
        .unwrap();
    assert_ne!(shared.id, main.specifications[0].id);
    assert_eq!(
        f.app()
            .read_document(&shared.id, "README.md")
            .unwrap()
            .source,
        "# Feature specification\n"
    );
    assert_eq!(
        f.app()
            .read_document(&main.specifications[0].id, "README.md")
            .unwrap()
            .source,
        "# Main specification\n"
    );
    let snapshot = f.snapshot();
    assert_eq!(
        snapshot
            .worktrees
            .iter()
            .find(|w| w.path == path.to_str().unwrap())
            .unwrap()
            .branch
            .as_deref(),
        Some("feature/review")
    );
    let reopened = f
        .app()
        .open_repository_worktree(&f.project_id, path.to_str().unwrap(), &Cancellation::new())
        .unwrap();
    assert_eq!(reopened.project_id, result.project_id);
    assert_eq!(reopened.catalog.projects.len(), 2);
    f.restart();
    let restarted = f.app().list_catalog().unwrap();
    assert!(
        restarted
            .projects
            .iter()
            .find(|p| p.id == result.project_id)
            .unwrap()
            .specifications
            .iter()
            .any(|s| s.id == shared.id)
    );
}

#[test]
fn repository_switch_reconciles_inventory_and_invalidates_previews() {
    let f = Fixture::new();
    let preview = f
        .app()
        .preview_creation(&f.project_id, ".specs", "created")
        .unwrap();
    let old = f.snapshot();
    let generation = f.generation();
    let result = f
        .app()
        .switch_repository_branch(
            &f.project_id,
            generation,
            &old.revision,
            "refs/heads/feature/review",
            None,
            &test_operation(),
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(f.snapshot().branch.as_deref(), Some("feature/review"));
    assert_eq!(
        result.projects[0]
            .specifications
            .iter()
            .filter(|s| s.available)
            .count(),
        2
    );
    assert!(f.generation() > generation);
    assert!(
        f.app()
            .create_specification(
                &f.project_id,
                ".specs",
                "Created",
                "created",
                &preview.plan_id
            )
            .is_err()
    );
}

#[test]
fn repository_dirty_refusal_and_stale_revision_preserve_source() {
    let f = Fixture::new();
    let old = f.snapshot();
    let document = f.repo.join(".specs/shared/README.md");
    std::fs::write(&document, "Unsaved external work\n").unwrap();
    assert!(f.snapshot().has_changes);
    assert!(
        f.app()
            .switch_repository_branch(
                &f.project_id,
                f.generation(),
                &old.revision,
                "refs/heads/feature/review",
                None,
                &test_operation(),
                &Cancellation::new()
            )
            .is_err()
    );
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
    assert_eq!(
        std::fs::read_to_string(&document).unwrap(),
        "Unsaved external work\n"
    );
    git(&f.repo, &["restore", "."]);
    git(&f.repo, &["switch", "feature/review"]);
    assert!(matches!(
        f.app().switch_repository_branch(
            &f.project_id,
            f.generation(),
            &old.revision,
            "refs/heads/main",
            None,
            &test_operation(),
            &Cancellation::new()
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(f.snapshot().branch.as_deref(), Some("feature/review"));
}

#[test]
fn repository_checked_out_branch_refuses_reuse_and_explicit_detached_copy_works() {
    let f = Fixture::new();
    let feature = f.base.join("feature");
    f.create("refs/heads/feature/review", &feature, None, false)
        .unwrap();
    let second = f.base.join("second");
    assert!(
        f.create("refs/heads/feature/review", &second, None, false)
            .is_err()
    );
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
    let result = f
        .create("refs/heads/feature/review", &second, None, true)
        .unwrap();
    let snapshot = f
        .app()
        .repository_snapshot(&result.project_id, &Cancellation::new())
        .unwrap()
        .unwrap();
    assert!(snapshot.branch.is_none());
    assert!(snapshot.head.is_some());
    assert!(
        f.app()
            .switch_repository_branch(
                &f.project_id,
                f.generation(),
                &f.snapshot().revision,
                "refs/heads/feature/review",
                None,
                &test_operation(),
                &Cancellation::new()
            )
            .is_err()
    );
}

#[test]
fn repository_creation_rejects_existing_nested_paths_and_invalid_refs() {
    let f = Fixture::new();
    let keep = f.base.join("keep");
    std::fs::create_dir(&keep).unwrap();
    std::fs::write(keep.join("valuable"), "retain").unwrap();
    assert!(
        f.create("refs/heads/feature/review", &keep, None, false)
            .is_err()
    );
    assert!(
        f.create(
            "refs/heads/feature/review",
            &f.repo.join("nested"),
            None,
            false
        )
        .is_err()
    );
    assert!(
        f.create(
            "refs/heads/feature/review",
            &f.base.join("invalid"),
            Some("@{-1}"),
            false
        )
        .is_err()
    );
    assert!(
        f.create("--force", &f.base.join("injected"), None, false)
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(keep.join("valuable")).unwrap(),
        "retain"
    );
    assert_eq!(f.snapshot().worktrees.len(), 1);
}

#[test]
fn repository_subdirectory_projects_copy_configured_discovery_roots_only() {
    let f = Fixture::new();
    let sub = f
        .app()
        .add_project(
            f.repo.join(".specs").to_str().unwrap(),
            "Specifications",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    f.app()
        .set_project_roots(&sub.project_id, vec!["shared".into()])
        .unwrap();
    let snapshot = f
        .app()
        .repository_snapshot(&sub.project_id, &Cancellation::new())
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.project_relative_path, ".specs");
    let feature = f.base.join("feature");
    f.create("refs/heads/feature/review", &feature, None, false)
        .unwrap();
    let opened = f
        .app()
        .open_repository_worktree(
            &sub.project_id,
            feature.to_str().unwrap(),
            &Cancellation::new(),
        )
        .unwrap();
    let row = opened
        .catalog
        .projects
        .iter()
        .find(|p| p.id == opened.project_id)
        .unwrap();
    assert_eq!(row.roots, vec!["shared"]);
    assert_eq!(row.path, feature.join(".specs").to_str().unwrap());
    assert!(
        f.app()
            .open_repository_worktree(
                &f.project_id,
                f.base.to_str().unwrap(),
                &Cancellation::new()
            )
            .is_err()
    );
}

/// SCN-229: a worktree that Git recorded in another spelling (letter case on Windows) is matched
/// by identity, opens as the canonical folder, and can be deleted.
#[test]
fn a_worktree_recorded_in_another_spelling_is_matched_by_identity() {
    let f = Fixture::new();
    let feature = f.base.join("feature spelling");
    let recorded = crate::platform::fixtures::alternate_spelling(&f.base).join("feature spelling");
    git(
        &f.repo,
        &[
            "worktree",
            "add",
            "--detach",
            recorded.to_str().unwrap(),
            "feature/review",
        ],
    );
    let snapshot = f.snapshot();
    let tree = snapshot
        .worktrees
        .iter()
        .find(|w| Path::new(&w.path).file_name() == feature.file_name())
        .unwrap();
    // Reported paths use the platform's separators, whatever spelling Git printed.
    assert!(Path::new(&tree.path).is_absolute());
    let opened = f
        .app()
        .open_repository_worktree(&f.project_id, &tree.path, &Cancellation::new())
        .unwrap();
    let row = opened
        .catalog
        .projects
        .iter()
        .find(|p| p.id == opened.project_id)
        .unwrap();
    assert_eq!(row.path, feature.to_str().unwrap());
    let preview = f.deletion_preview(Path::new(&tree.path)).unwrap();
    assert_eq!(preview.root, feature.to_str().unwrap());
    f.delete(&preview).unwrap();
    assert!(!feature.exists());
}

#[test]
fn repository_non_git_and_unborn_head_remain_explicit() {
    let f = Fixture::new();
    let folder = f.base.join("plain");
    std::fs::create_dir(&folder).unwrap();
    std::fs::create_dir(f.base.join(".git")).unwrap();
    let added = f
        .app()
        .add_project(
            folder.to_str().unwrap(),
            "Plain",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    // A plain project requires no Git program or app-owned hooks directory.
    let hooks = f.base.join("state/empty-git-hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let blocked = hooks.join("unexpected-file");
    std::fs::write(&blocked, []).unwrap();
    assert!(
        f.app()
            .repository_snapshot(&added.project_id, &Cancellation::new())
            .unwrap()
            .is_none()
    );
    git(&folder, &["init", "--initial-branch=main"]);
    assert!(matches!(
        f.app()
            .repository_snapshot(&added.project_id, &Cancellation::new()),
        Err(WorkbenchError::Unavailable(_))
    ));
    std::fs::remove_file(blocked).unwrap();
    let unborn = f
        .app()
        .repository_snapshot(&added.project_id, &Cancellation::new())
        .unwrap()
        .unwrap();
    assert!(unborn.head.is_none());
    assert_eq!(unborn.branch.as_deref(), Some("main"));
    assert!(unborn.branches.is_empty());
}

#[test]
fn an_empty_git_directory_does_not_shadow_an_enclosing_checkout() {
    let f = Fixture::new();
    let folder = f.repo.join("nested");
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    let added = f
        .app()
        .add_project(
            folder.to_str().unwrap(),
            "Nested",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let snapshot = f
        .app()
        .repository_snapshot(&added.project_id, &Cancellation::new())
        .unwrap()
        .unwrap();
    assert_eq!(Path::new(&snapshot.root), f.repo);
    assert_eq!(snapshot.project_relative_path, "nested");
}

#[test]
fn repository_branch_preview_and_selected_specs_survive_restart_and_merge() {
    let mut f = Fixture::new();
    let preview = f
        .app()
        .repository_branch_preview(
            &f.project_id,
            "refs/heads/feature/review",
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(
        preview.relative_paths,
        vec![".specs/feature-only", ".specs/shared"]
    );
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
    assert!(!f.repo.join(".specs/feature-only").exists());
    let path = f.base.join("selected feature");
    let opened = f
        .app()
        .create_repository_worktree(
            &f.project_id,
            f.generation(),
            &f.snapshot().revision,
            &preview.reference,
            &preview.head,
            Some(vec![".specs/feature-only".into()]),
            path.to_str(),
            None,
            false,
            &Cancellation::new(),
        )
        .unwrap();
    f.restart();
    let saved = f.app().project_specification_selections().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].project_id, opened.project_id);
    assert_eq!(saved[0].relative_paths, vec![".specs/feature-only"]);
    f.app()
        .save_project_specification_selection(&f.project_id, Some(vec![".specs/shared".into()]))
        .unwrap();
    git(&f.repo, &["merge", "--ff-only", "feature/review"]);
    let catalog = f.app().refresh_project(&f.project_id).unwrap();
    assert_eq!(
        catalog
            .projects
            .iter()
            .find(|p| p.id == f.project_id)
            .unwrap()
            .specifications
            .iter()
            .filter(|s| s.available)
            .count(),
        2
    );
    let selections = f.app().project_specification_selections().unwrap();
    assert_eq!(selections.len(), 2);
    assert_eq!(
        selections
            .iter()
            .find(|s| s.project_id == f.project_id)
            .unwrap()
            .relative_paths,
        vec![".specs/shared"]
    );
    f.app()
        .save_project_specification_selection(&opened.project_id, None)
        .unwrap();
    assert_eq!(f.app().project_specification_selections().unwrap().len(), 1);
    assert!(
        f.app()
            .save_project_specification_selection(&f.project_id, Some(vec!["../outside".into()]))
            .is_err()
    );
    f.app()
        .save_project_specification_selection(&f.project_id, Some(Vec::new()))
        .unwrap();
    assert!(
        f.app().project_specification_selections().unwrap()[0]
            .relative_paths
            .is_empty()
    );
    std::fs::write(f.base.join("state/project-specifications.json"), "invalid").unwrap();
    assert!(f.app().project_specification_selections().is_err());
}

/// A branch's specifications follow discovery: a folder with a file of any type is one, a folder
/// of only excluded entries (a tool folder) is not.
#[test]
fn repository_branch_preview_lists_folders_with_any_file() {
    let f = Fixture::new();
    git(&f.repo, &["switch", "-c", "feature/data"]);
    std::fs::create_dir_all(f.repo.join(".specs/data-only")).unwrap();
    std::fs::write(
        f.repo.join(".specs/data-only/table.csv"),
        "a,b
",
    )
    .unwrap();
    std::fs::create_dir_all(f.repo.join(".specs/tools-only/node_modules")).unwrap();
    std::fs::write(
        f.repo.join(".specs/tools-only/node_modules/package.json"),
        "{}",
    )
    .unwrap();
    git(&f.repo, &["add", "."]);
    git(&f.repo, &["commit", "-m", "Data"]);
    git(&f.repo, &["switch", "main"]);
    let preview = f
        .app()
        .repository_branch_preview(
            &f.project_id,
            "refs/heads/feature/data",
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(
        preview.relative_paths,
        vec![".specs/data-only", ".specs/shared"]
    );
}

#[test]
fn repository_moving_branch_preview_rejects_creation_before_files_are_written() {
    let f = Fixture::new();
    let preview = f
        .app()
        .repository_branch_preview(
            &f.project_id,
            "refs/heads/feature/review",
            &Cancellation::new(),
        )
        .unwrap();
    git(
        &f.repo,
        &["update-ref", "refs/heads/feature/review", "main"],
    );
    let path = f.base.join("stale");
    assert!(matches!(
        f.app().create_repository_worktree(
            &f.project_id,
            f.generation(),
            &f.snapshot().revision,
            &preview.reference,
            &preview.head,
            Some(preview.relative_paths),
            path.to_str(),
            None,
            false,
            &Cancellation::new()
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(!path.exists());
    assert_eq!(f.snapshot().worktrees.len(), 1);
}

#[test]
fn repository_fetch_and_remote_tracking_checkout_do_not_change_the_original_feature() {
    let f = Fixture::new();
    let remote = f.base.join("remote.git");
    git(
        &f.base,
        &[
            "clone",
            "--bare",
            f.repo.to_str().unwrap(),
            remote.to_str().unwrap(),
        ],
    );
    git(
        &f.repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&f.repo, &["branch", "-D", "feature/review"]);
    let fetched = f
        .app()
        .fetch_repository_branches(&f.project_id, &test_operation(), &Cancellation::new())
        .unwrap();
    assert_eq!(fetched.branch.as_deref(), Some("main"));
    assert!(
        fetched
            .branches
            .iter()
            .any(|b| b.reference == "refs/remotes/origin/feature/review" && b.remote)
    );
    let path = f.base.join("remote feature");
    let opened = f
        .create("refs/remotes/origin/feature/review", &path, None, false)
        .unwrap();
    let checkout = f
        .app()
        .repository_snapshot(&opened.project_id, &Cancellation::new())
        .unwrap()
        .unwrap();
    assert_eq!(checkout.branch.as_deref(), Some("feature/review"));
    assert_eq!(
        git(&path, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
        "origin/feature/review"
    );
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
}

#[test]
fn repository_pending_creation_blocks_checkout_and_cancelled_commands_do_not_create_worktrees() {
    let f = Fixture::new();
    let before = f.snapshot();
    {
        let state = f.app().writer().unwrap();
        state.store.connection.execute("INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,manifest) VALUES('pending',?1,'target','stage','preparing','[]','Title',json_array(json_object('relative_path','README.md','digest','digest')))", [&f.project_id]).unwrap();
    }
    assert!(matches!(
        f.app().switch_repository_branch(
            &f.project_id,
            f.generation(),
            &before.revision,
            "refs/heads/feature/review",
            None,
            &test_operation(),
            &Cancellation::new()
        ),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
    let cancellation = Cancellation::new();
    cancellation.cancel();
    let preview = f
        .app()
        .repository_branch_preview(
            &f.project_id,
            "refs/heads/feature/review",
            &Cancellation::new(),
        )
        .unwrap();
    let path = f.base.join("cancelled");
    assert!(
        f.app()
            .create_repository_worktree(
                &f.project_id,
                f.generation(),
                &before.revision,
                &preview.reference,
                &preview.head,
                None,
                path.to_str(),
                None,
                false,
                &cancellation
            )
            .is_err()
    );
    assert!(!path.exists());
}

#[test]
fn checkout_reservation_refuses_agent_admission_and_is_released_after_git_fails() {
    let f = Fixture::new();
    let spec = f.app().list_catalog().unwrap().projects[0]
        .specifications
        .iter()
        .find(|s| s.relative_path == ".specs/shared")
        .unwrap()
        .clone();
    let draft = f
        .app()
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(&spec.id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = f
        .app()
        .save_draft(&draft.id, draft.revision, "Question", "Explain the policy")
        .unwrap();
    let receipt = f
        .app()
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let trigger = f
        .app()
        .latest_human_message(&receipt.conversation_id)
        .unwrap()
        .unwrap();
    let version = f
        .app()
        .read_conversation(&receipt.conversation_id)
        .unwrap()
        .message_version;
    // Local changes make Git refuse the switch after admission reserved the checkout.
    std::fs::write(
        f.repo.join(".specs/shared/README.md"),
        "Unsaved external work\n",
    )
    .unwrap();
    let before = f.snapshot();
    let generation = f.generation();
    let (reserved, reservation_seen) = std::sync::mpsc::channel();
    let (resume, resumed) = std::sync::mpsc::channel::<()>();
    let fixture = &f;
    std::thread::scope(|scope| {
        let switch = scope.spawn(move || {
            DURING_CHECKOUT.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move || {
                    reserved.send(()).unwrap();
                    resumed.recv().unwrap();
                }))
            });
            fixture.app().switch_repository_branch(
                &fixture.project_id,
                generation,
                &before.revision,
                "refs/heads/feature/review",
                None,
                &test_operation(),
                &Cancellation::new(),
            )
        });
        reservation_seen
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("the switch reserves its checkout without holding the writer");
        let refused = fixture.app().begin_agent_action(
            &receipt.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            version,
            &trigger.id,
            crate::agent::AgentActionIntent::Answer,
            None,
        );
        assert!(
            matches!(&refused, Err(WorkbenchError::Conflict(message)) if message.contains("Git checkout")),
            "{refused:?}"
        );
        // A second checkout command on the same root is refused while the first runs.
        assert!(matches!(
            fixture
                .app()
                .writer()
                .unwrap()
                .reserve_checkout(&fixture.repo),
            Err(WorkbenchError::Conflict(_))
        ));
        resume.send(()).unwrap();
        assert!(switch.join().unwrap().is_err());
    });
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
    // The failed switch released its reservation.
    f.app()
        .writer()
        .unwrap()
        .reserve_checkout(&f.repo)
        .unwrap()
        .release(&mut f.app().writer().unwrap());
}

/// SCN-216: a fetch whose remote cannot be reached is a network failure, not a conflict or
/// recovery. The remote is a local port that was just released, so nothing listens on it. It
/// uses HTTP because the policy refuses `git://` on every invocation (P7).
#[test]
fn fetch_from_an_unreachable_remote_is_a_network_failure() {
    let f = Fixture::new();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    git(
        &f.repo,
        &[
            "remote",
            "add",
            "origin",
            &format!("http://127.0.0.1:{port}/repository.git"),
        ],
    );
    let error = f
        .app()
        .fetch_repository_branches(&f.project_id, &test_operation(), &Cancellation::new())
        .unwrap_err();
    assert!(
        matches!(
            error,
            WorkbenchError::GitFailed {
                kind: crate::GitFailureKind::Network,
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(error.code(), "git_network");
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
}

#[test]
fn git_diagnostics_are_classified_without_guessing() {
    use crate::GitFailureKind::*;
    let cases = [
        (
            "fatal: unable to access 'https://example.invalid/r.git/': Could not resolve host: example.invalid",
            Network,
        ),
        (
            "fatal: unable to connect to 127.0.0.1:\n127.0.0.1[0: 127.0.0.1]: errno=Connection refused",
            Network,
        ),
        (
            "ssh: connect to host example.com port 22: Operation timed out\nfatal: Could not read from remote repository.",
            Network,
        ),
        (
            "git@example.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            Authentication,
        ),
        (
            "fatal: could not read Username for 'https://example.com': terminal prompts disabled",
            Authentication,
        ),
        (
            "remote: HTTP Basic: Access denied\nfatal: Authentication failed for 'https://example.com/r.git/'",
            Authentication,
        ),
        (
            "error: Your local changes to the following files would be overwritten by checkout:\n\tREADME.md",
            Conflict,
        ),
        ("fatal: a branch named 'feature' already exists", Conflict),
        (
            "fatal: 'feature' is already used by worktree at '/work/feature'",
            Conflict,
        ),
        (
            "fatal: Unable to create '/work/.git/index.lock': File exists.",
            Conflict,
        ),
        ("fatal: invalid reference: nowhere", Other),
        // Local permission and configuration failures are not credentials or network problems.
        (
            "fatal: could not create work tree dir 'checkout': Permission denied",
            Other,
        ),
        (
            "warning: unable to access '/Users/a/.gitconfig': Permission denied\nfatal: unknown error occurred while reading the configuration files",
            Other,
        ),
        ("", Other),
    ];
    for (diagnostics, expected) in cases {
        assert_eq!(
            process::classify(false, diagnostics),
            expected,
            "{diagnostics}"
        );
    }
    assert_eq!(
        process::classify(true, "fatal: unable to access"),
        Interrupted
    );
}

/// A branch switch cancels scans of every project under its checkout root (component-wise)
/// and leaves scans elsewhere running.
#[test]
fn switch_cancels_scans_under_its_checkout_root() {
    let f = Fixture::new();
    let registry = f.app().core.operations();
    let nested = Cancellation::new();
    let sibling = Cancellation::new();
    let _nested = registry.begin_scan(
        crate::operations::ScanKind::UserMutation,
        "nested-project",
        &f.repo.join(".specs"),
        &nested,
    );
    let sibling_path = PathBuf::from(format!("{}-sibling", f.repo.display()));
    let _sibling = registry.begin_scan(
        crate::operations::ScanKind::UserMutation,
        "sibling-project",
        &sibling_path,
        &sibling,
    );
    let old = f.snapshot();
    f.app()
        .switch_repository_branch(
            &f.project_id,
            f.generation(),
            &old.revision,
            "refs/heads/feature/review",
            None,
            &test_operation(),
            &Cancellation::new(),
        )
        .unwrap();
    assert!(nested.is_cancelled());
    assert!(!sibling.is_cancelled());
}

/// The identifier a user Git command is registered under in these tests.
fn test_operation() -> OperationId {
    OperationId::new("test-operation").unwrap()
}

/// The progress notices published so far for `operation`.
fn progress_notices(app: &Workbench, operation: &OperationId) -> Vec<OperationProgress> {
    crate::execution::tests::block_on(app.wait_for_changes(0, std::time::Duration::ZERO))
        .unwrap()
        .into_iter()
        .filter_map(|notice| match notice.kind {
            ChangeKind::OperationProgressed {
                operation_id,
                progress,
            } if operation_id == operation.as_str() => Some(progress),
            _ => None,
        })
        .collect()
}

/// DR-18: a fetch publishes Git's `--progress` output as progress notices of its operation, and
/// the progress lines stay out of the result.
#[test]
fn fetch_publishes_git_progress_for_its_operation() {
    let f = Fixture::new();
    // A remote with objects the repository lacks, so the fetch transfers (and reports) them.
    let remote = f.base.join("remote");
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "--initial-branch=main"]);
    for index in 0..20 {
        std::fs::write(remote.join(format!("{index}.md")), format!("# {index}\n")).unwrap();
    }
    git(&remote, &["add", "."]);
    git(&remote, &["commit", "-m", "Remote"]);
    git(
        &f.repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let operation = test_operation();
    let fetched = f
        .app()
        .fetch_repository_branches(&f.project_id, &operation, &Cancellation::new())
        .unwrap();
    assert!(
        fetched
            .branches
            .iter()
            .any(|b| b.reference == "refs/remotes/origin/main")
    );
    let progress = progress_notices(f.app(), &operation);
    assert!(
        progress
            .iter()
            .any(|p| p.total.is_some_and(|total| p.completed == total)),
        "a finished phase is always reported: {progress:?}"
    );
}

/// REQ-055.2–055.3, REQ-060.5: a fetch that hangs on its remote is not ended by a time limit;
/// the user's cancel stops Git, the result is an interruption that names the fetch and
/// reports the lock file present in the repository, and the lock file is left in place.
/// The remote is a listener that never answers, so the fetch waits until it is stopped.
#[test]
fn cancelling_a_hanging_fetch_interrupts_git_and_reports_leftover_locks() {
    let f = Fixture::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    git(
        &f.repo,
        &[
            "remote",
            "add",
            "origin",
            &format!("http://127.0.0.1:{port}/repository.git"),
        ],
    );
    // Stands in for the index lock of an earlier Git that was killed while writing.
    let lock = f.repo.join(".git").join("index.lock");
    std::fs::write(&lock, "").unwrap();
    let cancellation = Cancellation::new();
    // Cancels once Git's request reached the remote and has waited a while, holding the
    // connection open without answering.
    let cancel = {
        let cancellation = cancellation.clone();
        std::thread::spawn(move || {
            // Bounded, so a fetch that fails before connecting fails the test instead of
            // hanging it.
            listener.set_nonblocking(true).unwrap();
            let waiting = std::time::Instant::now();
            let connection = loop {
                match listener.accept() {
                    Ok((connection, _)) => break Some(connection),
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && waiting.elapsed() < std::time::Duration::from_secs(60) =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    Err(_) => break None,
                }
            };
            std::thread::sleep(std::time::Duration::from_secs(1));
            let stopping = std::time::Instant::now();
            cancellation.cancel();
            (connection, stopping)
        })
    };
    let error = f
        .app()
        .fetch_repository_branches(&f.project_id, &test_operation(), &cancellation)
        .unwrap_err();
    let (connection, stopping) = cancel.join().unwrap();
    assert!(stopping.elapsed() < std::time::Duration::from_secs(15));
    let WorkbenchError::GitFailed {
        kind: crate::GitFailureKind::Interrupted,
        detail,
    } = &error
    else {
        panic!("{error:?}");
    };
    assert!(detail.starts_with("Fetch was cancelled"), "{detail}");
    assert!(detail.contains(&lock.display().to_string()), "{detail}");
    assert!(lock.exists(), "lock files are reported, never deleted");
    drop(connection);
}

/// A person's branch and commit resolve to the ref whose tip is their commit, local first; a
/// commit held without such a ref is checked out by name; a missing commit falls back to the
/// tracking branch of that name. Nothing is fetched and invalid names find nothing.
#[test]
fn a_commit_source_prefers_the_ref_at_the_commit_and_never_guesses() {
    let f = Fixture::new();
    let remote = f.base.join("remote.git");
    git(
        &f.base,
        &[
            "clone",
            "--bare",
            f.repo.to_str().unwrap(),
            remote.to_str().unwrap(),
        ],
    );
    git(
        &f.repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&f.repo, &["fetch", "origin"]);
    let main = git(&f.repo, &["rev-parse", "main"]);
    let feature = git(&f.repo, &["rev-parse", "feature/review"]);
    let source = |branch: Option<&str>, commit: &str| {
        f.app()
            .repository_commit_source(&f.project_id, branch, commit, &Cancellation::new())
    };
    let found = |reference: Option<&str>, at_commit: bool, present: bool| CommitSource {
        reference: reference.map(Into::into),
        reference_at_commit: at_commit,
        commit_present: present,
    };

    assert_eq!(
        source(Some("feature/review"), &feature).unwrap(),
        found(Some("refs/heads/feature/review"), true, true)
    );
    // A stale local branch of that name gives way to the tracking branch at the commit.
    git(&f.repo, &["branch", "-f", "feature/review", "main"]);
    assert_eq!(
        source(Some("feature/review"), &feature).unwrap(),
        found(Some("refs/remotes/origin/feature/review"), true, true)
    );
    // A commit this repository holds but no ref of that name points at is checked out by name.
    assert_eq!(
        source(Some("unpushed"), &main).unwrap(),
        found(None, false, true)
    );
    assert_eq!(source(None, &main).unwrap(), found(None, false, true));
    // A commit missing here: the branch as the remote has it, else nothing.
    let missing = "f".repeat(40);
    assert_eq!(
        source(Some("feature/review"), &missing).unwrap(),
        found(Some("refs/remotes/origin/feature/review"), false, false)
    );
    assert_eq!(
        source(Some("unpushed"), &missing).unwrap(),
        found(None, false, false)
    );
    // A name another device sent that is not a branch name finds no ref; only full commit
    // names count.
    for invalid in ["-x", "a..b", "x*", "main@{1}", "HEAD"] {
        assert_eq!(
            source(Some(invalid), &missing).unwrap(),
            found(None, false, false),
            "{invalid}"
        );
    }
    for commit in ["HEAD", "main", &main[..7], "--all"] {
        assert!(
            matches!(
                source(Some("main"), commit),
                Err(WorkbenchError::InvalidInput(_))
            ),
            "{commit}"
        );
    }
}

#[test]
fn a_commit_opens_in_a_detached_worktree_only_when_the_repository_has_it() {
    let f = Fixture::new();
    let commit = git(&f.repo, &["rev-parse", "feature/review"]);
    let create = |commit: &str| {
        f.app().create_commit_worktree(
            &f.project_id,
            f.generation(),
            &f.snapshot().revision,
            commit,
            &Cancellation::new(),
        )
    };
    let opened = create(&commit).unwrap();
    let folder = &opened
        .catalog
        .projects
        .iter()
        .find(|project| project.id == opened.project_id)
        .unwrap()
        .path;
    let folder = Path::new(folder);
    assert_eq!(git(folder, &["rev-parse", "HEAD"]), commit);
    assert_eq!(git(folder, &["branch", "--show-current"]), "");

    // A commit this repository lacks, or a name that is not a full commit name, is refused before
    // Git creates anything.
    let missing = "f".repeat(40);
    assert!(matches!(create(&missing), Err(WorkbenchError::Conflict(_))));
    assert!(matches!(
        create("main"),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

#[test]
fn a_branch_moves_forward_only_to_a_commit_that_contains_it() {
    let f = Fixture::new();
    let feature = git(&f.repo, &["rev-parse", "feature/review"]);
    let forward = |commit: &str| {
        f.app().fast_forward_repository_branch(
            &f.project_id,
            f.generation(),
            &f.snapshot().revision,
            commit,
            &test_operation(),
            &Cancellation::new(),
        )
    };
    // A branch with its own commits would need a merge: refused before Git changes anything.
    git(&f.repo, &["switch", "-c", "diverged"]);
    git(&f.repo, &["commit", "--allow-empty", "-m", "Diverged"]);
    let diverged = git(&f.repo, &["rev-parse", "HEAD"]);
    let refused = forward(&feature);
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), diverged);
    // A detached checkout has no branch to move.
    git(&f.repo, &["switch", "--detach", "main"]);
    let refused = forward(&feature);
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );

    // Uncommitted work both commits agree on comes along.
    git(&f.repo, &["switch", "main"]);
    std::fs::write(f.repo.join("notes.md"), "Mine\n").unwrap();
    let catalog = forward(&feature).unwrap();
    assert_eq!(git(&f.repo, &["rev-parse", "main"]), feature);
    assert_eq!(f.snapshot().branch.as_deref(), Some("main"));
    assert_eq!(
        std::fs::read_to_string(f.repo.join("notes.md")).unwrap(),
        "Mine\n"
    );
    assert_eq!(
        catalog
            .projects
            .iter()
            .find(|project| project.id == f.project_id)
            .unwrap()
            .specifications
            .iter()
            .filter(|specification| specification.available)
            .count(),
        2
    );
    // Already there: nothing to do.
    forward(&feature).unwrap();
}
