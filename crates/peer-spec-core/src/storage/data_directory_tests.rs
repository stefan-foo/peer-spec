use super::*;
use crate::Workbench;
use crate::platform::fixtures;

/// A disposable directory removed on drop; permissions are restored first so cleanup succeeds.
struct Scratch(PathBuf);
impl Scratch {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "peer-data-directory-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = platform::set_access_mode(&self.0, AccessMode::OWNER_ONLY_DIRECTORY);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &Path) -> AccessMode {
    fixtures::access_mode(path)
}

fn refusal(result: Result<impl Sized, WorkbenchError>) -> StoreRefusal {
    match result {
        Err(WorkbenchError::StoreRefused(refusal)) => refusal,
        Err(error) => panic!("expected a store refusal, got {error}"),
        Ok(_) => panic!("expected a store refusal, got success"),
    }
}

#[test]
fn resolution_prefers_explicit_then_environment_then_home() {
    let a = crate::test_support::absolute;
    let home = a("/Users/example");
    let home = Path::new(&home);
    assert_eq!(
        resolve(
            Some(&a("/explicit")),
            Some(OsStr::new(&a("/environment"))),
            Some(home)
        )
        .unwrap(),
        PathBuf::from(a("/explicit"))
    );
    assert_eq!(
        resolve(None, Some(OsStr::new(&a("/environment"))), Some(home)).unwrap(),
        PathBuf::from(a("/environment"))
    );
    assert_eq!(
        resolve(None, None, Some(home)).unwrap(),
        PathBuf::from(a("/Users/example/.peerspec"))
    );
}

