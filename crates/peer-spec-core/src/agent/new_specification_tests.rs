//! Reading the creation a project turn left in its `new-specification` folder (SPEC-026 D2):
//! one folder, ignored entries, several folders and an unchanged Pending creation.
use super::*;
use crate::Cancellation;
use crate::review::ProposalOrigin;
use crate::review::creation::{CreationFile, CreationProposalStatus, CreationProposalSummary};

fn folder() -> PathBuf {
    let folder = crate::test_support::non_repository_temp_dir().join(format!(
        "peer-spec-new-specification-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn write(folder: &Path, path: &str, bytes: &[u8]) {
    let target = folder.join(path);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(target, bytes).unwrap();
}

fn roots() -> Vec<String> {
    vec![".specs".into(), "docs/specs".into()]
}

fn read_folder(folder: &Path, pending: Option<&CreationProposal>) -> Found {
    read(folder, &roots(), pending, &Cancellation::new()).unwrap()
}

fn reasons(found: &Found) -> Vec<(String, ExcludedReason)> {
    let mut reasons: Vec<_> = found
        .excluded
        .iter()
        .map(|file| (file.relative_path.clone(), file.reason))
        .collect();
    reasons.sort_by(|a, b| a.0.cmp(&b.0));
    reasons
}

/// A Pending creation of `files` at `.specs/<folder>`.
fn pending(folder: &str, files: &[(&str, &str)]) -> CreationProposal {
    CreationProposal {
        summary: CreationProposalSummary {
            ordinal: 1,
            proposal_id: uuid::Uuid::new_v4().to_string(),
            predecessor_id: None,
            conversation_id: uuid::Uuid::new_v4().to_string(),
            project_id: uuid::Uuid::new_v4().to_string(),
            origin: ProposalOrigin::LocalRun {
                run_id: uuid::Uuid::new_v4().to_string(),
            },
            rationale: "First".into(),
            title: "Exports".into(),
            root: ".specs".into(),
            folder: folder.into(),
            group_digest: String::new(),
            after_message_id: None,
            status: CreationProposalStatus::Pending,
            specification_id: None,
            decided_at: None,
        },
        project_identity: String::new(),
        parents: Vec::new(),
        files: files
            .iter()
            .map(|(path, source)| CreationFile {
                relative_path: (*path).into(),
                digest: files::digest(source.as_bytes()),
                size: source.len(),
            })
            .collect(),
    }
}

#[test]
fn one_folder_under_a_root_is_the_creation() {
    let folder = folder();
    write(
        &folder,
        "docs/specs/Exports/requirements.md",
        b"# Export reports\n",
    );
    write(
        &folder,
        "docs/specs/Exports/adrs/ADR-001.md",
        b"# Decision\n",
    );
    let found = read_folder(&folder, None);
    let creation = found.creation.expect("a creation");
    assert_eq!(creation.root, "docs/specs", "the longest matching root");
    assert_eq!(creation.folder, "Exports");
    assert_eq!(
        creation.files,
        vec![
            ("adrs/ADR-001.md".to_owned(), "# Decision\n".to_owned()),
            (
                "requirements.md".to_owned(),
                "# Export reports\n".to_owned()
            ),
        ]
    );
    assert_eq!(creation.title(), "Export reports");
    assert!(found.excluded.is_empty(), "{:?}", found.excluded);
}

#[test]
fn entries_outside_a_folder_or_not_text_are_ignored_and_named() {
    let folder = folder();
    write(
        &folder,
        ".specs/Exports/design.md",
        b"Design without a heading\n",
    );
    write(
        &folder,
        ".specs/Exports/logo.png",
        &[0x89, b'P', b'N', b'G'],
    );
    write(&folder, ".specs/Exports/broken.md", &[0xff, 0xfe, 0x00]);
    write(&folder, ".specs/Exports/mockup.html", b"<h1>Mockup</h1>\n");
    write(&folder, ".specs/loose.md", b"# Loose\n");
    write(&folder, "notes.md", b"# Notes\n");
    let found = read_folder(&folder, None);
    let creation = found.creation.as_ref().expect("a creation");
    assert_eq!(creation.files.len(), 1);
    assert_eq!(creation.title(), "Exports", "no heading: the folder name");
    assert_eq!(
        reasons(&found),
        vec![
            (
                ".specs/Exports/broken.md".to_owned(),
                ExcludedReason::NotText
            ),
            (
                ".specs/Exports/logo.png".to_owned(),
                ExcludedReason::NotText
            ),
            (
                ".specs/Exports/mockup.html".to_owned(),
                ExcludedReason::NotText
            ),
            (
                ".specs/loose.md".to_owned(),
                ExcludedReason::OutsideCreationFolder
            ),
            ("notes.md".to_owned(), ExcludedReason::OutsideCreationFolder),
        ]
    );
}

#[test]
fn several_folders_keep_the_pending_one_or_propose_none() {
    let folder = folder();
    write(
        &folder,
        ".specs/Exports/requirements.md",
        b"# Exports, revised\n",
    );
    write(&folder, ".specs/Imports/requirements.md", b"# Imports\n");
    let held = pending("Exports", &[("requirements.md", "# Exports\n")]);
    let found = read_folder(&folder, Some(&held));
    let creation = found
        .creation
        .as_ref()
        .expect("the Pending folder's revision");
    assert_eq!(creation.folder, "Exports");
    assert_eq!(
        reasons(&found),
        vec![(
            ".specs/Imports/requirements.md".to_owned(),
            ExcludedReason::OutsideCreationFolder
        )]
    );

    let found = read_folder(&folder, None);
    assert!(
        found.creation.is_none(),
        "no Pending creation names the folder"
    );
    assert_eq!(found.excluded.len(), 2);
}

#[test]
fn an_unchanged_pending_creation_is_not_proposed_again() {
    let folder = folder();
    write(&folder, ".specs/Exports/requirements.md", b"# Exports\n");
    let held = pending("Exports", &[("requirements.md", "# Exports\n")]);
    assert!(read_folder(&folder, Some(&held)).creation.is_none());

    write(&folder, ".specs/Exports/design.md", b"# Design\n");
    let revised = read_folder(&folder, Some(&held))
        .creation
        .expect("a revision");
    assert_eq!(revised.files.len(), 2);
}

#[test]
fn a_missing_folder_holds_no_creation() {
    let found = read_folder(&folder().join("absent"), None);
    assert!(found.creation.is_none());
    assert!(found.excluded.is_empty());
}
