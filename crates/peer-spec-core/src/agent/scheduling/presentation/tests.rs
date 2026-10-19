//! Queue presentation rules, ported from `EditingActivity.swift` (`orderedQueuedJobs`, the blocker
//! set, `needsAttention`, `canRunNow`, `EditingQueueArrows.canMove`), and their agreement with the
//! commands that enforce them.
use super::*;
use crate::review::test_support::ProposalFixture;

fn run(id: &str) -> AgentRun {
    AgentRun {
        run_id: id.into(),
        conversation_id: format!("chat-{id}"),
        specification_id: Some("spec".into()),
        project_id: None,
        captured_message_version: 1,
        context_id: "context".into(),
        excluded_files: Vec::new(),
        discarded_files: Vec::new(),
        workspace_notes: Vec::new(),
        trailer_issue: None,
        context_refused: false,
        status: AgentRunStatus::Queued,
        requested_model: crate::agent::ModelRef::codex("model"),
        requested_reasoning_effort: "high".into(),
        effective_model: None,
        effective_reasoning_effort: None,
        provisional_text: String::new(),
        provisional_html: None,
        error: None,
        question_request: None,
        capture: AgentCaptureState::Pending,
    }
}

fn job(id: &str, mode: EditingMode, state: EditingJobState, requires: Option<&str>) -> EditingJob {
    EditingJob {
        job_id: id.into(),
        conversation_id: format!("chat-{id}"),
        instruction: format!("Do {id}"),
        submitted_at: None,
        submission_order: 0,
        mode,
        version: 0,
        state,
        requires_job_id: requires.map(Into::into),
        diagnostic: None,
        run: run(id),
        proposal_id: None,
        queue_position: None,
        session_position: None,
        needs_attention: false,
        can_run_now: false,
        can_move_earlier: false,
        can_move_later: false,
        can_revise: false,
        can_retry: false,
        can_resume: false,
        prerequisite_choices: Vec::new(),
    }
}

fn queued(id: &str, requires: Option<&str>) -> EditingJob {
    job(
        id,
        EditingMode::SequentialSessions,
        EditingJobState::Queued,
        requires,
    )
}

fn annotated(
    mode: EditingMode,
    paused: bool,
    run_now: &[&str],
    mut jobs: Vec<EditingJob>,
) -> (Vec<EditingJob>, Option<QueueBlocker>) {
    let run_now = run_now.iter().map(|id| (*id).to_owned()).collect();
    let blocker = annotate_jobs(mode, false, paused, &run_now, &HashSet::new(), &mut jobs);
    (jobs, blocker)
}

fn find<'a>(jobs: &'a [EditingJob], id: &str) -> &'a EditingJob {
    jobs.iter().find(|job| job.job_id == id).unwrap()
}

#[test]
fn positions_follow_queue_order_over_waiting_ordered_jobs_only() {
    let jobs = vec![
        job(
            "done",
            EditingMode::SequentialSessions,
            EditingJobState::Applied,
            None,
        ),
        queued("a", None),
        job(
            "bypassed",
            EditingMode::ParallelSessions,
            EditingJobState::Queued,
            None,
        ),
        job(
            "running",
            EditingMode::SequentialSessions,
            EditingJobState::Running,
            None,
        ),
        queued("b", None),
        job(
            "resubmit",
            EditingMode::SequentialSessions,
            EditingJobState::NeedsResubmission,
            None,
        ),
        queued("c", None),
    ];
    let (jobs, _) = annotated(EditingMode::SequentialSessions, true, &[], jobs);
    let positions: Vec<_> = jobs.iter().map(|job| job.queue_position).collect();
    assert_eq!(
        positions,
        [None, Some(1), None, None, Some(2), None, Some(3)]
    );
}

#[test]
fn arrows_move_across_a_neighbour_unless_a_prerequisite_would_follow_its_dependent() {
    let jobs = vec![queued("a", None), queued("b", Some("a")), queued("c", None)];
    let (jobs, _) = annotated(EditingMode::SequentialSessions, false, &[], jobs);
    let arrows = |id: &str| {
        let job = find(&jobs, id);
        (job.can_move_earlier, job.can_move_later)
    };
    // a cannot pass b, which requires it; b cannot pass a; b may pass c; c may pass b.
    assert_eq!(arrows("a"), (false, false));
    assert_eq!(arrows("b"), (false, true));
    assert_eq!(arrows("c"), (true, false));
}

