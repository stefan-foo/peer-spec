use super::*;
use crate::Workbench;
use std::os::unix::fs::PermissionsExt;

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
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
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
    let home = Path::new("/Users/example");
    assert_eq!(
        resolve(
            Some("/explicit"),
            Some(OsStr::new("/environment")),
            Some(home)
        )
        .unwrap(),
        PathBuf::from("/explicit")
    );
    assert_eq!(
        resolve(None, Some(OsStr::new("/environment")), Some(home)).unwrap(),
        PathBuf::from("/environment")
    );
    assert_eq!(
        resolve(None, None, Some(home)).unwrap(),
        PathBuf::from("/Users/example/.peerspec")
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
fn only_mounts_flagged_local_are_accepted() {
    let local = libc::MNT_LOCAL as u32;
    assert!(is_local_mount(local));
    assert!(is_local_mount(local | 0x1));
    assert!(!is_local_mount(0));
    assert!(!is_local_mount(!local));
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
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o500)).unwrap();
    let target = parent.join("data");
    let refused = refusal(DataDirectory::acquire(&target, "test"));
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700)).unwrap();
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
    assert_eq!(mode(&created), 0o700);
    assert_eq!(mode(&created.join(LOCK_FILE)), 0o600);
    assert_eq!(mode(&created.join(HOLDER_FILE)), 0o600);
    drop(held);

    let existing = scratch.0.join("existing");
    std::fs::create_dir(&existing).unwrap();
    std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _held = DataDirectory::acquire(&existing, "test").unwrap();
    assert_eq!(mode(&existing), 0o700);
}

#[test]
fn settings_written_through_the_workbench_are_owner_only() {
    let scratch = Scratch::new("settings");
    let directory = scratch.0.join("data");
    let app = Workbench::new(directory.to_str().unwrap()).unwrap();
    app.save_presentation_preferences(crate::preferences::PresentationPreferences::default())
        .unwrap();
    assert_eq!(mode(&directory.join("presentation.json")), 0o600);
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
