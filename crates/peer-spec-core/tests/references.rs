//! Clicked message citations resolve against real repository files without source mutation.
use peer_spec_core::conversations::DiscussionOwner;
use peer_spec_core::{Cancellation, Workbench, WorkbenchError, references::ReferenceTarget};
use std::path::{Path, PathBuf};

struct Fixture {
    root: PathBuf,
    app: Workbench,
    spec: String,
    /// Declared last: fields drop in order, so the workbench closes its files before the folder
    /// is removed (Windows cannot remove files that are still open).
    _cleanup: RemoveOnDrop,
}

/// Removes the fixture folder. A failure is reported, never raised: a panic while a failing
/// test unwinds would abort the whole test binary.
struct RemoveOnDrop(PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("could not remove {}: {error}", self.0.display());
        }
    }
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-references-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("repo/specs/change/details")).unwrap();
        std::fs::create_dir_all(root.join("repo/src")).unwrap();
        #[cfg(unix)]
        let root = std::fs::canonicalize(root).unwrap();
        std::fs::create_dir(root.join("repo/.git")).unwrap();
        // A repository marker: an empty `.git` folder is none, and the search would go on to a
        // Git repository above the temporary folder (a user profile that is a Git root).
        std::fs::write(root.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(
            root.join("repo/specs/change/tasks.md"),
            "# Tasks\r\nCafé 🚀\r\nThird\n",
        )
        .unwrap();
        std::fs::write(
            root.join("repo/specs/change/details/payload-contract.md"),
            "First\nSecond\n",
        )
        .unwrap();
        std::fs::write(root.join("repo/src/app.rs"), "fn main() {\n}\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let spec = app
            .open_specification(root.join("repo/specs/change").to_str().unwrap())
            .unwrap()
            .id;
        Self {
            _cleanup: RemoveOnDrop(root.clone()),
            root,
            app,
            spec,
        }
    }
    fn resolve(&self, reference: &str) -> Result<ReferenceTarget, WorkbenchError> {
        self.app.resolve_reference(
            &DiscussionOwner::specification(&self.spec),
            reference,
            &Cancellation::new(),
        )
    }
}

#[test]
fn inventory_documents_resolve_for_external_opening_without_a_citation() {
    let f = Fixture::new();
    let folder = f.root.join("repo/specs/change");
    for name in [
        "empty.md",
        "image.png",
        "build.PY",
        "Run.COMMAND",
        "task.sct",
        "unknown.bin",
    ] {
        std::fs::write(folder.join(name), b"").unwrap();
        let target = f
            .app
            .resolve_document_reference(&f.spec, name, &Cancellation::new())
            .unwrap();
        if ["empty.md", "image.png", "unknown.bin"].contains(&name) {
            assert!(
                matches!(target, ReferenceTarget::OpenInEditor { path, line: 1 }
                    if Path::new(&path).canonicalize().unwrap() == folder.join(name).canonicalize().unwrap())
            );
        } else {
            assert!(matches!(target, ReferenceTarget::RevealOnly { path }
                    if Path::new(&path).canonicalize().unwrap() == folder.join(name).canonicalize().unwrap()));
        }
    }
    // A file the reader cannot preview is opened by its association whatever its bytes are.
    std::fs::write(folder.join("report.pdf"), b"%PDF\xff\0binary").unwrap();
    assert!(matches!(
        f.app
            .resolve_document_reference(&f.spec, "report.pdf", &Cancellation::new())
            .unwrap(),
        ReferenceTarget::OpenInEditor { path, line: 1 }
            if Path::new(&path).canonicalize().unwrap() == folder.join("report.pdf").canonicalize().unwrap()
    ));
    std::fs::write(folder.join("binary.md"), b"text\0binary").unwrap();
    assert!(matches!(
        f.app
            .resolve_document_reference(&f.spec, "binary.md", &Cancellation::new()),
        Err(WorkbenchError::InvalidEncoding(_))
    ));
    std::fs::create_dir_all(folder.join("node_modules")).unwrap();
    std::fs::write(folder.join("node_modules/hidden.md"), b"text").unwrap();
    for path in [
        "../tasks.md",
        "node_modules/hidden.md",
        "missing.md",
        "details",
    ] {
        assert!(
            f.app
                .resolve_document_reference(&f.spec, path, &Cancellation::new())
                .is_err(),
            "{path}"
        );
    }
    symlink(folder.join("tasks.md"), folder.join("linked.md"));
    assert!(
        f.app
            .resolve_document_reference(&f.spec, "linked.md", &Cancellation::new())
            .is_err()
    );
    let cancellation = Cancellation::new();
    cancellation.cancel();
    assert!(matches!(
        f.app
            .resolve_document_reference(&f.spec, "tasks.md", &cancellation),
        Err(WorkbenchError::Cancelled(_))
    ));
}

