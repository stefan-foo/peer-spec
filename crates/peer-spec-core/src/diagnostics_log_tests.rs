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
fn quoted_credentials_are_removed_as_a_whole_from_text_and_structured_diagnostics() {
    let redactor = Redactor::new(None);
    for (input, expected) in [
        (
            r#"failed: {"password": "two words! \"quoted\" \\tail", "token_count": 37}"#,
            r#"failed: {"password": "[redacted]", "token_count": 37}"#,
        ),
        (
            r#"API_KEY = 'punctuation, spaces and \'quotes\'' retry"#,
            "API_KEY = '[redacted]' retry",
        ),
        (r#"token="incomplete value"#, r#"token="[redacted]"#),
    ] {
        assert_eq!(redactor.entry_text(input), expected);
        assert_eq!(redactor.text(expected), expected);
    }
    for separator in ["\n", "\r\n", "\t"] {
        let input = format!("Bearer{separator}example-value");
        assert_eq!(
            redactor.text(&input),
            format!("Bearer{separator}[redacted]")
        );
        assert_eq!(
            redactor.entry_text(&input),
            format!("Bearer{}[redacted]", " ".repeat(separator.len()))
        );
    }
    assert_eq!(
        redactor.entry_text("Bea\0rer example-value"),
        "Bearer [redacted]"
    );
    let mut structured = serde_json::json!({
        "auth": [{"access_token":"two words!"}],
        "input_tokens": 37, "token_count": "unknown"
    });
    let expected = serde_json::json!({
        "auth": [{"access_token":"[redacted]"}],
        "input_tokens": 37, "token_count": "unknown"
    });
    redactor.value(&mut structured);
    assert_eq!(structured, expected);
    redactor.value(&mut structured);
    assert_eq!(structured, expected);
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
fn stderr_echo_redacts_and_flattens_application_events() {
    const CHILD: &str = "PEER_SPEC_TEST_DIAGNOSTICS_STDERR";
    if std::env::var_os(CHILD).is_some() {
        record_application_event(LogLevel::Warning, "test!", "retry\nBearer example-value");
        return;
    }

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "diagnostics_log::tests::stderr_echo_redacts_and_flattens_application_events",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr.trim_end(),
        "Peer Spec (test): retry Bearer [redacted]"
    );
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

#[test]
fn a_sentence_ending_period_after_the_home_folder_does_not_keep_the_user_name() {
    let redactor = Redactor::new(Some(Path::new("C:\\Users\\ann")));
    assert_eq!(
        redactor.text(
            "could not read C:\\Users\\ann. Then C:\\Users\\ann, C:\\Users\\ann; (C:\\Users\\ann)"
        ),
        "could not read ~. Then ~, ~; (~)"
    );
    // A name that goes on is another folder or file.
    let others = "C:\\Users\\ann.smith C:\\Users\\ann-2 C:\\Users\\ann_old C:\\Users\\annÉ C:\\Users\\ann.txt";
    assert_eq!(redactor.text(others), others);
}

#[test]
fn the_home_folder_is_removed_from_file_urls_in_their_percent_encoded_spelling() {
    let redactor = Redactor::new(Some(Path::new("C:\\Users\\John Smith")));
    for url in [
        "file:///C:/Users/John%20Smith/spec.md",
        "file:///c:/users/john%20smith/spec.md",
        "file:///C%3A/Users/John%20Smith/spec.md",
    ] {
        assert_eq!(redactor.text(url), "file:///~/spec.md", "{url}");
    }
    let accented = Redactor::new(Some(Path::new("/Users/josé")));
    assert_eq!(
        accented.text("file:///Users/jos%C3%A9/notes and /Users/josé/notes"),
        "file://~/notes and ~/notes"
    );
}

#[test]
fn credentials_in_url_user_information_are_removed_and_the_host_stays() {
    let redactor = Redactor::new(None);
    for (input, expected) in [
        (
            "fetch https://user:hunter2@example.com/repo.git failed",
            "fetch https://[redacted]@example.com/repo.git failed",
        ),
        (
            "ssh://deploy@example.com:22/x and https://example.com/a@b",
            "ssh://[redacted]@example.com:22/x and https://example.com/a@b",
        ),
        (
            "\"url\": \"https://ghp_x@example.com\"",
            "\"url\": \"https://[redacted]@example.com\"",
        ),
    ] {
        let cleaned = redactor.text(input);
        assert_eq!(cleaned, expected);
        assert_eq!(redactor.text(&cleaned), cleaned, "redaction is idempotent");
    }
}

#[test]
fn a_message_of_exactly_the_limit_is_kept_and_one_character_more_is_cut() {
    let redactor = Redactor::new(None);
    let exact = "a".repeat(MESSAGE_LIMIT);
    assert_eq!(redactor.entry_text(&exact), exact);
    let cut = redactor.entry_text(&"a".repeat(MESSAGE_LIMIT + 1));
    assert_eq!(cut, format!("{}…", "a".repeat(MESSAGE_LIMIT)));
    // Characters, not bytes: a multi-byte character is never split.
    let wide = redactor.entry_text(&"é".repeat(MESSAGE_LIMIT + 1));
    assert_eq!(wide.chars().count(), MESSAGE_LIMIT + 1);
}

fn leaked_sink() -> &'static EventSink {
    Box::leak(Box::new(EventSink::new()))
}

fn entry(number: usize) -> Entry {
    Entry::new(LogLevel::Warning, "test", &format!("event {number:03}"))
}

fn log_text(attachment: &Attachment) -> String {
    attachment.flush();
    attachment
        .log()
        .files()
        .unwrap()
        .iter()
        .map(|file| file.text.as_str())
        .collect()
}

fn event_numbers(text: &str) -> Vec<usize> {
    text.lines()
        .filter(|line| line.contains(" test "))
        .map(|line| line.rsplit(' ').next().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn events_before_a_log_is_attached_are_written_in_order_and_the_overflow_is_counted() {
    let directory = temporary_directory();
    let sink = leaked_sink();
    for number in 0..PENDING_LIMIT + 6 {
        sink.submit(entry(number));
    }

    let attachment = sink.attach(&directory);
    let text = log_text(&attachment);

    assert_eq!(
        event_numbers(&text),
        (0..PENDING_LIMIT).collect::<Vec<_>>(),
        "the first events are kept, in order"
    );
    let notices: Vec<&str> = text
        .lines()
        .filter(|line| line.contains(" diagnostics.log "))
        .collect();
    assert_eq!(notices.len(), 1, "{text}");
    assert!(
        notices[0].ends_with("6 application event(s) were dropped before the log was attached."),
        "{}",
        notices[0]
    );

    // Events now go to the writer and keep their order.
    for number in 100..110 {
        sink.submit(entry(number));
    }
    let numbers = event_numbers(&log_text(&attachment));
    assert_eq!(&numbers[PENDING_LIMIT..], &(100..110).collect::<Vec<_>>());
    drop(attachment);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn attaching_the_current_directory_again_shares_its_writer_until_the_last_hold_ends() {
    let directory = temporary_directory();
    let other = temporary_directory();
    let sink = leaked_sink();
    let first = sink.attach(&directory);
    let second = sink.attach(&directory);
    assert!(Arc::ptr_eq(&first.writer, &second.writer));

    drop(first);
    sink.submit(entry(1));
    assert_eq!(event_numbers(&log_text(&second)), [1], "still attached");

    // Another directory takes over; the earlier hold ending does not detach it.
    let third = sink.attach(&other);
    drop(second);
    sink.submit(entry(2));
    assert_eq!(event_numbers(&log_text(&third)), [2]);

    // After the last hold ends, events wait for the next log instead of being lost.
    drop(third);
    sink.submit(entry(3));
    let fourth = sink.attach(&directory);
    assert_eq!(event_numbers(&log_text(&fourth)), [1, 3]);
    drop(fourth);
    std::fs::remove_dir_all(directory).unwrap();
    std::fs::remove_dir_all(other).unwrap();
}

#[test]
fn recording_never_waits_for_the_file_and_what_did_not_fit_the_queue_is_announced() {
    let directory = temporary_directory();
    let sink = leaked_sink();
    let attachment = sink.attach(&directory);
    // Far more than the queue holds, faster than the thread writes: nothing blocks, and what
    // did not fit is counted in an entry instead of vanishing silently.
    let total = QUEUE_LIMIT * 20;
    for number in 0..total {
        sink.submit(entry(number));
    }
    let text = log_text(&attachment);
    let written = event_numbers(&text).len();
    let announced: usize = text
        .lines()
        .filter(|line| line.contains(" diagnostics.log "))
        .map(|line| line.split(' ').nth(3).unwrap().parse::<usize>().unwrap())
        .sum();
    assert_eq!(
        written + announced,
        total,
        "{written} written, {announced} announced"
    );
    drop(attachment);
    std::fs::remove_dir_all(directory).unwrap();
}
