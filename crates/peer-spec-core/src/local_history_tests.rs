//! Local history (SPEC-024 T3.1): retention by days and count, the store cap across documents,
//! clearing and what it frees, no recording on a guest's replica, and an `AgentChange` entry from
//! each acceptance path.
use super::*;
use crate::review::test_support::ProposalFixture as Fixture;
use crate::{Cancellation, Workbench};
use std::time::Duration;

fn entry<'a>(path: &'a str, before: Option<&'a str>, after: Option<&'a str>) -> NewEntry<'a> {
    NewEntry {
        specification_id: "s1",
        relative_path: path,
        kind: HistoryKind::OwnChange,
        person_id: Some("self"),
        proposal_id: None,
        conversation_id: None,
        summary: "Edit",
        before_digest: before,
        after_digest: after,
        undoes: None,
    }
}

fn on_day(day: u32) -> RecordedAt {
    RecordedAt {
        at: Some(format!("2026-10-{day:02}T12:00:00Z")),
        local_day: Some(format!("2026-10-{day:02}")),
    }
}

fn days(connection: &Connection, path: &str) -> Vec<String> {
    connection
        .prepare("SELECT DISTINCT local_day FROM local_history WHERE relative_path=?1 ORDER BY local_day")
        .unwrap()
        .query_map([path], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn count(connection: &Connection, sql: &str) -> i64 {
    connection.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_document_keeps_the_entries_of_its_last_five_changed_days() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let state = app.writer().unwrap();
    let connection = &state.store.connection;
    // Seven changed days, two entries each, with gaps between the days.
    for day in [1, 3, 4, 8, 9, 15, 20] {
        for _ in 0..2 {
            append_at(
                connection,
                &state.store.directory,
                &entry("a.md", None, None),
                &on_day(day),
            )
            .unwrap();
        }
        append_at(
            connection,
            &state.store.directory,
            &entry("b.md", None, None),
            &on_day(day),
        )
        .unwrap();
    }
    for path in ["a.md", "b.md"] {
        assert_eq!(
            days(connection, path),
            [
                "2026-10-04",
                "2026-10-08",
                "2026-10-09",
                "2026-10-15",
                "2026-10-20"
            ],
            "{path}"
        );
    }
    assert_eq!(
        count(
            connection,
            "SELECT COUNT(*) FROM local_history WHERE relative_path='a.md'"
        ),
        10
    );
}

#[test]
fn a_document_keeps_its_newest_hundred_entries() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let state = app.writer().unwrap();
    let connection = &state.store.connection;
    let mut ids = Vec::new();
    for _ in 0..120 {
        ids.push(
            append_at(
                connection,
                &state.store.directory,
                &entry("a.md", None, None),
                &on_day(1),
            )
            .unwrap(),
        );
    }
    append_at(
        connection,
        &state.store.directory,
        &entry("b.md", None, None),
        &on_day(1),
    )
    .unwrap();
    let kept: Vec<i64> = connection
        .prepare("SELECT id FROM local_history WHERE relative_path='a.md' ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kept, ids[20..]);
    assert_eq!(
        count(
            connection,
            "SELECT COUNT(*) FROM local_history WHERE relative_path='b.md'"
        ),
        1
    );
}

/// Installs `bytes` as an object and returns its digest.
fn object(app: &Workbench, bytes: &[u8]) -> String {
    let digest = files::digest(bytes);
    app.core.objects().install(&digest, bytes).unwrap();
    digest
}

#[test]
fn the_store_cap_drops_the_oldest_entries_across_documents() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let objects: Vec<String> = (0..6u8).map(|n| object(&app, &[n; 1000])).collect();
    let state = app.writer().unwrap();
    let connection = &state.store.connection;
    // Six entries over two documents, each naming one 1000-byte object.
    for (index, digest) in objects.iter().enumerate() {
        let path = if index % 2 == 0 { "a.md" } else { "b.md" };
        append(
            connection,
            &state.store.directory,
            &entry(path, None, Some(digest)),
        )
        .unwrap();
    }
    // The newest entry also names the oldest object as its before side.
    connection
        .execute(
            "UPDATE local_history SET before_digest=?1 WHERE id=(SELECT MAX(id) FROM local_history)",
            [&objects[0]],
        )
        .unwrap();
    // An object another record references does not count against the cap.
    connection
        .execute_batch("PRAGMA foreign_keys=OFF;")
        .unwrap();
    connection
        .execute(
            "INSERT INTO proposal_conflicts(proposal_id,inventory) VALUES('elsewhere',?1)",
            [&objects[5]],
        )
        .unwrap();
    connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    // History alone keeps objects 0 to 4: 5000 bytes.
    assert_eq!(
        enforce_store_cap_within(connection, &state.store.directory, 5000).unwrap(),
        0
    );
    // Within 2500 bytes the four oldest entries go, across documents; dropping the first frees
    // nothing, since the newest entry still names its object.
    assert_eq!(
        enforce_store_cap_within(connection, &state.store.directory, 2500).unwrap(),
        4
    );
    let kept: Vec<Option<String>> = connection
        .prepare("SELECT after_digest FROM local_history ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kept, [Some(objects[4].clone()), Some(objects[5].clone())]);
}

/// An Undo and the entry it inverts, and a Redo and its Undo, are dropped together by retention
/// and by the store cap, so `active_undo` never reports an entry undone (or not) wrongly.
#[test]
fn linked_undo_entries_are_dropped_together() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let objects: Vec<String> = (0..4u8).map(|n| object(&app, &[n; 1000])).collect();
    let state = app.writer().unwrap();
    let connection = &state.store.connection;
    let directory = &state.store.directory;
    fn linked<'a>(
        path: &'a str,
        kind: HistoryKind,
        undoes: i64,
        after: Option<&'a str>,
    ) -> NewEntry<'a> {
        NewEntry {
            kind,
            undoes: Some(undoes),
            ..entry(path, None, after)
        }
    }
    // Count retention: the oldest entry is undone by an entry within the newest hundred.
    let plain = entry("a.md", None, None);
    let target = append_at(connection, directory, &plain, &on_day(1)).unwrap();
    for _ in 0..98 {
        append_at(connection, directory, &plain, &on_day(1)).unwrap();
    }
    let undo = append_at(
        connection,
        directory,
        &linked("a.md", HistoryKind::Undo, target, None),
        &on_day(1),
    )
    .unwrap();
    assert_eq!(active_undo(connection, target).unwrap(), Some(undo));
    append_at(connection, directory, &plain, &on_day(1)).unwrap();
    assert_eq!(super::entry(connection, target).unwrap(), None);
    assert_eq!(super::entry(connection, undo).unwrap(), None);
    assert_eq!(count(connection, "SELECT COUNT(*) FROM local_history"), 99);
    connection.execute("DELETE FROM local_history", []).unwrap();

    // Store cap: dropping the oldest entry takes its Undo and that Undo's Redo with it.
    let first = append(
        connection,
        directory,
        &entry("b.md", None, Some(&objects[0])),
    )
    .unwrap();
    let second = append(
        connection,
        directory,
        &entry("b.md", None, Some(&objects[1])),
    )
    .unwrap();
    let undo = append(
        connection,
        directory,
        &linked("b.md", HistoryKind::Undo, first, Some(&objects[2])),
    )
    .unwrap();
    append(
        connection,
        directory,
        &linked("b.md", HistoryKind::Redo, undo, Some(&objects[3])),
    )
    .unwrap();
    assert_eq!(
        enforce_store_cap_within(connection, directory, 2500).unwrap(),
        3
    );
    let kept: Vec<i64> = connection
        .prepare("SELECT id FROM local_history")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kept, [second]);
}

