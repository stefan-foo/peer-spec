//! The canvas picture cache: names, checks, lookup, the stored bytes and eviction by last use
//! (SPEC-024 T6.2, D41, design §20).
use super::*;
use std::time::Duration;

const REVISION: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn temporary() -> PathBuf {
    crate::test_support::non_repository_temp_dir()
        .join(format!("peer-canvas-pictures-{}", uuid::Uuid::new_v4()))
}

fn key(state: Option<&str>) -> ScreenPictureKey {
    ScreenPictureKey {
        specification_id: "spec-1".into(),
        relative_path: "screens/unlock.html".into(),
        dependencies_revision: REVISION.into(),
        state: state.map(str::to_owned),
        width: 393,
        height: 852,
        scripts: true,
    }
}

/// A PNG header of `width` × `height` pixels followed by `padding` bytes: what the cache reads of
/// a picture is its signature and header.
fn png(width: u32, height: u32, padding: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0x12, 0x34, 0x56, 0x78]);
    bytes.resize(bytes.len() + padding, 0);
    bytes
}

/// Each thing a picture shows is part of its name: another revision, state, size or the scripts
/// flag is another picture, and the same key is always the same name.
#[test]
fn every_part_of_the_key_names_another_picture() {
    let base = key(None);
    let name = base.name().unwrap();
    assert!(is_name(&name));
    assert_eq!(key(None).name().unwrap(), name);
    let variants = [
        ScreenPictureKey {
            state: Some("payment-failed".into()),
            ..base.clone()
        },
        ScreenPictureKey {
            dependencies_revision: REVISION.replace('0', "1"),
            ..base.clone()
        },
        ScreenPictureKey {
            width: 394,
            ..base.clone()
        },
        ScreenPictureKey {
            height: 853,
            ..base.clone()
        },
        ScreenPictureKey {
            scripts: false,
            ..base.clone()
        },
        ScreenPictureKey {
            relative_path: "screens/map.html".into(),
            ..base.clone()
        },
    ];
    for variant in variants {
        assert_ne!(variant.name().unwrap(), name, "{variant:?}");
    }
}

#[test]
fn malformed_keys_are_refused() {
    for malformed in [
        ScreenPictureKey {
            dependencies_revision: "not-a-digest".into(),
            ..key(None)
        },
        ScreenPictureKey {
            dependencies_revision: REVISION.to_uppercase(),
            ..key(None)
        },
        ScreenPictureKey {
            relative_path: String::new(),
            ..key(None)
        },
        ScreenPictureKey {
            state: Some(String::new()),
            ..key(None)
        },
        ScreenPictureKey {
            width: 0,
            ..key(None)
        },
        ScreenPictureKey {
            height: 20_001,
            ..key(None)
        },
    ] {
        assert!(
            matches!(malformed.name(), Err(WorkbenchError::InvalidInput(_))),
            "{malformed:?}"
        );
    }
}

/// A canvas view writes only the picture folder of the data directory: a stored picture is found
/// again with its size, served by its name, and replaced by a later capture of the same key.
#[test]
fn a_stored_picture_is_found_again_and_served_by_name() {
    let root = temporary();
    let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
    let keys = [key(None), key(Some("payment-failed"))];
    assert_eq!(app.canvas_pictures(&keys).unwrap(), vec![None, None]);

    let stored = app
        .store_canvas_picture(&keys[1], &png(393, 852, 40))
        .unwrap();
    assert_eq!((stored.width, stored.height), (393, 852));
    assert_eq!(stored.name, keys[1].name().unwrap());
    assert_eq!(
        app.canvas_pictures(&keys).unwrap(),
        vec![None, Some(stored.clone())]
    );
    assert_eq!(
        app.canvas_picture_bytes(&stored.name).unwrap(),
        png(393, 852, 40)
    );
    let folder = root.join("state").join("cache").join("design-pictures");
    assert_eq!(
        fs::read_dir(&folder).unwrap().count(),
        1,
        "no temporary file is left"
    );

    let replaced = app
        .store_canvas_picture(&keys[1], &png(786, 1704, 8))
        .unwrap();
    assert_eq!((replaced.width, replaced.height), (786, 1704));
    assert_eq!(
        app.canvas_picture_bytes(&stored.name).unwrap(),
        png(786, 1704, 8)
    );

    for refused in ["../state", "picture", &REVISION.to_uppercase()] {
        assert!(matches!(
            app.canvas_picture_bytes(refused),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
    assert!(matches!(
        app.canvas_picture_bytes(&keys[0].name().unwrap()),
        Err(WorkbenchError::NotFound(_))
    ));
}

#[test]
fn only_png_and_jpeg_pictures_within_the_image_limit_are_kept() {
    let root = temporary();
    let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
    for refused in [
        b"GIF89a\x01\x00\x01\x00".to_vec(),
        b"\x89PNG\r\n\x1a\nbroken".to_vec(),
        b"<svg/>".to_vec(),
    ] {
        assert!(matches!(
            app.store_canvas_picture(&key(None), &refused),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
    assert!(matches!(
        app.store_canvas_picture(&key(None), &png(10, 10, MAX_IMAGE_BYTES as usize)),
        Err(WorkbenchError::Limit(_))
    ));
    assert_eq!(app.canvas_pictures(&[key(None)]).unwrap(), vec![None]);
}

/// Above the limit the least recently used pictures go first; a picture looked up since is used
/// again, and the one just written is kept whatever its size.
#[test]
fn eviction_removes_the_least_recently_used_pictures_first() {
    let folder = PictureFolder::of(&temporary());
    let names: Vec<String> = (0..4).map(|index| format!("{index:064x}")).collect();
    for name in &names {
        folder.store(name, &png(10, 10, 1_000)).unwrap();
        // Distinct modification times on every file system the tests run on.
        std::thread::sleep(Duration::from_millis(20));
    }
    // The oldest is used again, so the second oldest is now the least recently used.
    assert!(folder.lookup(&names[0]).unwrap().is_some());
    let size = fs::metadata(folder.path.join(&names[0])).unwrap().len();
    folder.evict(&names[3], size * 2).unwrap();
    let kept: Vec<bool> = names
        .iter()
        .map(|name| folder.path.join(name).exists())
        .collect();
    assert_eq!(kept, vec![true, false, false, true]);

    // The picture just written stays even when it alone is above the limit.
    folder.evict(&names[3], 1).unwrap();
    assert!(folder.path.join(&names[3]).exists());
    assert!(!folder.path.join(&names[0]).exists());
}

/// What is in the folder under a picture's name but is not an image is dropped at lookup, so the
/// screen is captured again.
#[test]
fn a_damaged_picture_is_dropped_at_lookup() {
    let folder = PictureFolder::of(&temporary());
    let name = key(None).name().unwrap();
    fs::create_dir_all(&folder.path).unwrap();
    fs::write(folder.path.join(&name), b"not an image").unwrap();
    assert_eq!(folder.lookup(&name).unwrap(), None);
    assert!(!folder.path.join(&name).exists());
}
