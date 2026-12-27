//! The listing of uncommitted files and one file's comparison on real fixture repositories.
use super::*;
use crate::test_support::git::{repository, run};
use std::path::PathBuf;

struct Fixture {
    base: PathBuf,
    repo: PathBuf,
}

impl Fixture {
    fn new(files: &[(&str, &str)]) -> Self {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-changes-{}", uuid::Uuid::new_v4()));
        let repo = base.join("repo");
        std::fs::create_dir_all(base.join("data")).unwrap();
        repository(&repo, files);
        Self { base, repo }
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        std::fs::write(self.repo.join(path), bytes).unwrap();
    }

    fn read<T>(&self, read: impl FnOnce(&RepositoryReader<'_>) -> Result<T, WorkbenchError>) -> T {
        inspect_repository(
            &self.base.join("data"),
            &self.repo,
            &Cancellation::new(),
            read,
        )
        .unwrap()
        .unwrap()
    }

    fn changes(&self) -> Vec<RepositoryChange> {
        self.read(|reader| reader.changes(&Cancellation::new()))
    }

    fn diff(&self, path: &str) -> RepositoryChangeDiff {
        let change = self
            .changes()
            .into_iter()
            .find(|change| change.path == path)
            .unwrap();
        self.read(|reader| reader.change_diff(&change, &Cancellation::new()))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// A comparison as `sign, old number, new number, text` lines.
fn lines(diff: &RepositoryChangeDiff) -> Vec<String> {
    diff.hunks
        .iter()
        .flat_map(|hunk| &hunk.rows)
        .map(|row| {
            let sign = match row.kind {
                ProposalDiffRowKind::Context => ' ',
                ProposalDiffRowKind::Removed => '-',
                ProposalDiffRowKind::Added => '+',
            };
            let number = |line: Option<u64>| line.map_or("_".into(), |line| line.to_string());
            format!(
                "{sign}{} {} {}",
                number(row.before_line_number),
                number(row.after_line_number),
                row.source
            )
        })
        .collect()
}

#[test]
fn every_kind_of_uncommitted_file_is_listed() {
    let fixture = Fixture::new(&[
        ("edited.txt", "one\n"),
        ("removed.txt", "gone\n"),
        ("old name.txt", "a line that stays the same\n"),
        (".gitignore", "ignored.txt\n"),
    ]);
    fixture.write("edited.txt", "two\n");
    std::fs::remove_file(fixture.repo.join("removed.txt")).unwrap();
    run(&fixture.repo, &["mv", "old name.txt", "new name.txt"]);
    fixture.write("staged.txt", "staged\n");
    run(&fixture.repo, &["add", "staged.txt"]);
    fixture.write("new.txt", "new\n");
    fixture.write("ignored.txt", "ignored\n");
    run(
        &fixture.repo,
        &["worktree", "add", "-b", "other", "trees/other"],
    );

    let mut changes = fixture.changes();
    changes.sort_by(|left, right| left.path.cmp(&right.path));
    let listed: Vec<_> = changes
        .iter()
        .map(|change| {
            (
                change.path.as_str(),
                change.previous_path.as_deref(),
                change.kind,
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("edited.txt", None, RepositoryChangeKind::Modified),
            (
                "new name.txt",
                Some("old name.txt"),
                RepositoryChangeKind::Renamed
            ),
            ("new.txt", None, RepositoryChangeKind::Untracked),
            ("removed.txt", None, RepositoryChangeKind::Deleted),
            ("staged.txt", None, RepositoryChangeKind::Added),
            ("trees/other/", None, RepositoryChangeKind::Untracked),
        ]
    );
    // Files without lines to compare say why instead of failing.
    for path in ["new name.txt", "trees/other/"] {
        let diff = fixture.diff(path);
        assert!(diff.hunks.is_empty() && diff.note.is_some(), "{path}");
    }
    assert_eq!(lines(&fixture.diff("removed.txt")), ["-1 _ gone"]);
    assert_eq!(lines(&fixture.diff("staged.txt")), ["+_ 1 staged"]);
    assert_eq!(lines(&fixture.diff("new.txt")), ["+_ 1 new"]);
}

#[test]
fn a_comparison_keeps_line_numbers_and_lines_that_look_like_headers() {
    let numbered = |changed: &str| {
        (1..=20)
            .map(|line| match line {
                2 => format!("{changed}\n"),
                line => format!("{line}\n"),
            })
            .collect::<String>()
    };
    let fixture = Fixture::new(&[("notes.txt", &numbered("-- old"))]);
    let text = numbered("++ new");
    fixture.write("notes.txt", text.trim_end());
    let diff = fixture.diff("notes.txt");
    assert_eq!(diff.hunks.len(), 2);
    assert_eq!(
        lines(&diff),
        [
            " 1 1 1",
            "-2 _ -- old",
            "+_ 2 ++ new",
            " 3 3 3",
            " 4 4 4",
            " 5 5 5",
            " 17 17 17",
            " 18 18 18",
            " 19 19 19",
            "-20 _ 20",
            "+_ 20 20",
        ]
    );
    let last = &diff.hunks[1].rows;
    assert_eq!(last[3].line_ending, ProposalDiffLineEnding::Lf);
    assert_eq!(last[4].line_ending, ProposalDiffLineEnding::None);
    assert_eq!(diff.note, None);
}

#[test]
fn binary_and_long_files_say_what_is_not_shown() {
    let fixture = Fixture::new(&[("data.bin", "text\n")]);
    fixture.write("data.bin", [0u8, 1, 2]);
    fixture.write("new.bin", [0u8, 1, 2]);
    fixture.write("long.txt", "line\n".repeat(SHOWN_LINES + 1));
    for path in ["data.bin", "new.bin"] {
        assert_eq!(fixture.diff(path), RepositoryChangeDiff::unshown(NOT_TEXT));
    }
    let long = fixture.diff("long.txt");
    assert_eq!(lines(&long).len(), SHOWN_LINES);
    assert!(long.note.is_some());
}

#[test]
fn a_repository_without_commits_shows_its_files_as_new() {
    let fixture = Fixture::new(&[("first.txt", "first\n")]);
    run(&fixture.repo, &["update-ref", "-d", "HEAD"]);
    assert_eq!(fixture.changes()[0].kind, RepositoryChangeKind::Added);
    assert_eq!(lines(&fixture.diff("first.txt")), ["+_ 1 first"]);
}