#[test]
fn clearing_frees_the_objects_only_history_keeps() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    fixture.accept(&app, &proposal).unwrap();
    let readme = std::fs::read(fixture.root.join("spec/README.md")).unwrap();
    let own_after = b"# Revised\r\nCafe\r\n".to_vec();
    let own = crate::own_changes::write_own_change(
        &app.core,
        &fixture.specification_id,
        "README.md",
        &files::digest(&readme),
        &own_after,
        crate::own_changes::OwnChangeRecord {
            kind: crate::OwnChangeKind::OwnChange,
            summary: "Text".into(),
            undoes: None,
        },
    )
    .unwrap();
    let object_path =
        |digest: &str| crate::storage::object_path(app.core.directory(), digest).unwrap();
    // Only the own change's after bytes are kept by history alone; its before bytes are the
    // accepted proposal's after bytes, which the proposal keeps.
    assert_eq!(app.local_history_size().unwrap(), own_after.len() as u64);
    // Maintenance keeps every object local history names.
    app.clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    assert!(object_path(&own.revision).exists());
    let freed = app
        .clear_local_history(&HistoryScope::Document {
            specification_id: fixture.specification_id.clone(),
            relative_path: "README.md".into(),
        })
        .unwrap();
    assert_eq!(freed, own_after.len() as u64);
    assert_eq!(
        app.version_history(&fixture.specification_id, "README.md")
            .unwrap()
            .entries
            .len(),
        0
    );
    // The other document's entry stays until everything is cleared.
    assert_eq!(
        app.version_history(&fixture.specification_id, "rules.yaml")
            .unwrap()
            .entries
            .len(),
        1
    );
    app.clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    assert!(!object_path(&own.revision).exists());
    assert!(
        object_path(&files::digest(&readme)).exists(),
        "the proposal keeps its objects"
    );
    assert_eq!(app.clear_local_history(&HistoryScope::All).unwrap(), 0);
    assert_eq!(
        count(&fixture.database(), "SELECT COUNT(*) FROM local_history"),
        0
    );
    // The file itself and the accepted proposal are untouched.
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        own_after
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        crate::review::ProposalStatus::Accepted
    );
}

