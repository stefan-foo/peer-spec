//! Installation of each entry kind (SPEC-016 T4, DD-06, REQ-104): added files with their new
//! folders, deleted files moved aside and settled, the `Deleted` → `Added` order that lets a
//! case-only rename work, and verification by kind. `Added` and `Deleted` use the same steps on
//! every platform, so these tests run on the exchange path (macOS) and the move-aside path
//! (Windows) alike.
use crate::files;
use crate::journal::{Phase, StepKind, faults};
use crate::review::test_support::ProposalFixture as Fixture;
use crate::review::*;

const ORIGINAL_README: &str = "# Original\r\nCafé 🚀\r\n";
const ORIGINAL_RULES: &str = "enabled: false\n";

fn spec(fixture: &Fixture, path: &str) -> std::path::PathBuf {
    fixture.root.join("spec").join(path)
}

fn read(fixture: &Fixture, path: &str) -> String {
    std::fs::read_to_string(spec(fixture, path)).unwrap()
}

/// The journal rows of `kind` for `path`, as their observed JSON.
fn rows(fixture: &Fixture, kind: StepKind, path: &str) -> Vec<String> {
    let database = fixture.database();
    let mut query = database
        .prepare("SELECT observed FROM operation_steps WHERE kind=?1 AND relative_path=?2 ORDER BY sequence")
        .unwrap();
    query
        .query_map([kind.name(), path], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<String>, _>>()
        .unwrap()
}

/// The sequence of the first row of `kind` for `path`.
fn sequence(fixture: &Fixture, kind: StepKind, path: &str) -> i64 {
    fixture
        .database()
        .query_row(
            "SELECT min(sequence) FROM operation_steps WHERE kind=?1 AND relative_path=?2",
            [kind.name(), path],
            |row| row.get(0),
        )
        .unwrap()
}

/// The private staging folder is gone and the operation journaled `Settled`.
fn assert_settled(fixture: &Fixture) {
    let container = spec(fixture, ".peer-spec");
    if container.exists() {
        assert_eq!(std::fs::read_dir(container).unwrap().count(), 0);
    }
    assert_eq!(
        fixture
            .database()
            .query_row(
                "SELECT count(*) FROM operation_steps WHERE kind='Settled'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn added_files_are_installed_with_new_parent_folders() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::create_dir_all(workspace.join("adrs/accepted")).unwrap();
        std::fs::write(workspace.join("adrs/accepted/004-x.md"), "# ADR 4\n").unwrap();
        std::fs::write(workspace.join("notes.md"), "# Notes\n").unwrap();
    });
    let accepted = fixture.accept(&app, &proposal).unwrap();
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert_eq!(read(&fixture, "adrs/accepted/004-x.md"), "# ADR 4\n");
    assert_eq!(read(&fixture, "notes.md"), "# Notes\n");
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    // Each missing folder was created under its own journaled step, outermost first.
    assert!(
        sequence(&fixture, StepKind::FolderCreated, "adrs")
            < sequence(&fixture, StepKind::FolderIntent, "adrs/accepted")
    );
    assert_eq!(
        rows(&fixture, StepKind::FolderCreated, "adrs/accepted").len(),
        1
    );
    assert!(rows(&fixture, StepKind::FolderIntent, "notes.md").is_empty());
    // An added target was reserved as absent and verified with its bytes.
    assert_eq!(rows(&fixture, StepKind::Reserved, "notes.md"), ["{}"]);
    assert_eq!(
        rows(&fixture, StepKind::Verified, "notes.md"),
        [format!(r#"{{"digest":"{}"}}"#, files::digest(b"# Notes\n"))]
    );
    // The installed file takes its folder's access, not the private staging folder's.
    assert_eq!(
        crate::platform::fixtures::access_mode(&spec(&fixture, "notes.md")),
        crate::platform::fixtures::access_mode(&spec(&fixture, "README.md"))
    );
    assert_settled(&fixture);
}

#[test]
fn deleted_files_are_moved_aside_and_settled() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    assert_eq!(proposal.files[0].kind, EntryKind::Deleted);
    let accepted = fixture.accept(&app, &proposal).unwrap();
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert!(!spec(&fixture, "rules.yaml").exists());
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    // Moved aside with the no-replace rename on every platform, never through the exchange.
    assert_eq!(
        rows(&fixture, StepKind::OriginalMoved, "rules.yaml").len(),
        1
    );
    assert!(rows(&fixture, StepKind::SwapIntent, "rules.yaml").is_empty());
    assert!(rows(&fixture, StepKind::StageIntent, "rules.yaml").is_empty());
    // Verified as absent: no digest.
    assert_eq!(rows(&fixture, StepKind::Verified, "rules.yaml"), ["{}"]);
    // Settlement removed the moved-aside original with the staging folder.
    assert_settled(&fixture);
}

#[test]
fn deleted_before_added_allows_a_case_only_rename() {
    let fixture = Fixture::new();
    let root = files::open_root(&fixture.root.join("spec"), None).unwrap();
    if files::name_case(&root).unwrap() != crate::platform::NameCase::Insensitive {
        // Only a case-insensitive folder (NTFS, APFS by default) needs the order.
        return;
    }
    drop(root);
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::rename(workspace.join("README.md"), workspace.join("Readme.md")).unwrap();
    });
    let kinds: Vec<_> = proposal
        .files
        .iter()
        .map(|file| (file.relative_path.as_str(), file.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("README.md", EntryKind::Deleted),
            ("Readme.md", EntryKind::Added)
        ]
    );
    // The new name opens the old file, which the same proposal deletes: not a conflict.
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(preview.acceptance_diagnostic, None);
    fixture.accept(&app, &proposal).unwrap();
    let names: Vec<String> = std::fs::read_dir(fixture.root.join("spec"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".md"))
        .collect();
    assert_eq!(names, ["Readme.md"]);
    assert_eq!(read(&fixture, "Readme.md"), ORIGINAL_README);
    assert!(
        sequence(&fixture, StepKind::OriginalMoved, "README.md")
            < sequence(&fixture, StepKind::InstallIntent, "Readme.md")
    );
    assert_settled(&fixture);
}