#[test]
fn empty_relative_or_homeless_resolution_is_refused_without_fallback() {
    let home = Path::new("/Users/example");
    assert!(matches!(
        resolve(Some(""), None, Some(home)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        resolve(None, Some(OsStr::new("")), Some(home)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        resolve(Some("relative/data"), None, Some(home)),
        Err(WorkbenchError::InvalidInput(message)) if message.contains("relative/data")
    ));
    assert!(matches!(
        resolve(None, None, None),
        Err(WorkbenchError::Unavailable(_))
    ));
}

#[test]
fn cloud_provider_roots_are_recognized_under_home_only() {
    let home = Path::new("/Users/example");
    assert!(is_in_cloud_provider_root(
        Path::new("/Users/example/Library/CloudStorage/Dropbox/peer"),
        home
    ));
    assert!(is_in_cloud_provider_root(
        Path::new("/Users/example/Library/Mobile Documents/com~apple~CloudDocs/peer"),
        home
    ));
    assert!(!is_in_cloud_provider_root(
        Path::new("/Users/example/.peerspec"),
        home
    ));
    assert!(!is_in_cloud_provider_root(
        Path::new("/Users/other/Library/CloudStorage/peer"),
        home
    ));
}

/// The project warning uses the data directory's cloud rule (DR-24): a local folder, also one
/// that no longer exists, is not synced; where OneDrive is configured, as on the development
/// host, a folder below its root is, also when it is missing. Only attributes are read.
#[test]
fn project_folders_are_judged_by_the_data_directory_cloud_rule() {
    let scratch = Scratch::new("cloud-folder");
    assert!(!is_cloud_synced_folder(&scratch.0).unwrap());
    assert!(!is_cloud_synced_folder(&scratch.0.join("missing/child")).unwrap());
    // Only Windows' OneDrive client sets this variable.
    if let Some(root) = std::env::var_os("OneDrive").filter(|root| !root.is_empty()) {
        let missing = Path::new(&root).join(format!("peer-missing-{}", uuid::Uuid::new_v4()));
        assert!(is_cloud_synced_folder(&missing).unwrap());
    }
}

#[test]
fn cloud_root_override_is_refused_before_anything_is_created() {
    let scratch = Scratch::new("cloud");
    let home = scratch.0.join("home");
    std::fs::create_dir_all(home.join("Library/CloudStorage/Provider")).unwrap();
    let target = home.join("Library/CloudStorage/Provider/peer-data");
    assert_eq!(
        refusal(DataDirectory::acquire_with_home(
            &target,
            "test",
            Some(&home)
        )),
        StoreRefusal::CloudProviderRoot {
            path: target.to_string_lossy().into_owned()
        }
    );
    assert!(!target.exists());
}

#[test]
fn unwritable_override_is_refused_naming_the_path() {
    let scratch = Scratch::new("unwritable");
    let parent = scratch.0.join("read-only");
    std::fs::create_dir(&parent).unwrap();
    platform::set_access_mode(&parent, AccessMode::OWNER_READ_EXECUTE).unwrap();
    let target = parent.join("data");
    let refused = refusal(DataDirectory::acquire(&target, "test"));
    platform::set_access_mode(&parent, AccessMode::OWNER_ONLY_DIRECTORY).unwrap();
    assert!(
        matches!(&refused, StoreRefusal::NotWritable { path, .. } if *path == target.to_string_lossy()),
        "{refused:?}"
    );
    assert!(!target.exists());
}

#[test]
fn directory_and_ownership_records_are_owner_only() {
    let scratch = Scratch::new("modes");
    let created = scratch.0.join("nested/data");
    let held = DataDirectory::acquire(&created, "test").unwrap();
    assert_eq!(mode(&created), AccessMode::OWNER_ONLY_DIRECTORY);
    assert_eq!(mode(&created.join(LOCK_FILE)), AccessMode::OWNER_READ_WRITE);
    assert_eq!(
        mode(&created.join(HOLDER_FILE)),
        AccessMode::OWNER_READ_WRITE
    );
    drop(held);

    let existing = scratch.0.join("existing");
    std::fs::create_dir(&existing).unwrap();
    platform::set_access_mode(&existing, AccessMode::SHARED_DIRECTORY).unwrap();
    let _held = DataDirectory::acquire(&existing, "test").unwrap();
    assert_eq!(mode(&existing), AccessMode::OWNER_ONLY_DIRECTORY);
}

#[test]
fn settings_written_through_the_workbench_are_owner_only() {
    let scratch = Scratch::new("settings");
    let directory = scratch.0.join("data");
    let app = Workbench::new(directory.to_str().unwrap()).unwrap();
    app.save_presentation_preferences(crate::preferences::PresentationPreferences::default())
        .unwrap();
    assert_eq!(
        mode(&directory.join("presentation.json")),
        AccessMode::OWNER_READ_WRITE
    );
}

#[test]
fn second_open_reports_the_holder_and_creates_no_database() {
    let scratch = Scratch::new("in-use");
    let directory = scratch.0.join("data");
    let _held = DataDirectory::acquire(&directory, "First interface").unwrap();
    let refused = refusal(Workbench::new(directory.to_str().unwrap()));
    let StoreRefusal::InUse { path, holder } = refused else {
        panic!("expected InUse, got {refused:?}");
    };
    assert_eq!(path, directory.to_string_lossy());
    let holder = holder.expect("a readable holder record");
    assert_eq!(holder.interface, "First interface");
    assert_eq!(holder.process_id, std::process::id());
    assert!(holder.started_at.ends_with('Z'));
    assert!(!directory.join("workbench.sqlite").exists());
}

#[test]
fn unreadable_holder_is_reported_as_unknown() {
    let scratch = Scratch::new("unknown-holder");
    let directory = scratch.0.join("data");
    let _held = DataDirectory::acquire(&directory, "test").unwrap();
    std::fs::write(directory.join(HOLDER_FILE), b"not json").unwrap();
    assert_eq!(
        refusal(DataDirectory::acquire(&directory, "second")),
        StoreRefusal::InUse {
            path: directory.to_string_lossy().into_owned(),
            holder: None
        }
    );
}

#[test]
fn concurrent_opens_admit_exactly_one_workbench() {
    let scratch = Scratch::new("race");
    let directory = scratch.0.join("data");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let workers: Vec<_> = (0..2)
        .map(|_| {
            let barrier = barrier.clone();
            let directory = directory.clone();
            std::thread::spawn(move || {
                barrier.wait();
                Workbench::new(directory.to_str().unwrap())
            })
        })
        .collect();
    let results: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert!(results.iter().any(|result| matches!(
        result,
        Err(WorkbenchError::StoreRefused(StoreRefusal::InUse { .. }))
    )));
}

#[test]
fn an_opener_during_start_fresh_takes_neither_directory() {
    let scratch = Scratch::new("start-fresh-race");
    let directory = scratch.0.join("data");
    let held = DataDirectory::acquire_for_start_fresh(&directory, "Start fresh").unwrap();
    let archived = held.archive(UNIX_EPOCH).unwrap();
    assert!(!directory.exists());
    if platform::HELD_DIRECTORY_RENAME == HeldDirectoryRename::AfterClosingHandles {
        // The sibling lock refuses the opener before it creates or locks anything.
        assert!(matches!(
            refusal(DataDirectory::acquire(&directory, "second")),
            StoreRefusal::InUse { .. }
        ));
        assert!(!directory.exists());
    }
    let replacement = archived.acquire_replacement("Start fresh").unwrap();
    drop(archived);
    assert!(matches!(
        refusal(DataDirectory::acquire(&directory, "second")),
        StoreRefusal::InUse { holder: Some(holder), .. } if holder.interface == "Start fresh"
    ));
    drop(replacement);
    drop(DataDirectory::acquire(&directory, "second").unwrap());
}

#[test]
fn a_failed_archive_rename_leaves_the_directory_in_place() {
    let scratch = Scratch::new("archive-blocked");
    let directory = scratch.0.join("data");
    let held = DataDirectory::acquire_for_start_fresh(&directory, "test").unwrap();
    // An entry with the archive's name already exists, so the no-replace rename is refused.
    let blocking = scratch
        .0
        .join(archive_name(OsStr::new("data"), UNIX_EPOCH).unwrap());
    std::fs::create_dir(&blocking).unwrap();
    let Err(WorkbenchError::Io(message)) = held.archive(UNIX_EPOCH) else {
        panic!("the archive rename must fail");
    };
    assert!(message.contains("left unchanged"), "{message}");
    assert!(directory.join(LOCK_FILE).exists());
    assert_eq!(std::fs::read_dir(&blocking).unwrap().count(), 0);
    // The failed attempt released everything: the directory opens normally.
    drop(DataDirectory::acquire(&directory, "test").unwrap());
}

#[test]
fn archiving_needs_a_start_fresh_acquisition_where_handles_must_close() {
    let scratch = Scratch::new("archive-plain");
    let directory = scratch.0.join("data");
    let held = DataDirectory::acquire(&directory, "test").unwrap();
    let result = held.archive(UNIX_EPOCH);
    match platform::HELD_DIRECTORY_RENAME {
        HeldDirectoryRename::WhileOpen => assert!(result.is_ok()),
        HeldDirectoryRename::AfterClosingHandles => {
            assert!(matches!(result, Err(WorkbenchError::Conflict(_))));
            assert!(directory.join(LOCK_FILE).exists());
        }
    }
}

/// Runs only where OneDrive is configured, as on the Windows development host.
#[test]
fn a_directory_inside_a_configured_onedrive_root_is_refused() {
    let Some(root) = std::env::var_os("OneDrive").filter(|root| !root.is_empty()) else {
        return;
    };
    let root = PathBuf::from(root);
    if !root.is_dir() {
        return;
    }
    let target = root.join(format!("peer-data-{}", uuid::Uuid::new_v4()));
    assert_eq!(
        refusal(DataDirectory::acquire_with_home(&target, "test", None)),
        StoreRefusal::CloudProviderRoot {
            path: target.to_string_lossy().into_owned()
        }
    );
    assert!(!target.exists());
}

#[test]
fn utc_fields_follow_the_gregorian_calendar() {
    assert_eq!(utc_fields(0), (1970, 1, 1, 0, 0, 0));
    assert_eq!(utc_fields(951_782_400), (2000, 2, 29, 0, 0, 0));
    assert_eq!(utc_fields(1_700_000_000), (2023, 11, 14, 22, 13, 20));
    assert_eq!(
        archive_name(
            OsStr::new(".peerspec"),
            UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)
        )
        .unwrap(),
        OsString::from(".peerspec-archived-20231114-221320")
    );
}