#[test]
fn a_prerequisite_outside_the_waiting_queue_never_blocks_a_move() {
    let jobs = vec![queued("a", Some("settled")), queued("b", None)];
    let (jobs, _) = annotated(EditingMode::SequentialSessions, false, &[], jobs);
    assert!(find(&jobs, "a").can_move_later);
    assert!(find(&jobs, "b").can_move_earlier);
}

#[test]
fn parallel_specifications_offer_no_moves_and_no_blocker() {
    let jobs = vec![queued("a", None), queued("b", None)];
    let (jobs, blocker) = annotated(EditingMode::ParallelSessions, true, &[], jobs);
    for job in &jobs {
        assert!(!job.can_move_earlier && !job.can_move_later);
    }
    assert_eq!(blocker, None);
}

#[test]
fn state_attention_matches_the_native_set() {
    use EditingJobState::*;
    for (state, attention) in [
        (Queued, false),
        (Running, false),
        (WaitingForReview, false),
        (Applied, false),
        (AlreadySatisfied, false),
        (NoChanges, false),
        (Failed, true),
        (Cancelled, false),
        (Rejected, true),
        (RecoveryRequired, true),
        (NeedsResubmission, true),
        (Skipped, false),
        (NeedsClarification, true),
    ] {
        assert_eq!(state.needs_attention(), attention, "{state:?}");
        let (jobs, _) = annotated(
            EditingMode::SequentialSessions,
            true,
            &[],
            vec![job("x", EditingMode::SequentialSessions, state, None)],
        );
        assert_eq!(jobs[0].needs_attention, attention, "{state:?}");
    }
}

#[test]
fn run_now_is_exactly_the_jobs_the_claim_rule_listed() {
    let jobs = vec![queued("a", None), queued("b", Some("a")), queued("c", None)];
    let (jobs, _) = annotated(EditingMode::SequentialSessions, true, &["a", "c"], jobs);
    assert!(find(&jobs, "a").can_run_now);
    assert!(!find(&jobs, "b").can_run_now);
    assert!(find(&jobs, "c").can_run_now);
}

#[test]
fn a_paused_queue_names_the_ended_jobs_that_must_be_skipped() {
    use EditingJobState::*;
    let ordered = |id: &str, state| job(id, EditingMode::SequentialSessions, state, None);
    let jobs = vec![
        ordered("failed", Failed),
        ordered("applied", Applied),
        ordered("rejected", Rejected),
        // A stopped request (Stop, Quit) never holds the queue.
        ordered("stopped", Cancelled),
        ordered("clarify", NeedsClarification),
        // Not skippable and not part of this blocker.
        ordered("recover", RecoveryRequired),
        // Bypassed requests never block the queue.
        job("bypassed", EditingMode::ParallelSessions, Failed, None),
        queued("next", None),
    ];
    let (jobs, blocker) = annotated(EditingMode::SequentialSessions, true, &[], jobs);
    let blocker = blocker.expect("a blocker");
    assert_eq!(blocker.kind, QueueBlockerKind::NeedsAttention);
    assert_eq!(blocker.job_ids, ["failed", "rejected", "clarify"]);
    // Every request that ended without a result, the stopped one included, offers Retry; a
    // bypassed request and one waiting for recovery do not.
    let retry: Vec<_> = jobs
        .iter()
        .filter(|job| job.can_retry)
        .map(|job| job.job_id.as_str())
        .collect();
    assert_eq!(retry, ["failed", "rejected", "stopped", "clarify"]);
}

#[test]
fn revision_offers_the_earlier_requests_that_were_not_skipped() {
    use EditingJobState::*;
    let ordered = |id: &str, state| job(id, EditingMode::SequentialSessions, state, None);
    let jobs = vec![
        ordered("applied", Applied),
        ordered("skipped", Skipped),
        queued("a", None),
        queued("b", None),
        job("parallel", EditingMode::ParallelSessions, Failed, None),
    ];
    let (jobs, _) = annotated(EditingMode::SequentialSessions, false, &[], jobs);
    assert!(!find(&jobs, "applied").can_revise);
    assert!(find(&jobs, "a").can_revise);
    assert_eq!(find(&jobs, "a").prerequisite_choices, ["applied"]);
    assert_eq!(find(&jobs, "b").prerequisite_choices, ["applied", "a"]);
    // A Parallel session has no queue place to revise.
    assert!(!find(&jobs, "parallel").can_revise);
    assert!(find(&jobs, "parallel").prerequisite_choices.is_empty());
}

#[test]
fn a_pending_mode_change_withholds_retry() {
    let mut jobs = vec![job(
        "failed",
        EditingMode::SequentialSessions,
        EditingJobState::Failed,
        None,
    )];
    annotate_jobs(
        EditingMode::SequentialSessions,
        true,
        true,
        &HashSet::new(),
        &HashSet::new(),
        &mut jobs,
    );
    assert!(!jobs[0].can_retry);
}

