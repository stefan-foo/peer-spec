use super::*;

fn modified<'a>(path: &'a str, before: &'a str, after: &'a str) -> ChangedFile<'a> {
    ChangedFile {
        relative_path: path,
        kind: EntryKind::Modified,
        before: Some(before),
        after: Some(after),
    }
}

fn whole<'a>(path: &'a str, kind: EntryKind) -> ChangedFile<'a> {
    ChangedFile {
        relative_path: path,
        kind,
        before: None,
        after: None,
    }
}

/// The held rule over `files` whose texts are given in place.
fn held(files: &[ChangedFile<'_>]) -> Option<HeldReason> {
    held_reason(files, |text| Ok(text.to_owned())).unwrap()
}

/// A document of `count` numbered lines.
fn document(count: usize) -> String {
    (1..=count).map(|n| format!("line {n}\n")).collect()
}

/// `document(count)` with its first `changed` lines replaced.
fn with_changed_lines(count: usize, changed: usize) -> String {
    let mut lines: Vec<String> = document(count).lines().map(str::to_owned).collect();
    for line in lines.iter_mut().take(changed) {
        *line = format!("{line} edited");
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

#[test]
fn a_small_edit_of_one_document_is_applied() {
    let before = document(40);
    let after = with_changed_lines(40, 3);
    assert_eq!(held(&[modified("requirements.md", &before, &after)]), None);
}

#[test]
fn a_quarter_of_a_documents_lines_holds_the_change() {
    let before = document(40);
    assert_eq!(
        held(&[modified(
            "requirements.md",
            &before,
            &with_changed_lines(40, 10)
        )]),
        Some(HeldReason::LargeChange)
    );
    assert_eq!(
        held(&[modified(
            "requirements.md",
            &before,
            &with_changed_lines(40, 9)
        )]),
        None
    );
}

#[test]
fn rewriting_a_small_document_is_applied() {
    // Every line of a nine-line file changed: a large share, but fewer than ten lines.
    let before = document(9);
    assert_eq!(
        held(&[modified(
            "requirements.md",
            &before,
            &with_changed_lines(9, 9)
        )]),
        None
    );
    let before = document(12);
    assert_eq!(
        held(&[modified(
            "requirements.md",
            &before,
            &with_changed_lines(12, 10)
        )]),
        Some(HeldReason::LargeChange)
    );
}

#[test]
fn added_lines_count_against_the_documents_new_length() {
    let before = document(30);
    let after = format!("{before}{}", document(10));
    assert_eq!(
        held(&[modified("requirements.md", &before, &after)]),
        Some(HeldReason::LargeChange)
    );
}

#[test]
fn any_one_large_document_holds_a_change_that_is_small_elsewhere() {
    let big = document(40);
    assert_eq!(
        held(&[
            modified("tasks.md", &big, &with_changed_lines(40, 1)),
            modified("requirements.md", &big, &with_changed_lines(40, 20)),
        ]),
        Some(HeldReason::LargeChange)
    );
}

#[test]
fn deleting_or_renaming_a_file_holds_the_change() {
    assert_eq!(
        held(&[whole("notes.md", EntryKind::Deleted)]),
        Some(HeldReason::DeletesFile)
    );
    // A rename is a deleted old name and an added new one.
    assert_eq!(
        held(&[
            whole("old.md", EntryKind::Deleted),
            whole("new.md", EntryKind::Added)
        ]),
        Some(HeldReason::DeletesFile)
    );
    assert_eq!(held(&[whole("notes.md", EntryKind::Added)]), None);
}

#[test]
fn touching_a_design_document_holds_even_a_one_line_edit() {
    let before = document(100);
    let after = with_changed_lines(100, 1);
    for path in ["design.md", "design/landing.html", "Design/Hero.md"] {
        assert_eq!(
            held(&[modified(path, &before, &after)]),
            Some(HeldReason::DesignDocument),
            "{path}"
        );
    }
    assert_eq!(
        held(&[whole("design/new.md", EntryKind::Added)]),
        Some(HeldReason::DesignDocument)
    );
    for path in ["designs.md", "adrs/design.md", "redesign/plan.md"] {
        assert_eq!(held(&[modified(path, &before, &after)]), None, "{path}");
    }
}

#[test]
fn deleting_a_file_is_reported_before_a_design_document() {
    assert_eq!(
        held(&[
            whole("design.md", EntryKind::Added),
            whole("old.md", EntryKind::Deleted)
        ]),
        Some(HeldReason::DeletesFile)
    );
}