/// Open in browser (SPEC-024 REQ-176) gets only a design of the specification itself: another
/// document, a path outside the inventory, a missing file or a link is refused. The shell
/// helper's own re-check accepts the checked path and nothing else.
#[test]
fn only_a_design_of_the_specification_opens_in_the_browser() {
    let f = Fixture::new();
    let folder = f.root.join("repo/specs/change");
    std::fs::create_dir_all(folder.join("designs/a b Šđ")).unwrap();
    std::fs::write(folder.join("designs/a b Šđ/checkout.HTML"), "<p>Pay</p>").unwrap();
    std::fs::write(folder.join("designs/plan.htm"), "<p>Plan</p>").unwrap();
    std::fs::write(f.root.join("repo/outside.html"), "<p>Out</p>").unwrap();
    let resolve = |path: &str| {
        f.app
            .resolve_design_file(&f.spec, path, &Cancellation::new())
    };
    for name in ["designs/a b Šđ/checkout.HTML", "designs/plan.htm"] {
        let path = resolve(name).unwrap();
        assert!(path.is_absolute());
        assert_eq!(
            path.canonicalize().unwrap(),
            folder.join(name).canonicalize().unwrap()
        );
        peer_spec_core::web_browser::check_design_file(&path).unwrap();
    }
    assert!(matches!(
        resolve("tasks.md"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    std::fs::create_dir_all(folder.join("node_modules")).unwrap();
    std::fs::write(folder.join("node_modules/hidden.html"), "x").unwrap();
    std::fs::create_dir(folder.join("folder.html")).unwrap();
    let outside = f.root.join("repo/outside.html");
    for path in [
        "../outside.html",
        "../../outside.html",
        "missing.html",
        "node_modules/hidden.html",
        "folder.html",
        outside.to_str().unwrap(),
    ] {
        assert!(resolve(path).is_err(), "{path}");
    }
    symlink(
        folder.join("designs/plan.htm"),
        folder.join("designs/linked.html"),
    );
    assert!(resolve("designs/linked.html").is_err());

    let check = peer_spec_core::web_browser::check_design_file;
    assert!(check(Path::new("designs/plan.htm")).is_err());
    assert!(check(&folder.join("tasks.md")).is_err());
    assert!(check(&folder.join("folder.html")).is_err());
    assert!(check(&folder.join("designs/linked.html")).is_err());
    assert!(check(&folder.join("designs/missing.html")).is_err());
}

#[test]
fn citations_reveal_spec_source_and_open_repository_code() {
    let f = Fixture::new();
    std::fs::write(f.root.join("repo/tasks.md"), "Repository tasks\n").unwrap();
    for citation in [
        "tasks.md:2",
        "specs/change/tasks.md#L2",
        "tasks.md:2:4",
        "tasks.md#L2-L3",
    ] {
        let ReferenceTarget::Specification {
            specification_id,
            relative_path,
            revision,
            start_utf8,
            end_utf8,
        } = f.resolve(citation).unwrap()
        else {
            panic!("expected spec")
        };
        let snapshot = f.app.read_document(&f.spec, "tasks.md").unwrap();
        assert_eq!(specification_id, f.spec);
        assert_eq!(relative_path, "tasks.md");
        assert_eq!(revision, snapshot.revision);
        assert_eq!(
            &snapshot.source[start_utf8 as usize..end_utf8 as usize],
            "Café 🚀\r\n"
        );
    }
    assert!(
        matches!(f.resolve("payload-contract.md:2").unwrap(), ReferenceTarget::Specification { relative_path, .. } if relative_path == "details/payload-contract.md")
    );
    for citation in ["src/app.rs:2", "../../src/app.rs:2"] {
        assert!(
            matches!(f.resolve(citation).unwrap(), ReferenceTarget::OpenInEditor { path, line: 2 } if Path::new(&path).ends_with("repo/src/app.rs"))
        );
    }
    let explicit_spec = f.root.join("repo/.build/review");
    std::fs::create_dir_all(&explicit_spec).unwrap();
    std::fs::write(explicit_spec.join("README.md"), "Explicit specification\n").unwrap();
    let explicit_id = f
        .app
        .open_specification(explicit_spec.to_str().unwrap())
        .unwrap()
        .id;
    assert!(
        matches!(f.app.resolve_reference(&DiscussionOwner::specification(&explicit_id), "README.md:1", &Cancellation::new()).unwrap(),
        ReferenceTarget::Specification { specification_id, .. } if specification_id == explicit_id)
    );
}

/// SCN-173: launcher citations are only revealed, whatever their content or cited line.
#[test]
fn launcher_citations_resolve_reveal_only() {
    let f = Fixture::new();
    std::fs::create_dir(f.root.join("repo/scripts")).unwrap();
    std::fs::write(f.root.join("repo/scripts/deploy.bat"), "@echo off\r\n").unwrap();
    std::fs::write(f.root.join("repo/scripts/Run.COMMAND"), "#!/bin/sh\n").unwrap();
    std::fs::write(f.root.join("repo/scripts/build.py"), "print('built')\n").unwrap();
    std::fs::write(f.root.join("repo/scripts/task.sct"), "<scriptlet/>\n").unwrap();
    for (citation, file) in [
        // A Windows scriptlet: a text file that Windows Script Host runs when opened.
        ("scripts/task.sct:1", "repo/scripts/task.sct"),
        ("scripts/deploy.bat:3", "repo/scripts/deploy.bat"),
        ("scripts/Run.COMMAND:1", "repo/scripts/Run.COMMAND"),
        // A text script whose cited line exists: Windows runs it when opened with its default app.
        ("scripts/build.py:1", "repo/scripts/build.py"),
    ] {
        assert!(
            matches!(f.resolve(citation).unwrap(), ReferenceTarget::RevealOnly { path } if Path::new(&path).ends_with(file)),
            "{citation}"
        );
    }
}

#[cfg_attr(not(unix), ignore = "drive paths contain ':' (citation grammar)")]
#[test]
fn absolute_citations_open_repository_code() {
    let f = Fixture::new();
    let citation = format!(
        "{}:2",
        std::fs::canonicalize(f.root.join("repo/src/app.rs"))
            .unwrap()
            .display()
    );
    assert!(
        matches!(f.resolve(&citation).unwrap(), ReferenceTarget::OpenInEditor { path, line: 2 } if Path::new(&path).ends_with("repo/src/app.rs"))
    );
}

#[test]
fn citations_reject_ambiguity_missing_lines_escapes_and_symlinks() {
    let f = Fixture::new();
    std::fs::create_dir_all(f.root.join("repo/specs/change/other")).unwrap();
    std::fs::write(
        f.root.join("repo/specs/change/other/payload-contract.md"),
        "other\n",
    )
    .unwrap();
    assert!(matches!(
        f.resolve("payload-contract.md:1"),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        f.resolve("tasks.md:999"),
        Err(WorkbenchError::NotFound(_))
    ));
    for citation in [
        "tasks.md:0",
        "https://example.com/tasks.md:2",
        "../../../outside.md:1",
        ".git/config:1",
    ] {
        assert!(f.resolve(citation).is_err(), "{citation}");
    }
    std::fs::write(f.root.join("outside.md"), "outside\n").unwrap();
    symlink(f.root.join("outside.md"), f.root.join("repo/src/linked.md"));
    assert!(f.resolve("src/linked.md:1").is_err());
    std::fs::write(f.root.join("repo/src/binary.rs"), b"text\0binary").unwrap();
    assert!(matches!(
        f.resolve("src/binary.rs:1"),
        Err(WorkbenchError::InvalidEncoding(_))
    ));
    let cancellation = Cancellation::new();
    cancellation.cancel();
    assert!(
        f.app
            .resolve_reference(
                &DiscussionOwner::specification(&f.spec),
                "tasks.md:1",
                &cancellation
            )
            .is_err()
    );
}

#[test]
fn outside_citations_require_confirmation_and_keep_file_safety_checks() {
    let f = Fixture::new();
    let outside = f.root.join("outside.md");
    std::fs::write(&outside, "First\nSecond\n").unwrap();
    let check = |citation: &str| {
        let ReferenceTarget::OutsideRepository {
            path,
            line: 2,
            reveal_only: false,
        } = f.resolve(citation).unwrap()
        else {
            panic!("expected outside confirmation")
        };
        assert_eq!(
            Path::new(&path).canonicalize().unwrap(),
            outside.canonicalize().unwrap()
        );
    };
    check("../../../outside.md#L2");
    // Absolute Windows paths are outside the existing citation grammar (drive ':' and '\\').
    #[cfg(unix)]
    check(&format!("{}:2", outside.display()));
    std::fs::write(f.root.join("launch.COMMAND"), b"\0").unwrap();
    assert!(matches!(
        f.resolve("../../../launch.COMMAND:999").unwrap(),
        ReferenceTarget::OutsideRepository {
            reveal_only: true,
            line: 999,
            ..
        }
    ));
    assert!(matches!(
        f.resolve("../../../outside.md:999"),
        Err(WorkbenchError::NotFound(_))
    ));
    std::fs::write(f.root.join("binary.md"), b"text\0binary").unwrap();
    assert!(matches!(
        f.resolve("../../../binary.md:1"),
        Err(WorkbenchError::InvalidEncoding(_))
    ));
    symlink(&outside, f.root.join("linked.md"));
    symlink(&f.root, f.root.join("linked-dir"));
    std::fs::create_dir_all(f.root.join("node_modules")).unwrap();
    std::fs::write(f.root.join("node_modules/hidden.md"), "hidden\n").unwrap();
    std::fs::create_dir(f.root.join("folder.md")).unwrap();
    for citation in [
        "../../../linked.md:1",
        "../../../linked-dir/outside.md:1",
        "../../../node_modules/hidden.md:1",
        "../../../folder.md:1",
        "../../../missing.md:1",
    ] {
        assert!(f.resolve(citation).is_err(), "{citation}");
    }
    // Confirmation resolves again; a destination removed since the first click is unavailable.
    std::fs::remove_file(outside).unwrap();
    assert!(matches!(
        f.resolve("../../../outside.md:2"),
        Err(WorkbenchError::NotFound(_))
    ));
}

/// SPEC-014 §4.6 (DD-17): in a project discussion a citation is repository-relative only; a file
/// inside a registered specification of the project opens that specification; escapes, excluded
/// directories, symlinks and bare specification filenames are refused. Outside-repository files
/// now require a separate confirmation rather than acquiring authority from another project.
#[test]
fn project_citations_resolve_against_the_repository_root() {
    struct ProjectFixture {
        root: PathBuf,
        app: Workbench,
        /// Declared last, as in [`Fixture`].
        _cleanup: RemoveOnDrop,
    }
    let root =
        std::env::temp_dir().join(format!("peer-project-references-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("repo/specs/change")).unwrap();
    std::fs::create_dir_all(root.join("repo/src")).unwrap();
    #[cfg(unix)]
    let root = std::fs::canonicalize(root).unwrap();
    std::fs::create_dir(root.join("repo/.git")).unwrap();
    std::fs::write(root.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(root.join("repo/specs/change/README.md"), "# Change\n").unwrap();
    std::fs::write(root.join("repo/specs/change/tasks.md"), "# Tasks\nSecond\n").unwrap();
    std::fs::write(root.join("repo/src/app.rs"), "fn main() {\n}\n").unwrap();
    let f = ProjectFixture {
        app: Workbench::new(root.join("state").to_str().unwrap()).unwrap(),
        _cleanup: RemoveOnDrop(root.clone()),
        root,
    };
    let added = f
        .app
        .add_project(
            f.root.join("repo").to_str().unwrap(),
            "Repository",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let specification_id = added.catalog.projects[0]
        .specifications
        .iter()
        .find(|specification| Path::new(&specification.path).ends_with("specs/change"))
        .unwrap()
        .id
        .clone();
    let owner = DiscussionOwner::project(&added.project_id);
    let resolve = |reference: &str| {
        f.app
            .resolve_reference(&owner, reference, &Cancellation::new())
    };
    assert!(
        matches!(resolve("src/app.rs:2").unwrap(), ReferenceTarget::OpenInEditor { path, line: 2 } if Path::new(&path).ends_with("repo/src/app.rs"))
    );
    let ReferenceTarget::Specification {
        specification_id: resolved,
        relative_path,
        ..
    } = resolve("specs/change/tasks.md#L2").unwrap()
    else {
        panic!("expected the specification")
    };
    assert_eq!(
        (resolved.as_str(), relative_path.as_str()),
        (specification_id.as_str(), "tasks.md")
    );
    // No specification base and no search by bare filename.
    assert!(matches!(
        resolve("tasks.md:1"),
        Err(WorkbenchError::NotFound(_))
    ));
    std::fs::write(f.root.join("outside.md"), "outside\n").unwrap();
    for citation in ["../outside.md:1", "src/../../outside.md:1"] {
        assert!(
            matches!(
                resolve(citation),
                Ok(ReferenceTarget::OutsideRepository {
                    reveal_only: false,
                    ..
                })
            ),
            "{citation}"
        );
    }
    assert!(matches!(
        resolve(".git/config:1"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    #[cfg(unix)]
    assert!(matches!(
        resolve(&format!("{}#L1", f.root.join("outside.md").display())),
        Ok(ReferenceTarget::OutsideRepository { .. })
    ));
    // A valid file in another registered project still has no authority in this owner.
    std::fs::create_dir_all(f.root.join("other-repo/.git")).unwrap();
    std::fs::write(f.root.join("other-repo/file.rs"), "fn other() {}\n").unwrap();
    f.app
        .add_project(
            f.root.join("other-repo").to_str().unwrap(),
            "Other",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    assert!(
        resolve("../other-repo/file.rs#L1")
            .is_ok_and(|target| matches!(target, ReferenceTarget::OutsideRepository { .. }))
    );
    symlink(f.root.join("outside.md"), f.root.join("repo/src/linked.md"));
    assert!(resolve("src/linked.md:1").is_err());
}

#[test]
fn stored_messages_render_clickable_citations_without_loading_targets() {
    let f = Fixture::new();
    let draft = f
        .app
        .start_chat_draft(
            &peer_spec_core::conversations::DiscussionOwner::specification(&f.spec),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let body = "payload-contract.md:723,\u{a0}tasks.md:87. `tasks.md:93` [Tasks](tasks.md) [code](src/app.rs#L2) [web](https://example.com) [space](/tmp/space%20name.md#L2) ../other.md:3\n\n```\ntasks.md:5\n```\n\n<img src=x onerror=evil()>";
    let draft = f
        .app
        .save_draft(&draft.id, draft.revision, "References", body)
        .unwrap();
    let receipt = f
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let page = f.app.list_messages(&receipt.conversation_id, 0).unwrap();
    let html = &page[0].html;
    // Citations are scheme-neutral references (REQ-071.2): raw path and line, no host URL.
    assert_eq!(html.matches("<a data-ps-citation=").count(), 7, "{html}");
    assert!(
        html.contains(r#"<a data-ps-citation="tasks.md" data-ps-citation-line="1">Tasks</a>"#),
        "{html}"
    );
    assert!(matches!(
        f.resolve("tasks.md:1").unwrap(),
        ReferenceTarget::Specification { relative_path, start_utf8: 0, .. } if relative_path == "tasks.md"
    ));
    assert!(!html.contains("peerspec-"), "{html}");
    assert!(!html.contains("href="), "{html}");
    for reference in [
        "data-ps-citation=\"payload-contract.md\" data-ps-citation-line=\"723\"",
        "data-ps-citation=\"tasks.md\" data-ps-citation-line=\"93\"",
        "data-ps-citation=\"src/app.rs\" data-ps-citation-line=\"2\"",
        "data-ps-citation=\"/tmp/space name.md\" data-ps-citation-line=\"2\"",
        "data-ps-citation=\"../other.md\" data-ps-citation-line=\"3\"",
    ] {
        assert!(html.contains(reference), "{reference} in {html}");
    }
    assert!(!html.contains("href=\"https:"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("#L5"));
    assert_eq!(page[0].body, body);
}

/// Creates a symbolic link at `link` to `target` (a directory link on Windows when the target
/// is a directory; Windows needs Developer Mode or the symbolic-link privilege).
fn symlink(target: impl AsRef<std::path::Path>, link: impl AsRef<std::path::Path>) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    if target.as_ref().is_dir() {
        std::os::windows::fs::symlink_dir(target, link).unwrap();
    } else {
        std::os::windows::fs::symlink_file(target, link).unwrap();
    }
}