#[test]
fn only_a_confirmed_stop_inside_its_window_can_resume() {
    let stopped = |id: &str, state: EditingJobState, status: AgentRunStatus| {
        let mut job = job(id, EditingMode::SequentialSessions, state, None);
        job.run.status = status;
        job
    };
    let mut jobs = vec![
        stopped(
            "confirmed",
            EditingJobState::Cancelled,
            AgentRunStatus::Stopped,
        ),
        stopped(
            "elapsed",
            EditingJobState::Cancelled,
            AgentRunStatus::Stopped,
        ),
        // Settlement has not confirmed the stop yet.
        stopped(
            "stopping",
            EditingJobState::Running,
            AgentRunStatus::Stopped,
        ),
    ];
    let windows = ["confirmed", "stopping"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    annotate_jobs(
        EditingMode::SequentialSessions,
        false,
        false,
        &HashSet::new(),
        &windows,
        &mut jobs,
    );
    let resumable: Vec<_> = jobs.iter().map(|job| job.can_resume).collect();
    assert_eq!(resumable, [true, false, false]);
}

#[test]
fn stored_pause_texts_read_back_as_their_reason() {
    use QueuePauseReason::*;
    for reason in [
        User,
        Restart,
        RestoreFailed,
        RequestFailed,
        ResultRejected,
        NeedsClarification,
        RecoveryRequired,
        NeedsResubmission,
    ] {
        let text = reason.stored_text().expect("a canonical text");
        assert_eq!(QueuePauseReason::from_stored(text), reason, "{text}");
    }
    assert_eq!(DispatchFailed.stored_text(), None);
    // Texts written before reasons were typed.
    for (text, reason) in [
        (PAUSED_DURING_SHUTDOWN, Restart),
        ("Predecessor needs attention: Rejected", ResultRejected),
        ("Predecessor needs attention: Failed", RequestFailed),
        ("Predecessor needs attention", RequestFailed),
        (
            "A required predecessor result is not fulfilled",
            RequestFailed,
        ),
        ("The specification is unavailable.", DispatchFailed),
    ] {
        assert_eq!(QueuePauseReason::from_stored(text), reason, "{text}");
    }
}

#[test]
fn the_unsettled_sql_list_matches_the_predicate() {
    use EditingJobState::*;
    for state in [
        Queued,
        Running,
        WaitingForReview,
        Applied,
        AlreadySatisfied,
        NoChanges,
        Failed,
        Cancelled,
        Rejected,
        RecoveryRequired,
        NeedsResubmission,
        Skipped,
        NeedsClarification,
    ] {
        let quoted = format!("'{state:?}'");
        assert_eq!(
            UNSETTLED_STATES.contains(&quoted),
            state.unsettled(),
            "{state:?}"
        );
        assert_eq!(
            HOLDS_QUEUE_UNTIL_SKIPPED.contains(&quoted),
            state.holds_queue_until_skipped(),
            "{state:?}"
        );
        assert_eq!(REVISABLE.contains(&quoted), state.revisable(), "{state:?}");
        assert_eq!(
            HOLDS_PAUSED_QUEUE.contains(&quoted),
            state.holds_paused_queue(),
            "{state:?}"
        );
        assert_eq!(RETRYABLE.contains(&quoted), state.retryable(), "{state:?}");
    }
}

#[test]
fn recovery_and_resubmission_block_only_when_nothing_can_be_skipped() {
    let recovery = vec![
        job(
            "recover",
            EditingMode::SingleWorker,
            EditingJobState::RecoveryRequired,
            None,
        ),
        job(
            "old",
            EditingMode::SingleWorker,
            EditingJobState::NeedsResubmission,
            None,
        ),
    ];
    let (_, blocker) = annotated(EditingMode::SingleWorker, true, &[], recovery);
    assert_eq!(
        blocker,
        Some(QueueBlocker {
            job_ids: vec!["recover".into()],
            kind: QueueBlockerKind::RecoveryRequired
        })
    );
    let resubmission = vec![job(
        "old",
        EditingMode::SequentialSessions,
        EditingJobState::NeedsResubmission,
        None,
    )];
    let (_, blocker) = annotated(EditingMode::SingleWorker, true, &[], resubmission);
    assert_eq!(
        blocker,
        Some(QueueBlocker {
            job_ids: vec!["old".into()],
            kind: QueueBlockerKind::NeedsResubmission
        })
    );
}

#[test]
fn a_running_queue_has_no_blocker() {
    let jobs = vec![job(
        "failed",
        EditingMode::SequentialSessions,
        EditingJobState::Failed,
        None,
    )];
    let (_, blocker) = annotated(EditingMode::SequentialSessions, false, &[], jobs);
    assert_eq!(blocker, None);
}

#[test]
fn prerequisites_must_come_strictly_before_their_dependents() {
    assert!(respects_prerequisites(&[]));
    assert!(respects_prerequisites(&[("a", None), ("b", Some("a"))]));
    assert!(respects_prerequisites(&[
        ("b", Some("settled")),
        ("a", None)
    ]));
    assert!(!respects_prerequisites(&[("b", Some("a")), ("a", None)]));
    // A job that requires itself is never in order.
    assert!(!respects_prerequisites(&[("a", Some("a"))]));
    assert!(!respects_prerequisites(&[
        ("a", None),
        ("c", Some("d")),
        ("b", None),
        ("d", None)
    ]));
}

#[test]
fn the_activity_of_a_real_queue_agrees_with_reorder_and_run_now() {
    let fixture = ProposalFixture::new();
    let app = super::super::tests::restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = super::super::tests::enqueue(&app, &fixture.conversation_id, None);
    let second_chat = super::super::tests::new_conversation(
        &app,
        &fixture.specification_id,
        "Second instruction",
    );
    let second = super::super::tests::enqueue(&app, &second_chat, None);
    let third_chat =
        super::super::tests::new_conversation(&app, &fixture.specification_id, "Third instruction");
    let third = super::super::tests::enqueue(&app, &third_chat, Some(&second.run_id));

    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(activity.paused);
    assert_eq!(activity.blocker, None);
    let facts = |activity: &EditingActivity| {
        activity
            .jobs
            .iter()
            .map(|job| {
                (
                    job.job_id.clone(),
                    job.queue_position,
                    job.can_run_now,
                    job.can_move_earlier,
                    job.can_move_later,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        facts(&activity),
        [
            (first.run_id.clone(), Some(1), true, false, true),
            (second.run_id.clone(), Some(2), true, true, false),
            (third.run_id.clone(), Some(3), false, false, false),
        ]
    );

    // The offered move is admitted; the refused one is refused by the same rule.
    let order = |ids: [&AgentRun; 3]| ids.map(|run| run.run_id.clone()).to_vec();
    assert!(
        app.reorder_editing_queue(
            &fixture.specification_id,
            activity.revision,
            order([&third, &second, &first]),
        )
        .is_err()
    );
    let moved = app
        .reorder_editing_queue(
            &fixture.specification_id,
            activity.revision,
            order([&second, &first, &third]),
        )
        .unwrap();
    assert_eq!(
        facts(&moved)
            .iter()
            .map(|(id, position, ..)| (id.as_str(), *position))
            .collect::<Vec<_>>(),
        [
            (second.run_id.as_str(), Some(1)),
            (first.run_id.as_str(), Some(2)),
            (third.run_id.as_str(), Some(3)),
        ]
    );

    // Remove withdraws the request without blocking or pausing anything: it is skipped, offers
    // no Retry, and later positions close up.
    let withdrawn = &moved.jobs[1];
    app.cancel_queued_edit(&withdrawn.job_id, withdrawn.version)
        .unwrap();
    let after = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(after.blocker, None);
    assert_eq!(after.pause_reason, Some(QueuePauseReason::User));
    let removed = find(&after.jobs, &first.run_id);
    assert_eq!(removed.state, EditingJobState::Skipped);
    assert_eq!(
        removed.diagnostic.as_deref(),
        Some("Removed before it started")
    );
    assert!(!removed.can_retry);
    assert_eq!(removed.queue_position, None);
    assert_eq!(find(&after.jobs, &third.run_id).queue_position, Some(2));
}

#[test]
fn run_now_is_refused_by_the_claim_exactly_when_the_activity_withholds_it() {
    let fixture = ProposalFixture::new();
    let app = super::super::tests::restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = super::super::tests::enqueue(&app, &fixture.conversation_id, None);
    let chat = super::super::tests::new_conversation(
        &app,
        &fixture.specification_id,
        "Second instruction",
    );
    let dependent = super::super::tests::enqueue(&app, &chat, Some(&first.run_id));
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(find(&activity.jobs, &first.run_id).can_run_now);
    assert!(!find(&activity.jobs, &dependent.run_id).can_run_now);
    let writer = app.writer().unwrap();
    assert!(claim_parallel_dispatch(&writer, &dependent.run_id, 0).is_err());
}
