use super::*;

fn temporary_directory() -> PathBuf {
    let directory = std::env::temp_dir().join(format!("peer-log-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

#[test]
fn home_folders_become_a_tilde_in_every_spelling_and_only_at_a_path_boundary() {
    let redactor = Redactor::new(Some(Path::new("C:\\Users\\ann")));
    assert_eq!(
        redactor
            .text("opened C:\\Users\\ann\\spec, c:/users/ann/spec and C:\\Users\\annette\\spec"),
        "opened ~\\spec, ~/spec and C:\\Users\\annette\\spec"
    );
    // A root-only home would erase every separator, so it names nothing.
    assert_eq!(Redactor::new(Some(Path::new("/"))).text("/a/b"), "/a/b");
}

#[test]
fn credentials_are_removed_and_identifiers_stay_readable() {
    let redactor = Redactor::new(None);
    let secrets = [
        "Authorization: Bearer abc.def-ghi",
        "retry with api_key=sk-live-0123456789abcdef0123",
        r#"{"password": "hunter2", "ok": 1}"#,
        "token: s3cr3t-value and more",
        "pushed with ghp_0123456789abcdefghijklmnopqrstuvwxyz",
        "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.c2lnbmF0dXJl",
        "digest 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    ];
    for secret in secrets {
        let cleaned = redactor.text(secret);
        assert!(cleaned.contains(REDACTED), "{secret} -> {cleaned}");
        for leaked in [
            "abc.def-ghi",
            "sk-live",
            "hunter2",
            "s3cr3t-value",
            "ghp_0123",
            "eyJhbGci",
            "0123456789abcdef0123456789abcdef",
        ] {
            assert!(!cleaned.contains(leaked), "{leaked} leaked in {cleaned}");
        }
        assert_eq!(redactor.text(&cleaned), cleaned, "redaction is idempotent");
    }
    let readable =
        "run 3f2b8c1e-7d4a-4c1b-9e0a-5a6b7c8d9e0f stopped: token expired in src/agent/stop.rs:97";
    assert_eq!(redactor.text(readable), readable);
}

#[test]
fn an_entry_is_one_bounded_redacted_line() {
    let directory = temporary_directory();
    let log = ApplicationLog::new(&directory);
    let long = "x ".repeat(MESSAGE_LIMIT);
    log.record(
        LogLevel::Warning,
        "agent stop!",
        &format!("first\nsecond\t{long}"),
    )
    .unwrap();
    let files = log.files().unwrap();
    let text = &files[0].text;
    assert_eq!(text.lines().count(), 1);
    let entry = text.lines().next().unwrap();
    assert!(entry.contains(" WARN agentstop first second "), "{entry}");
    assert!(entry.ends_with('…'));
    assert!(entry.chars().count() < MESSAGE_LIMIT + 100);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn rotation_keeps_the_newest_entries_in_two_bounded_files() {
    let directory = temporary_directory();
    let log = ApplicationLog::with_limit(&directory, 600);
    for number in 0..40 {
        log.record(LogLevel::Error, "test", &format!("entry {number:02}"))
            .unwrap();
    }
    let folder = directory.join(LOG_DIRECTORY);
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, [LOG_FILE, PREVIOUS_LOG_FILE]);
    for name in &names {
        assert!(std::fs::metadata(folder.join(name)).unwrap().len() <= 600);
    }
    let files = log.files().unwrap();
    assert_eq!(
        files.iter().map(|file| file.file_name).collect::<Vec<_>>(),
        [PREVIOUS_LOG_FILE, LOG_FILE]
    );
    let all: String = files.iter().map(|file| file.text.as_str()).collect();
    assert!(all.contains("entry 39"));
    assert!(!all.contains("entry 00"), "the oldest entries rotated away");
    let numbers: Vec<u32> = all
        .lines()
        .map(|line| line.rsplit(' ').next().unwrap().parse().unwrap())
        .collect();
    assert!(numbers.windows(2).all(|pair| pair[1] == pair[0] + 1));
    std::fs::remove_dir_all(directory).unwrap();
}
