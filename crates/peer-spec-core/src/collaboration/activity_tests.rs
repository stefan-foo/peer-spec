//! Agent turns by run: the latest started one is shown and a turn keeps its start.
use super::*;

fn discussion(n: u8) -> WireUuid {
    WireUuid(uuid::Uuid::from_bytes([n; 16]))
}

#[test]
fn the_latest_started_turn_is_shown_and_keeps_its_start() {
    let runs = RunActivities::default();
    let first = runs
        .update(
            "run-a",
            Some(Turn {
                discussion: discussion(1),
                waiting_for_owner: false,
            }),
        )
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let second = runs
        .update(
            "run-b",
            Some(Turn {
                discussion: discussion(2),
                waiting_for_owner: false,
            }),
        )
        .unwrap();
    assert_eq!(second.discussion, discussion(2));
    // Q4: the same turn waiting for its owner keeps its start.
    let waiting = runs
        .update(
            "run-a",
            Some(Turn {
                discussion: discussion(1),
                waiting_for_owner: true,
            }),
        )
        .unwrap();
    assert_eq!(waiting.discussion, discussion(2));
    let left = runs.update("run-b", None).unwrap();
    assert_eq!(left.started_at, first.started_at);
    assert!(left.waiting_for_owner);
    assert_eq!(runs.update("run-a", None), None);
}

#[test]
fn only_a_provider_turn_in_progress_is_activity() {
    assert_eq!(in_progress(Some(AgentRunStatus::Running)), Some(false));
    assert_eq!(
        in_progress(Some(AgentRunStatus::WaitingForAnswers)),
        Some(true)
    );
    assert_eq!(in_progress(Some(AgentRunStatus::Queued)), None);
    assert_eq!(in_progress(Some(AgentRunStatus::Completed)), None);
    assert_eq!(in_progress(None), None);
    assert_eq!(
        wire_discussion("0A0A0A0A-0A0A-0A0A-0A0A-0A0A0A0A0A0A"),
        Some(WireUuid(uuid::Uuid::from_bytes([10; 16])))
    );
}
