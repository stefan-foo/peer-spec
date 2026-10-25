use super::*;
use std::io::Write;
use zip::write::SimpleFileOptions;

/// One entry of a test package.
pub(crate) enum TestEntry<'a> {
    File(&'a str, &'a [u8]),
    Directory(&'a str),
    Symlink(&'a str, &'a str),
}

/// A deflated zip of `entries`, built with the zip crate like a real package.
pub(crate) fn zip_of(entries: &[TestEntry<'_>]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for entry in entries {
        match entry {
            TestEntry::File(name, bytes) => {
                writer.start_file(*name, options).unwrap();
                writer.write_all(bytes).unwrap();
            }
            TestEntry::Directory(name) => writer.add_directory(*name, options).unwrap(),
            TestEntry::Symlink(name, target) => {
                writer.add_symlink(*name, *target, options).unwrap()
            }
        }
    }
    writer.finish().unwrap().into_inner()
}

/// The manifest of a view extension `id` at `version` claiming `suffix` with `viewer.html`.
pub(crate) fn manifest_text(id: &str, name: &str, version: &str, suffix: &str) -> String {
    format!(
        "schema_version = 1\nid = \"{id}\"\nname = \"{name}\"\nversion = \"{version}\"\npublisher = \"Tests\"\nkind = \"view\"\n\n[[contributes.viewers]]\nsuffix = \"{suffix}\"\nentry = \"viewer.html\"\n"
    )
}

fn hello() -> String {
    manifest_text("hello-viewer", "Hello viewer", "1.0.0", ".hello.json")
}

fn refusal(bytes: Vec<u8>) -> WorkbenchError {
    match Package::from_bytes(bytes) {
        Ok(_) => panic!("the package was accepted"),
        Err(error) => error,
    }
}

#[test]
fn a_package_is_checksummed_and_extracted() {
    let manifest = hello();
    let bytes = zip_of(&[
        TestEntry::File("plugin.toml", manifest.as_bytes()),
        TestEntry::Directory("assets/"),
        TestEntry::File("assets/viewer.js", b"console.log(1)"),
        TestEntry::File("viewer.html", b"<!doctype html>"),
    ]);
    let checksum = crate::files::digest(&bytes);
    let package = Package::from_bytes(bytes).unwrap();
    assert_eq!(package.checksum, checksum);
    assert_eq!(package.manifest.id, "hello-viewer");
    let destination = std::env::temp_dir().join(format!("peer-package-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&destination).unwrap();
    package.extract(&destination).unwrap();
    assert_eq!(
        std::fs::read(destination.join("assets/viewer.js")).unwrap(),
        b"console.log(1)"
    );
    assert_eq!(
        std::fs::read(destination.join("viewer.html")).unwrap(),
        b"<!doctype html>"
    );
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn traversal_absolute_drive_and_backslash_entries_are_refused() {
    let manifest = hello();
    for name in [
        "../evil.html",
        "/etc/evil",
        "C:/evil.html",
        "assets\\evil.js",
        "a/../../evil",
        "a//b",
        "./a",
        // Names Windows cannot create, so a package installs the same everywhere.
        "aux.js",
        "assets/CON",
        "Com1.txt",
        "lpt9",
        "viewer.html.",
        "assets /x.js",
        "what?.js",
        "a|b.css",
    ] {
        let error = refusal(zip_of(&[
            TestEntry::File("plugin.toml", manifest.as_bytes()),
            TestEntry::File("viewer.html", b"x"),
            TestEntry::File(name, b"x"),
        ]));
        assert!(
            matches!(&error, WorkbenchError::InvalidInput(message) if message.contains("is refused")),
            "{name}: {error:?}"
        );
    }
}

#[test]
fn symlink_entries_are_refused() {
    let manifest = hello();
    let error = refusal(zip_of(&[
        TestEntry::File("plugin.toml", manifest.as_bytes()),
        TestEntry::File("viewer.html", b"x"),
        TestEntry::Symlink("data", "/etc/passwd"),
    ]));
    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message.contains("symbolic link")),
        "{error:?}"
    );
}

#[test]
fn the_entry_limit_is_enforced() {
    let manifest = hello();
    let names: Vec<String> = (0..ENTRY_LIMIT).map(|index| format!("d{index}/")).collect();
    let mut entries = vec![
        TestEntry::File("plugin.toml", manifest.as_bytes()),
        TestEntry::File("viewer.html", b"x"),
    ];
    entries.extend(names.iter().map(|name| TestEntry::Directory(name)));
    let error = refusal(zip_of(&entries));
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error:?}");
}

#[test]
fn a_package_needs_its_manifest_and_viewer_entries() {
    let error = refusal(zip_of(&[TestEntry::File("viewer.html", b"x")]));
    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message.contains("no plugin.toml")),
        "{error:?}"
    );
    let manifest = hello();
    let error = refusal(zip_of(&[TestEntry::File(
        "plugin.toml",
        manifest.as_bytes(),
    )]));
    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message.contains("viewer.html is not in the package")),
        "{error:?}"
    );
    let error = refusal(zip_of(&[
        TestEntry::File("plugin.toml", manifest.as_bytes()),
        TestEntry::File("viewer.html", b"x"),
        TestEntry::File("Viewer.HTML", b"y"),
    ]));
    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message.contains("two entries")),
        "{error:?}"
    );
    let error = refusal(b"not a zip".to_vec());
    assert!(
        matches!(error, WorkbenchError::InvalidInput(_)),
        "{error:?}"
    );
}