/// Verification judges each file by its kind's end state: a crash just before settlement is
/// `Applied` when every file is as expected, and needs a decision when a deleted target is back
/// or an added file was edited.
#[test]
fn verification_judges_each_kind() {
    for tamper in [false, true] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let proposal = fixture.propose_workspace(&app, |workspace| {
            std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
            std::fs::write(workspace.join("README.md"), "# Revised\r\n").unwrap();
            std::fs::write(workspace.join("notes.md"), "# Notes\n").unwrap();
        });
        let crash = faults::arm(
            app.data_directory(),
            StepKind::Verified,
            Phase::BeforeRecord,
            1,
        );
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fixture.accept(&app, &proposal)
            }))
            .is_err()
        );
        assert!(crash.fired());
        drop(app);
        if tamper {
            std::fs::write(spec(&fixture, "rules.yaml"), ORIGINAL_RULES).unwrap();
            std::fs::write(spec(&fixture, "notes.md"), "# Edited\n").unwrap();
        }
        let app = fixture.app();
        let summary = app
            .read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary;
        if !tamper {
            assert_eq!(summary.status, ProposalStatus::Accepted);
            assert!(!spec(&fixture, "rules.yaml").exists());
            assert_settled(&fixture);
            continue;
        }
        assert_eq!(
            summary.operation_status,
            Some(SourceOperationStatus::RecoveryRequired)
        );
        let diagnostic = summary.diagnostic.unwrap();
        assert!(
            diagnostic.contains("Changed since installation"),
            "{diagnostic}"
        );
        assert!(diagnostic.contains("rules.yaml ("), "{diagnostic}");
        assert!(diagnostic.contains("notes.md ("), "{diagnostic}");
        assert!(!diagnostic.contains("README.md ("), "{diagnostic}");
    }
}
