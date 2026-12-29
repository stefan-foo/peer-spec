//! Exercise a real extension claim and project trust, without any extension program.
use super::*;
use crate::plugins::package::tests::{TestEntry, manifest_text, zip_of};
use std::fs;
use std::path::PathBuf;

#[path = "private_state/resources_tests.rs"]
mod resources_tests;

const PLUGIN: &str = "private-viewer";
const FILE: &str = "Board.cards.json";
const ANSWER: &str = r#"{ "answer": "private answer", "images": ["data:image/jpeg;base64,/9j/"] }"#;

struct Fixture {
    root: PathBuf,
    app: Workbench,
    project: String,
    spec: String,
    revision: String,
    checksum: String,
}

impl Fixture {
    fn new(opt_in: bool) -> Self {
        let root = std::env::temp_dir().join(format!("peer-private-state-{}", Uuid::new_v4()));
        let project = root.join("project");
        let board = project.join("specs/Board");
        fs::create_dir_all(&board).unwrap();
        fs::write(board.join("README.md"), "# Board\n").unwrap();
        fs::write(board.join(FILE), "{}").unwrap();
        fs::write(board.join("Other.cards.json"), "{}").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let added = app
            .add_project(project.to_str().unwrap(), "Cards", ProjectTrust::Trusted)
            .unwrap();
        let spec = added.catalog.projects[0].specifications[0].id.clone();
        let checksum = Self::install(&app, &root, "1.0.0", opt_in);
        let document = app.read_document(&spec, FILE).unwrap();
        let viewer = document.viewer.unwrap();
        assert_eq!(viewer.private_state, opt_in);
        assert_eq!(viewer.checksum, checksum);
        Self {
            root,
            app,
            project: added.project_id,
            spec,
            revision: document.revision,
            checksum,
        }
    }

    fn install(app: &Workbench, root: &std::path::Path, version: &str, opt_in: bool) -> String {
        let mut manifest = manifest_text(PLUGIN, "Private viewer", version, ".cards.json");
        if opt_in {
            manifest.push_str("private_state = true\n");
        }
        let package = root.join("viewer.zip");
        fs::write(
            &package,
            zip_of(&[
                TestEntry::File("plugin.toml", manifest.as_bytes()),
                TestEntry::File("viewer.html", b"<!doctype html>"),
            ]),
        )
        .unwrap();
        let path = package.to_str().unwrap();
        let preview = app.inspect_plugin_package(path).unwrap();
        assert!(app.install_plugin(path, &preview.checksum).unwrap().enabled);
        preview.checksum
    }

