//! Originals use the same real document, plugin registration and temporary workbench as notes.
use super::*;

const ORIGINAL: &[u8] = b"%PDF-1.7\n\xff\0Original document";

fn write_source(fixture: &mut Fixture, source: &str) {
    fs::write(fixture.source(), source).unwrap();
    fixture.revision = fixture.app.document_revision(&fixture.spec, FILE).unwrap();
}

fn referenced_original() -> (Fixture, String) {
    let mut fixture = Fixture::new(true);
    let digest = files::digest(ORIGINAL);
    write_source(&mut fixture, &format!(r#"{{"original":"{digest}"}}"#));
    (fixture, digest)
}

fn original_path(fixture: &Fixture, digest: &str) -> PathBuf {
    let record = fixture.record();
    let document = record.file_stem().unwrap().to_str().unwrap();
    record.with_file_name(format!("{document}-{digest}.resource"))
}

fn refused(fixture: &Fixture, target: ViewerPrivateTarget<'_>, digest: &str) {
    assert!(fixture.app.read_plugin_resource(target, digest).is_err());
    assert!(
        fixture
            .app
            .save_plugin_resource(target, digest, ORIGINAL)
            .is_err()
    );
}

#[test]
fn identical_bytes_are_immutable_and_visible_only_to_the_canonical_document() {
    let (fixture, digest) = referenced_original();
    let target = fixture.target();
    let app = &fixture.app;
    assert!(
        app.read_plugin_resource(target, &digest)
            .unwrap()
            .is_empty()
    );
    assert!(!fixture.storage().exists());
    let answers = fixture.save(None, Some(ANSWER)).unwrap();
    app.save_plugin_resource(target, &digest, ORIGINAL).unwrap();
    let path = original_path(&fixture, &digest);
    // GetNamedSecurityInfoW needs the extended path prefix for a long Windows temp path.
    let canonical = fs::canonicalize(&path).unwrap();
    assert!(!platform::grants_group_or_other(&canonical).unwrap());
    let identity = || files::identity(&File::open(&path).unwrap()).unwrap();
    let before = identity();
    app.save_plugin_resource(target, &digest, ORIGINAL).unwrap();
    assert_eq!(identity(), before);
    assert_eq!(fixture.get().unwrap(), answers);
    assert_eq!(app.read_plugin_resource(target, &digest).unwrap(), ORIGINAL);
    let alias = format!(".//{FILE}");
    let alternate = ViewerPrivateTarget {
        relative_path: &alias,
        ..target
    };
    assert_eq!(
        app.read_plugin_resource(alternate, &digest).unwrap(),
        ORIGINAL
    );
    let other = "Other.cards.json";
    fs::copy(fixture.source(), fixture.source().with_file_name(other)).unwrap();
    let revision = app.document_revision(&fixture.spec, other).unwrap();
    let second = ViewerPrivateTarget {
        relative_path: other,
        revision: &revision,
        ..target
    };
    assert!(
        app.read_plugin_resource(second, &digest)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn only_valid_bounded_bytes_and_complete_quoted_references_are_accepted() {
    let (mut fixture, digest) = referenced_original();
    assert!(ViewerPrivateTarget::check_resource_size(0).is_err());
    ViewerPrivateTarget::check_resource_size(1).unwrap();
    ViewerPrivateTarget::check_resource_size(32 * 1024 * 1024).unwrap();
    assert!(ViewerPrivateTarget::check_resource_size(32 * 1024 * 1024 + 1).is_err());
    for value in [
        digest.to_uppercase(),
        digest[..63].to_owned(),
        format!("{digest}0"),
        format!("../{digest}"),
        format!("g{}", &digest[1..]),
    ] {
        write_source(&mut fixture, &format!(r#"{{"original":"{value}"}}"#));
        refused(&fixture, fixture.target(), &value);
    }
    for invalid in [
        format!(r#"{{"x":"prefix \"{digest}"}}"#),
        format!(r#"{{"x":"{digest}a"}}"#),
        digest.clone(),
    ] {
        write_source(&mut fixture, &invalid);
        refused(&fixture, fixture.target(), &digest);
    }
    write_source(&mut fixture, &format!(r#"{{"original":"{digest}"}}"#));
    assert!(
        fixture
            .app
            .save_plugin_resource(fixture.target(), &digest, b"different")
            .is_err()
    );
    assert!(
        fixture
            .app
            .save_plugin_resource(fixture.target(), &digest, b"")
            .is_err()
    );
    assert!(!fixture.storage().exists());
}

#[test]
fn stale_documents_replaced_viewers_and_revoked_permissions_deny_even_an_existing_original() {
    let (fixture, digest) = referenced_original();
    let app = &fixture.app;
    let target = fixture.target();
    app.save_plugin_resource(target, &digest, ORIGINAL).unwrap();
    refused(
        &fixture,
        ViewerPrivateTarget {
            checksum: "old-build",
            ..target
        },
        &digest,
    );
    let source = fs::read(fixture.source()).unwrap();
    fs::write(fixture.source(), "{}").unwrap();
    refused(&fixture, target, &digest);
    let revision = app.document_revision(&fixture.spec, FILE).unwrap();
    refused(
        &fixture,
        ViewerPrivateTarget {
            revision: &revision,
            ..target
        },
        &digest,
    );
    fs::write(fixture.source(), source).unwrap();
    app.set_project_trust(&fixture.project, ProjectTrust::Untrusted)
        .unwrap();
    refused(&fixture, target, &digest);
    app.set_project_trust(&fixture.project, ProjectTrust::Trusted)
        .unwrap();
    app.set_plugin_enabled(PLUGIN, false).unwrap();
    refused(&fixture, target, &digest);
    app.set_plugin_enabled(PLUGIN, true).unwrap();
    assert_eq!(app.read_plugin_resource(target, &digest).unwrap(), ORIGINAL);
}

#[test]
fn corrupt_or_linked_originals_cannot_be_read_replaced_or_mistaken_for_absent_data() {
    let (fixture, digest) = referenced_original();
    let target = fixture.target();
    fixture
        .app
        .save_plugin_resource(target, &digest, ORIGINAL)
        .unwrap();
    let path = original_path(&fixture, &digest);
    for corrupt in [b"".as_slice(), b"wrong content"] {
        fs::write(&path, corrupt).unwrap();
        refused(&fixture, target, &digest);
        assert_eq!(fs::read(&path).unwrap(), corrupt);
    }
    fs::write(&path, ORIGINAL).unwrap();
    let outside = fixture.root.join("linked-original");
    fs::hard_link(&path, &outside).unwrap();
    refused(&fixture, target, &digest);
    fs::remove_file(&path).unwrap();
    platform::symlink(&outside, &path).unwrap();
    refused(&fixture, target, &digest);
    assert_eq!(fs::read(&outside).unwrap(), ORIGINAL);
}

#[test]
fn staged_originals_count_towards_their_quota_and_unknown_files_count_towards_both() {
    let (fixture, digest) = referenced_original();
    fixture.save(None, Some(ANSWER)).unwrap();
    let directory = plugin_directory(fixture.app.data_directory(), PLUGIN, false)
        .unwrap()
        .unwrap();
    let original = original_path(&fixture, &digest);
    let resource = original.file_name().unwrap().to_str().unwrap();
    let note = document_name(PLUGIN, &fixture.spec, FILE);
    require_capacity(&directory, resource, RESOURCE_LIMIT).unwrap();
    let stage = original.with_file_name(format!(".{}.{resource}.tmp", Uuid::new_v4()));
    fs::write(&stage, b"x").unwrap();
    assert!(matches!(
        require_capacity(&directory, resource, RESOURCE_LIMIT),
        Err(WorkbenchError::Limit(_))
    ));
    require_capacity(&directory, &note, NOTE_LIMIT).unwrap();
    fs::rename(stage, original.with_file_name("malformed.resource")).unwrap();
    assert!(require_capacity(&directory, &note, NOTE_LIMIT).is_err());
    assert!(require_capacity(&directory, resource, RESOURCE_LIMIT).is_err());
}

#[test]
fn full_original_quota_still_allows_notes_and_reattaching_identical_bytes() {
    let (fixture, digest) = referenced_original();
    let target = fixture.target();
    fixture
        .app
        .save_plugin_resource(target, &digest, ORIGINAL)
        .unwrap();
    let note = fixture.record();
    let document = note.file_stem().unwrap().to_str().unwrap();
    for index in 1..FILES_PER_KIND {
        fs::write(
            note.with_file_name(format!("{document}-{index:064x}.resource")),
            b"x",
        )
        .unwrap();
    }
    let directory = plugin_directory(fixture.app.data_directory(), PLUGIN, false)
        .unwrap()
        .unwrap();
    let another = format!("{document}-{:064x}.resource", 0);
    assert!(matches!(
        require_capacity(&directory, &another, 1),
        Err(WorkbenchError::Limit(_))
    ));
    fixture
        .app
        .save_plugin_resource(target, &digest, ORIGINAL)
        .unwrap();
    fixture.save(None, Some(ANSWER)).unwrap();
    assert_eq!(fixture.get().unwrap().value.as_deref(), Some(ANSWER));
}