#[test]
fn nothing_is_recorded_for_a_guest_replica() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let state = app.writer().unwrap();
    let connection = &state.store.connection;
    connection
        .execute_batch("PRAGMA foreign_keys=OFF;")
        .unwrap();
    connection
        .execute(
            "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,
                 host_label,role,state)
             VALUES(?1,'p',?2,'{}','Host','editor','active')",
            params![fixture.specification_id, uuid::Uuid::new_v4().to_string()],
        )
        .unwrap();
    connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    let entries = proposal
        .files
        .iter()
        .map(|file| {
            Entry::modified(
                file.relative_path.clone(),
                file.before_revision.clone().unwrap(),
                file.after_revision.clone().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    record_agent_changes(
        connection,
        &state.store.directory,
        &proposal.summary,
        &entries,
    )
    .unwrap();
    assert_eq!(count(connection, "SELECT COUNT(*) FROM local_history"), 0);
}

fn agent_entries(fixture: &Fixture) -> Vec<(String, String, Option<String>)> {
    fixture
        .database()
        .prepare(
            "SELECT relative_path,summary,proposal_id FROM local_history
             WHERE kind='AgentChange' ORDER BY id",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn every_acceptance_path_records_agent_changes() {
    // Accept: one entry per changed text file, naming the proposal and its discussion.
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    fixture.accept(&app, &proposal).unwrap();
    let id = Some(proposal.summary.proposal_id.clone());
    assert_eq!(
        agent_entries(&fixture),
        [
            ("README.md".into(), "Agent change".into(), id.clone()),
            ("rules.yaml".into(), "Agent change".into(), id.clone()),
        ]
    );
    let conversation: String = fixture
        .database()
        .query_row(
            "SELECT conversation_id FROM local_history LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(conversation, fixture.conversation_id);
    // Revert: the inverse proposal's entries.
    let inverse = app.revert_proposal(&proposal.summary.proposal_id).unwrap();
    let entries = agent_entries(&fixture);
    assert_eq!(entries.len(), 4);
    assert_eq!(
        entries[2],
        (
            "README.md".into(),
            "Agent change reverted".into(),
            Some(inverse.summary.proposal_id.clone())
        )
    );

    // A per-block accept records the file it applied.
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    let rules = preview
        .files
        .iter()
        .find(|file| file.relative_path == "rules.yaml")
        .unwrap();
    app.accept_proposal_block(
        &preview.summary.proposal_id,
        &preview.summary.group_digest,
        &preview.summary.base_revision,
        preview.acceptance_digest.as_deref().unwrap(),
        &rules.relative_path,
        &rules.blocks[0].id,
    )
    .unwrap();
    let entries = agent_entries(&fixture);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, "rules.yaml");
}