    fn target(&self) -> ViewerPrivateTarget<'_> {
        ViewerPrivateTarget {
            specification_id: &self.spec,
            relative_path: FILE,
            revision: &self.revision,
            plugin_id: PLUGIN,
            checksum: &self.checksum,
            private_installation: None,
        }
    }

    fn get(&self) -> Result<ViewerPrivateState, WorkbenchError> {
        self.app.plugin_private_state(self.target())
    }

    fn save(
        &self,
        expected: Option<&str>,
        value: Option<&str>,
    ) -> Result<ViewerPrivateState, WorkbenchError> {
        self.app
            .save_plugin_private_state(self.target(), expected, value.map(str::to_owned))
    }

    fn storage(&self) -> PathBuf {
        self.app.data_directory().join(PRIVATE_STATE_DIRECTORY)
    }

    fn record(&self) -> PathBuf {
        self.storage()
            .join(plugin_directory_name(PLUGIN))
            .join(document_name(PLUGIN, &self.spec, FILE))
    }

    fn source(&self) -> PathBuf {
        self.root.join("project/specs/Board").join(FILE)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.app.close();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn state_is_private_to_one_document_and_a_clear_invalidates_older_windows() {
    let fixture = Fixture::new(true);
    assert_eq!(
        fixture.get().unwrap(),
        ViewerPrivateState {
            version: None,
            value: None
        }
    );
    assert!(!fixture.storage().exists());
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    assert!(saved.version.is_some());
    assert_eq!(saved.value.as_deref(), Some(ANSWER));
    assert_eq!(fixture.get().unwrap(), saved);
    assert!(!format!("{saved:?}").contains("private answer"));
    assert!(!platform::grants_group_or_other(&fixture.record()).unwrap());
    assert!(!platform::grants_group_or_other(fixture.record().parent().unwrap()).unwrap());
    let other = "Other.cards.json";
    let revision = fixture.app.document_revision(&fixture.spec, other).unwrap();
    let second = fixture
        .app
        .plugin_private_state(ViewerPrivateTarget {
            relative_path: other,
            revision: &revision,
            ..fixture.target()
        })
        .unwrap();
    assert!(second.value.is_none() && second.version.is_none());
    assert!(matches!(
        fixture.save(None, Some("{}")),
        Err(WorkbenchError::Conflict(_))
    ));
    let cleared = fixture.save(saved.version.as_deref(), None).unwrap();
    assert!(cleared.value.is_none() && cleared.version.is_some());
    assert_ne!(cleared.version, saved.version);
    assert_eq!(fixture.get().unwrap(), cleared);
    assert!(matches!(
        fixture.save(saved.version.as_deref(), Some(ANSWER)),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        fixture.save(None, Some(ANSWER)),
        Err(WorkbenchError::Conflict(_))
    ));
    let latest = fixture
        .save(cleared.version.as_deref(), Some("{}"))
        .unwrap();
    assert_eq!(fixture.get().unwrap(), latest);
    assert_eq!(fs::read_to_string(fixture.source()).unwrap(), "{}");
    assert_eq!(
        fs::read_dir(fixture.source().parent().unwrap())
            .unwrap()
            .count(),
        3
    );
}

#[test]
fn path_aliases_share_one_record_and_version() {
    let fixture = Fixture::new(true);
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    let alias = format!(".//{FILE}");
    let alternate = ViewerPrivateTarget {
        relative_path: &alias,
        ..fixture.target()
    };
    let via_alias = fixture.app.plugin_private_state(alternate).unwrap();
    assert_eq!(via_alias, saved);
    assert!(
        fixture
            .app
            .save_plugin_private_state(alternate, None, Some("{}".into()),)
            .is_err()
    );
    assert_eq!(fixture.get().unwrap(), saved);
}

#[test]
fn only_one_simultaneous_save_can_replace_a_version() {
    let fixture = Fixture::new(true);
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    let expected = saved.version.as_deref();
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| fixture.save(expected, Some(r#"{"choice":1}"#)));
        let b = scope.spawn(|| fixture.save(expected, Some(r#"{"choice":2}"#)));
        (a.join().unwrap(), b.join().unwrap())
    });
    let winner = match (a, b) {
        (Ok(saved), Err(WorkbenchError::Conflict(_)))
        | (Err(WorkbenchError::Conflict(_)), Ok(saved)) => saved,
        _ => panic!("expected one successful write and one conflict"),
    };
    assert_eq!(fixture.get().unwrap(), winner);
}

#[test]
fn replacement_revokes_the_old_viewer_but_preserves_its_private_data() {
    let mut fixture = Fixture::new(true);
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    let replacement = Fixture::install(&fixture.app, &fixture.root, "1.1.0", true);
    assert_ne!(fixture.checksum, replacement);

    // Both the displayed source and the original state version are still current.
    assert!(matches!(fixture.get(), Err(WorkbenchError::Conflict(_))));
    assert!(matches!(
        fixture.save(saved.version.as_deref(), None),
        Err(WorkbenchError::Conflict(_))
    ));

    fixture.checksum = replacement;
    assert_eq!(fixture.get().unwrap(), saved);
    fixture.save(saved.version.as_deref(), Some("{}")).unwrap();
}

#[test]
fn changing_source_trust_or_viewer_claim_revokes_access_without_erasing_answers() {
    let fixture = Fixture::new(true);
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    let expected = saved.version.as_deref();
    let refused = || {
        assert!(fixture.get().is_err());
        assert!(fixture.save(expected, None).is_err());
    };
    fs::write(fixture.source(), r#"{"new":true}"#).unwrap();
    refused();
    let updated = fixture.app.document_revision(&fixture.spec, FILE).unwrap();
    assert_eq!(
        fixture
            .app
            .plugin_private_state(ViewerPrivateTarget {
                revision: &updated,
                ..fixture.target()
            })
            .unwrap(),
        saved
    );
    fs::write(fixture.source(), "{}").unwrap();
    fixture
        .app
        .set_project_trust(&fixture.project, ProjectTrust::Untrusted)
        .unwrap();
    let untrusted = fixture.app.read_document(&fixture.spec, FILE).unwrap();
    assert!(!untrusted.viewer.unwrap().private_state);
    refused();
    fixture
        .app
        .set_project_trust(&fixture.project, ProjectTrust::Trusted)
        .unwrap();
    fixture.app.set_plugin_enabled(PLUGIN, false).unwrap();
    refused();
    fixture.app.set_plugin_enabled(PLUGIN, true).unwrap();
    assert_eq!(fixture.get().unwrap(), saved);
}

#[test]
fn missing_opt_in_standalone_files_unclaimed_paths_and_wrong_plugins_fail_closed() {
    let disabled = Fixture::new(false);
    assert!(disabled.get().is_err() && disabled.save(None, Some("{}")).is_err());
    assert!(!disabled.storage().exists());
    let fixture = Fixture::new(true);
    let other = fixture.root.join("standalone");
    fs::create_dir(&other).unwrap();
    fs::write(other.join(FILE), "{}").unwrap();
    let standalone = fixture
        .app
        .open_specification(other.to_str().unwrap())
        .unwrap();
    assert!(
        !fixture
            .app
            .read_document(&standalone.id, FILE)
            .unwrap()
            .viewer
            .unwrap()
            .private_state
    );
    for (specification, path, plugin) in [
        (&standalone.id, FILE, PLUGIN),
        (&fixture.spec, FILE, "other-viewer"),
        (&fixture.spec, "README.md", PLUGIN),
        (&fixture.spec, "../Board/Board.cards.json", PLUGIN),
    ] {
        let target = ViewerPrivateTarget {
            specification_id: specification,
            relative_path: path,
            plugin_id: plugin,
            ..fixture.target()
        };
        assert!(fixture.app.plugin_private_state(target).is_err());
        assert!(
            fixture
                .app
                .save_plugin_private_state(target, None, Some("{}".into()))
                .is_err()
        );
    }
    assert!(!fixture.storage().exists());
}

#[test]
fn an_accepted_read_only_guest_keeps_answers_off_the_replica() {
    let fixture = Fixture::new(true);
    {
        let writer = fixture.app.writer().unwrap();
        writer.store.connection.execute(
            "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,host_label,role,state)
             VALUES(?1,?2,?3,'{}','Host','viewer','active')",
            rusqlite::params![fixture.spec, fixture.project, Uuid::new_v4().to_string()],
        ).unwrap();
    }
    let view = fixture
        .app
        .read_document(&fixture.spec, FILE)
        .unwrap()
        .viewer
        .unwrap();
    assert!(view.private_state && !view.edits);
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    assert_eq!(fixture.get().unwrap(), saved);
    assert_eq!(fs::read_to_string(fixture.source()).unwrap(), "{}");
    for table in ["local_history", "replica_sent"] {
        let count: i64 = fixture
            .app
            .core
            .reads()
            .unwrap()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[test]
fn object_and_size_limits_apply_before_writing_and_corruption_is_never_repaired() {
    let fixture = Fixture::new(true);
    for invalid in ["", "null", "[]", "false", r#"{"missing":}"#] {
        assert!(matches!(
            fixture.save(None, Some(invalid)),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
    let mut at_limit = format!("{{}}{}", " ".repeat(VALUE_LIMIT - 2));
    require_object(&at_limit).unwrap();
    at_limit.push(' ');
    assert!(matches!(
        fixture.save(None, Some(&at_limit)),
        Err(WorkbenchError::Limit(_))
    ));
    assert!(!fixture.storage().exists());
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    for malformed in [
        "broken".to_owned(),
        format!(r#"{{"version":"{}"}}"#, saved.version.as_ref().unwrap()),
        r#"{"version":"invalid","value":null}"#.to_owned(),
        format!(
            r#"{{"version":"{}","value":"[]"}} "#,
            saved.version.as_ref().unwrap()
        ),
    ] {
        fs::write(fixture.record(), &malformed).unwrap();
        assert!(fixture.get().is_err());
        assert!(fixture.save(saved.version.as_deref(), None).is_err());
        assert_eq!(fs::read_to_string(fixture.record()).unwrap(), malformed);
    }
}

#[test]
fn storage_rejects_symlinks_and_hard_links_without_modifying_their_targets() {
    let fixture = Fixture::new(true);
    let outside = fixture.root.join("outside");
    fs::create_dir(&outside).unwrap();
    platform::symlink(&outside, fixture.storage()).unwrap();
    assert!(fixture.get().is_err() && fixture.save(None, Some(ANSWER)).is_err());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    let fixture = Fixture::new(true);
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    let link = fixture.root.join("linked");
    fs::hard_link(fixture.record(), &link).unwrap();
    let before = fs::read(&link).unwrap();
    assert!(fixture.get().is_err() && fixture.save(saved.version.as_deref(), None).is_err());
    assert_eq!(fs::read(&link).unwrap(), before);
    fs::remove_file(fixture.record()).unwrap();
    platform::symlink(&link, fixture.record()).unwrap();
    assert!(fixture.get().is_err() && fixture.save(saved.version.as_deref(), None).is_err());
    assert_eq!(fs::read(&link).unwrap(), before);
}

#[test]
fn uninstall_preserves_recoverable_data_but_a_reinstall_starts_empty() {
    let fixture = Fixture::new(true);
    let saved = fixture.save(None, Some(ANSWER)).unwrap();
    let record = fixture.record();
    let original = fs::read(&record).unwrap();
    let data = fixture.app.data_directory();
    {
        let _writer = fixture.app.writer().unwrap();
        let result = quarantine_on_uninstall(data, PLUGIN, || {
            assert!(!record.exists());
            Err(WorkbenchError::Storage("registry not written".into()))
        });
        assert!(matches!(result, Err(WorkbenchError::Storage(_))));
    }
    assert_eq!(fixture.get().unwrap(), saved);
    assert_eq!(fs::read(&record).unwrap(), original);
    fixture.app.uninstall_plugin(PLUGIN).unwrap();
    assert!(!record.exists());
    let folders = fs::read_dir(fixture.storage())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(folders.len(), 1);
    let backup = folders[0].join(record.file_name().unwrap());
    assert_eq!(fs::read(&backup).unwrap(), original);

    let package = fixture.root.join("viewer.zip");
    let path = package.to_str().unwrap();
    let preview = fixture.app.inspect_plugin_package(path).unwrap();
    assert!(
        fixture
            .app
            .install_plugin(path, &preview.checksum)
            .unwrap()
            .enabled
    );
    // Even a late first autosave with no expected version belongs to the removed installation.
    assert!(fixture.get().is_err());
    assert!(fixture.save(None, Some(ANSWER)).is_err());
    let viewer = fixture
        .app
        .read_document(&fixture.spec, FILE)
        .unwrap()
        .viewer
        .unwrap();
    assert_eq!(viewer.checksum, fixture.checksum);
    assert!(viewer.private_installation.is_some());
    let fresh = ViewerPrivateTarget {
        private_installation: viewer.private_installation.as_deref(),
        ..fixture.target()
    };
    let empty = fixture.app.plugin_private_state(fresh).unwrap();
    assert!(empty.version.is_none() && empty.value.is_none());
    fixture
        .app
        .save_plugin_private_state(fresh, None, Some("{}".into()))
        .unwrap();
    assert_eq!(fs::read(&backup).unwrap(), original);
}

#[test]
fn uninstall_skips_absent_data_and_refuses_a_linked_plugin_directory_before_commit() {
    let fixture = Fixture::new(true);
    let data = fixture.app.data_directory();
    let _writer = fixture.app.writer().unwrap();
    let mut calls = 0;
    quarantine_on_uninstall(data, PLUGIN, || {
        calls += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert!(!fixture.storage().exists());
    fs::create_dir(fixture.storage()).unwrap();
    let outside = fixture.root.join("outside");
    fs::create_dir(&outside).unwrap();
    let link = fixture.storage().join(plugin_directory_name(PLUGIN));
    platform::symlink(&outside, &link).unwrap();
    assert!(
        quarantine_on_uninstall(data, PLUGIN, || panic!("unexpected registry commit")).is_err()
    );
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(outside.is_dir());
}

#[test]
fn quota_charges_other_documents_but_allows_a_replacement_at_capacity() {
    let fixture = Fixture::new(true);
    fixture.save(None, Some(ANSWER)).unwrap();
    let dir = plugin_directory(fixture.app.data_directory(), PLUGIN, false)
        .unwrap()
        .unwrap();
    let name = document_name(PLUGIN, &fixture.spec, FILE);
    require_capacity(&dir, &name, NOTE_LIMIT).unwrap();
    assert!(matches!(
        require_capacity(
            &dir,
            &document_name(PLUGIN, &fixture.spec, "Other.cards.json"),
            NOTE_LIMIT
        ),
        Err(WorkbenchError::Limit(_))
    ));
}
