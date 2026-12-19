use super::*;
use serde_json::Value;

fn frame(value: Value) -> Frame {
    serde_json::from_value(value).unwrap()
}
fn started() -> Frame {
    frame(json!({"method":"turn/started","params":{"threadId":"thread","turn":{"id":"turn"}}}))
}
fn acknowledgement() -> Frame {
    frame(json!({"id":7,"result":{"turn":{"id":"turn"}}}))
}
fn result(text: &str) -> Frame {
    frame(
        json!({"method":"item/completed","params":{"threadId":"thread","turnId":"turn",
    "item":{"id":"final","type":"agentMessage","phase":"final_answer","text":text}}}),
    )
}
fn completed(status: &str) -> Frame {
    frame(
        json!({"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn","status":status}}}),
    )
}

#[test]
fn final_output_requires_matching_completion_and_acknowledgement_in_either_order() {
    for ack_first in [false, true] {
        let mut turn = RefinementTurn::default();
        turn.receive(&started(), "thread", 7).unwrap();
        if ack_first {
            turn.receive(&acknowledgement(), "thread", 7).unwrap();
        }
        let mut other = result(r#"{"refined_prompt":"Wrong thread"}"#);
        other.params["threadId"] = json!("other");
        turn.receive(&other, "thread", 7).unwrap();
        assert!(turn.final_item.is_none());
        turn.receive(&result(r#"{"refined_prompt":"Clear prompt"}"#), "thread", 7)
            .unwrap();
        assert!(turn.result().unwrap().is_none());
        turn.receive(&completed("completed"), "thread", 7).unwrap();
        if !ack_first {
            assert!(turn.result().unwrap().is_none());
            turn.receive(&acknowledgement(), "thread", 7).unwrap();
        }
        assert_eq!(turn.result().unwrap(), Some("Clear prompt".into()));
    }
}

#[test]
fn malformed_blank_oversize_and_conflicting_results_never_replace_a_draft() {
    for text in [
        "not json".into(),
        r#"{"refined_prompt":" "}"#.into(),
        r#"{"refined_prompt":"ok","extra":true}"#.into(),
        json!({"refined_prompt":"x".repeat(TEXT_LIMIT+1)}).to_string(),
    ] {
        let mut turn = RefinementTurn::default();
        turn.receive(&acknowledgement(), "thread", 7).unwrap();
        turn.receive(&result(&text), "thread", 7).unwrap();
        turn.receive(&completed("completed"), "thread", 7).unwrap();
        assert!(turn.result().is_err());
    }
    let mut turn = RefinementTurn::default();
    turn.receive(&acknowledgement(), "thread", 7).unwrap();
    turn.receive(&result(r#"{"refined_prompt":"one"}"#), "thread", 7)
        .unwrap();
    assert!(
        turn.receive(&result(r#"{"refined_prompt":"two"}"#), "thread", 7)
            .is_err()
    );
    assert!(turn.receive(&completed("failed"), "thread", 7).is_err());
    assert!(
        turn.receive(
            &frame(json!({"id":7,"result":{"turn":{"id":"different"}}})),
            "thread",
            7
        )
        .is_err()
    );
}

#[test]
fn commentary_and_async_messages_do_not_become_the_refined_draft() {
    let mut turn = RefinementTurn::default();
    turn.receive(&acknowledgement(), "thread", 7).unwrap();
    for (key, value) in [("phase", "commentary"), ("delivery", "async")] {
        let mut item = result("working");
        item.params["item"][key] = json!(value);
        turn.receive(&item, "thread", 7).unwrap();
    }
    turn.receive(&completed("completed"), "thread", 7).unwrap();
    assert!(turn.result().is_err());
}

#[test]
fn codex_error_guidance_is_retained_only_for_terminal_matching_refinement_events() {
    let mut turn = RefinementTurn::default();
    turn.receive(&acknowledgement(), "thread", 7).unwrap();
    let mut notification = frame(json!({"method":"error","params":{
        "threadId":"thread","turnId":"turn","willRetry":true,
        "error":{"codexErrorInfo":"unauthorized","message":"SECRET"}
    }}));
    turn.receive(&notification, "thread", 7).unwrap();
    notification.params["willRetry"] = json!(false);
    notification.params["turnId"] = json!("another-turn");
    turn.receive(&notification, "thread", 7).unwrap();
    notification.params["turnId"] = json!("turn");
    let error = turn
        .receive(&notification, "thread", 7)
        .unwrap_err()
        .to_string();
    assert!(error.contains("Sign in to ChatGPT again"));
    assert!(error.contains("Your draft was kept"));
    assert!(!error.contains("SECRET"));

    let mut terminal = completed("failed");
    terminal.params["turn"]["error"] =
        json!({"codexErrorInfo":"rateLimitExceeded","message":"SECRET"});
    let error = turn
        .receive(&terminal, "thread", 7)
        .unwrap_err()
        .to_string();
    assert!(error.contains("rate limited"));
    assert!(!error.contains("SECRET"));
}

#[test]
fn stalled_refinement_is_cancellable_and_timeout_is_bounded() {
    let root =
        std::env::temp_dir().join(format!("peer-refinement-provider-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let executable = crate::test_support::fake_provider::install(
        &root,
        "provider",
        &json!({
            "rules": [{"method": "initialize", "steps": [{"respond": {}}]}],
            "default": [{"stall": true}]
        }),
    );
    for cancel in [false, true] {
        let signal = Cancellation::new();
        let mut transport =
            Transport::spawn(&executable, &root, &root, &[], &(&signal).into(), false).unwrap();
        let id = transport.begin_request("turn/start", json!({})).unwrap();
        if cancel {
            signal.cancel();
        }
        let started = Instant::now();
        let error = drive(
            &mut transport,
            "thread",
            id,
            &signal,
            Duration::from_millis(30),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(if cancel { "cancelled" } else { "timed out" })
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }
    std::fs::remove_dir_all(root).unwrap();
}
