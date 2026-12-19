//! Phone request proofs against the same retained turns and evidence as desktop review.
use super::*;
use crate::agent::submission::SubmissionAdmissionGuard;
use crate::agent::{AgentQuestion, AgentQuestionRequest, RunLease};
use crate::phone_access::api::{dispatch, dispatch_with_admission};
use crate::review::test_support::ProposalFixture;

struct Revoked;

impl SubmissionAdmission for Revoked {
    fn acquire(&self) -> Result<Box<dyn SubmissionAdmissionGuard + '_>, WorkbenchError> {
        Err(WorkbenchError::Unavailable("phone is not admitted".into()))
    }
}

#[test]
fn phone_work_scopes_stop_to_the_confirmed_personal_turn_and_checks_admission_at_commit() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let db = fixture.database();
    let run = fixture.turn(&app, "current", "Explain");
    let _owner = RunLease::acquire(app.core.directory(), &run.run_id)
        .unwrap()
        .unwrap();
    db.execute(
        "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id)
                VALUES(?1,?2,?3,'test-owner')",
        params![
            run.run_id,
            fixture.conversation_id,
            fixture.specification_id
        ],
    )
    .unwrap();
    let overview = || dispatch(&app, json!({"op":"work"})).unwrap();
    let listed = overview();
    let item = &listed["items"][0];
    assert_eq!(item["phase"], "running");
    assert_eq!(item["run_id"], run.run_id);
    assert_eq!(item["spec"], fixture.specification_id);
    assert_eq!(item["id"], fixture.conversation_id);
    assert_eq!(item["stop_requested"], false);
    assert_eq!(item["question_run_id"], Value::Null);
    let thread = || {
        dispatch(
            &app,
            json!({
                "op":"thread", "spec": fixture.specification_id, "id": fixture.conversation_id
            }),
        )
        .unwrap()
    };
    assert_eq!(thread()["run_id"], run.run_id);
    let request = json!({
        "op":"stop", "spec": fixture.specification_id, "id": fixture.conversation_id,
        "run_id": run.run_id,
    });
    for (field, value) in [
        ("run_id", fixture.run_id.as_str()),
        ("spec", "other"),
        ("id", "other"),
    ] {
        let mut stale = request.clone();
        stale[field] = json!(value);
        assert!(dispatch(&app, stale).is_err());
    }
    let denied =
        dispatch_with_admission(&app, request.clone(), &Cancellation::new(), Some(&Revoked));
    assert!(
        matches!(denied, Err(WorkbenchError::Unavailable(reason)) if reason == "phone is not admitted")
    );
    assert_eq!(thread()["stop_requested"], false);
    assert_eq!(
        dispatch(&app, request.clone()).unwrap()["stop_requested"],
        true
    );
    assert_eq!(thread()["stop_requested"], true);
    assert_eq!(overview()["items"][0]["stop_requested"], true);

    db.execute(
        "UPDATE specifications SET available=0 WHERE id=?1",
        [&fixture.specification_id],
    )
    .unwrap();
    assert_eq!(overview()["items"], json!([]));
    assert!(dispatch(&app, request).is_err());
}

#[test]
fn phone_work_reports_ordinary_async_questions_without_disclosing_the_prompt() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let db = fixture.database();
    let request = AgentQuestionRequest {
        request_id: "old-question".into(),
        questions: vec![AgentQuestion {
            id: "q".into(),
            header: "Audience".into(),
            question: "Who will read the plan?".into(),
            options: vec![],
            is_secret: false,
            is_other: true,
        }],
        is_blocking: false,
        is_async_message: true,
        approval: None,
    };
    db.execute("INSERT INTO agent_question_drafts(run_id,request_id,request,answers) VALUES(?1,?2,?3,'[]')",
        params![fixture.run_id, request.request_id, serde_json::to_string(&request).unwrap()]).unwrap();
    let overview = || dispatch(&app, json!({"op":"work"})).unwrap();
    let waiting = overview();
    assert_eq!(waiting["items"][0]["question_run_id"], fixture.run_id);
    assert!(waiting["items"][0]["run_id"].is_null());
    assert!(waiting["items"][0]["phase"].is_null());
    assert!(!waiting.to_string().contains("Who will read"));
    db.execute("UPDATE agent_question_drafts SET request=json_set(request,'$.questions[0].is_secret',json('true'))", []).unwrap();
    assert_eq!(overview()["items"], json!([]));
}

#[test]
fn phone_changes_and_diff_use_retained_evidence_and_reject_wrong_scope_or_paths() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let change = fixture.propose(&app);
    let list =
        json!({"op":"changes", "spec":fixture.specification_id, "id":fixture.conversation_id});
    let result = dispatch(&app, list.clone()).unwrap();
    let entry = &result["changes"][0];
    assert_eq!(entry["change_id"], change.summary.proposal_id);
    assert_eq!(entry["status"], "In review");
    assert_eq!(entry["files"], json!(["README.md", "rules.yaml"]));
    assert_eq!(result["truncated"], false);
    assert!(!result.to_string().contains("Align wording"));
    std::fs::write(fixture.root.join("spec/README.md"), "Later local edit").unwrap();
    let request = json!({"op":"diff", "spec":fixture.specification_id, "id":fixture.conversation_id,
        "change_id":change.summary.proposal_id, "path":"README.md"});
    let result = dispatch(&app, request.clone()).unwrap();
    assert_eq!(result["kind"], "modified");
    assert!(result["reason"].is_null());
    let text = result["diff"].as_str().unwrap();
    assert!(text.contains("-# Original\r\n") && text.contains("+# Revised\r\n"));
    assert!(!text.contains("Later local edit"));
    for (key, value) in [
        ("spec", "other"),
        ("id", "other"),
        ("path", "../README.md"),
        ("path", "another.md"),
        ("change_id", "unknown"),
    ] {
        let mut wrong = request.clone();
        wrong[key] = json!(value);
        assert!(dispatch(&app, wrong).is_err());
    }
    fixture
        .database()
        .execute(
            "UPDATE specifications SET available=0 WHERE id=?1",
            [&fixture.specification_id],
        )
        .unwrap();
    assert!(dispatch(&app, request).is_err());
    assert!(dispatch(&app, list).is_err());
}

#[test]
fn phone_diff_shows_one_sided_changes_and_refuses_oversized_text_without_partial_results() {
    assert!(
        format_diff("", "new")
            .unwrap()
            .contains("+new\n\\ No newline")
    );
    assert!(format_diff("old\n", "").unwrap().contains("-old\n"));
    assert!(format_diff("", &"x".repeat(MAX_DIFF_BYTES + 1)).is_none());
    assert!(format_diff(&"\n".repeat(10_001), "").is_none());
}
