//! The agent's look at a design through PeerSpec's tool server (SPEC-035 D7), with the host's
//! part played by the test: the pending look, the working-copy view it authorizes, the answer, the
//! stored picture and its join to the provider's step, and the looks that end without a picture.
use super::*;
use crate::agent::tools::{LOOK_TOOL, LiveTurn};
use crate::review::test_support::ProposalFixture;
use crate::{Cancellation, DesignViewRequest, DesignViewSource};
use serde_json::{Value, json};

const SCREEN: &str = "designs/home.html";

/// A PNG with the header of a `width` × `height` image (the core reads sizes from headers).
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0x12, 0x34, 0x56, 0x78]);
    bytes
}

/// A specification with one design, the fixture's run holding its context through the tool
/// server, and the server's url and token.
struct Looking {
    // Declared before the fixture, so the workbench closes before its folder is removed.
    app: Workbench,
    fixture: ProposalFixture,
    url: String,
    token: String,
    turn: LiveTurn,
    cancellation: Cancellation,
}

impl Looking {
    fn new(viewport: Option<(u32, u32)>) -> Self {
        let fixture = ProposalFixture::new();
        let folder = fixture.root.join("spec");
        std::fs::create_dir_all(folder.join("designs")).unwrap();
        std::fs::write(
            folder.join(SCREEN),
            "<!doctype html><title>Home</title><p>Hi</p>",
        )
        .unwrap();
        let app = fixture.app();
        let (url, token) = crate::agent::tools::tests::offered(&app.core, "context");
        let cancellation = Cancellation::new();
        let turn = LiveTurn {
            run_id: fixture.run_id.clone(),
            specification_id: Some(fixture.specification_id.clone()),
            folder,
            viewport,
            plugin_sessions: Vec::new(),
            purpose: crate::agent::companion::Purpose::Ordinary,
            cancellation: cancellation.clone(),
        };
        Self {
            app,
            fixture,
            url,
            token,
            turn,
            cancellation,
        }
    }

    /// The run holds the context while the returned hold lives.
    fn hold(&self) -> crate::agent::tools::TurnHold<'_> {
        self.app
            .core
            .peer_spec_tools()
            .hold("context", self.turn.clone())
    }

    /// Calls the look tool with `arguments` on a thread of its own.
    fn call(&self, arguments: Value) -> std::thread::JoinHandle<Value> {
        let (url, token) = (self.url.clone(), self.token.clone());
        std::thread::spawn(move || {
            crate::agent::tools::tests::post(
                &url,
                &token,
                json!({"jsonrpc":"2.0","id":7,"method":"tools/call",
                    "params":{"name":LOOK_TOOL,"arguments":arguments}}),
            )
            .1["result"]
                .clone()
        })
    }

    /// The look the host is asked for, once it is pending.
    fn pending(&self) -> PendingLook {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(look) = self.app.pending_looks().into_iter().next() {
                return look;
            }
            assert!(Instant::now() < deadline, "no look became pending");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn view(&self, run_id: &str) -> Result<crate::DesignView, WorkbenchError> {
        self.app.register_design_view(
            "capture",
            "http://peerspec-design.localhost",
            DesignViewRequest {
                specification_id: self.fixture.specification_id.clone(),
                relative_path: SCREEN.into(),
                source: DesignViewSource::AgentCopy {
                    run_id: run_id.into(),
                    variant: None,
                },
                replaces: None,
            },
            &Cancellation::new(),
        )
    }
}

fn tool_error(result: &Value) -> String {
    assert_eq!(result["isError"], true, "{result}");
    result["content"][0]["text"].as_str().unwrap().to_owned()
}

#[test]
fn a_look_renders_the_working_copy_and_returns_and_keeps_the_picture() {
    let looking = Looking::new(Some((390, 844)));
    let _hold = looking.hold();
    let notices = looking.app.latest_change_sequence();
    let call = looking.call(json!({"screen": SCREEN}));
    let look = looking.pending();
    // The request's viewport is the default size.
    assert_eq!(
        (look.screen_path.as_str(), look.width, look.height),
        (SCREEN, 390, 844)
    );
    assert_eq!(look.run_id, looking.fixture.run_id);
    assert!(
        looking
            .app
            .core
            .changes()
            .notices_after(notices)
            .iter()
            .any(|notice| notice.kind
                == ChangeKind::LookRequested {
                    look_id: look.look_id.clone()
                })
    );
    // While the look is pending the run's working copy can be shown, for its own specification.
    let view = looking.view(&looking.fixture.run_id).unwrap();
    looking.app.end_design_view("capture", &view.view_id);
    assert!(matches!(
        looking.view("another-run"),
        Err(WorkbenchError::Unavailable(_))
    ));

    let picture = png(390, 844);
    looking
        .app
        .answer_look(&look.look_id, CaptureResult::Captured(picture.clone()))
        .unwrap();
    let result = call.join().unwrap();
    assert_eq!(result["isError"], Value::Null, "{result}");
    assert_eq!(result["content"][0]["type"], "image");
    assert_eq!(result["content"][0]["mimeType"], "image/png");
    assert_eq!(
        result["content"][0]["data"],
        crate::base64::encode(&picture, crate::base64::STANDARD, true)
    );
    assert_eq!(
        result["content"][1],
        json!({"type":"text","text":"designs/home.html at 390 × 844"})
    );
    let receipt = crate::agent::observations::Tool::mcp("peerspec", "look_at_design")
        .unwrap()
        .receipt(&result)
        .unwrap();
    // The look ended: nothing is pending, the copy is no longer shown and a second answer is late.
    assert!(looking.app.pending_looks().is_empty());
    assert!(matches!(
        looking.view(&looking.fixture.run_id),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert!(matches!(
        looking
            .app
            .answer_look(&look.look_id, CaptureResult::Captured(png(1, 1))),
        Err(WorkbenchError::NotFound(_))
    ));

    // The picture is the run's evidence: served like an attachment and joined to the
    // provider's look step.
    let digest = crate::files::digest(&picture);
    let object = looking.app.referenced_attachment(&digest).unwrap();
    assert_eq!(object.media_type, "image/png");
    assert_eq!(std::fs::read(&object.path).unwrap(), picture);
    let step = |id: &str, detail: &str| {
        json!({"id": id, "step": {"kind": "ViewedImage", "label": SCREEN, "detail": detail,
            "started_at": null, "ended_at": null}})
    };
    looking
        .fixture
        .database()
        .execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.work_steps',json(?2)) WHERE id=?1",
            rusqlite::params![
                looking.fixture.run_id,
                json!([
                    step("a", crate::agent::observations::PENDING),
                    step("b", &receipt)
                ])
                .to_string()
            ],
        )
        .unwrap();
    let steps = looking
        .app
        .run_work_steps(&looking.fixture.run_id)
        .unwrap()
        .unwrap();
    // An unsuccessful call for the same screen cannot take the later successful call's image.
    assert_eq!(steps[0].picture, None);
    assert!(steps.iter().all(|step| step.detail.is_none()));
    assert_eq!(
        steps[1].picture,
        Some(LookedPicture {
            digest: digest.clone(),
            media_type: "image/png".into(),
            bytes: picture.len() as u64,
            screen_path: SCREEN.into(),
            width: 390,
            height: 844,
        })
    );
    let conversation = looking
        .app
        .conversation_work_steps(&looking.fixture.conversation_id)
        .unwrap();
    let run = conversation
        .iter()
        .find(|run| run.run_id == looking.fixture.run_id)
        .unwrap();
    assert_eq!(
        run.steps.as_ref().unwrap()[1]
            .picture
            .as_ref()
            .unwrap()
            .digest,
        digest
    );
}

#[test]
fn a_failed_capture_or_a_stopped_turn_ends_the_look_with_a_tool_error_and_keeps_nothing() {
    let looking = Looking::new(None);
    let _hold = looking.hold();
    let call = looking.call(json!({"screen": SCREEN, "width": 800}));
    let look = looking.pending();
    // Without a design request the height is 10/16 of the width.
    assert_eq!((look.width, look.height), (800, 500));
    looking
        .app
        .answer_look(
            &look.look_id,
            CaptureResult::Failed("the design did not finish loading".into()),
        )
        .unwrap();
    assert_eq!(
        tool_error(&call.join().unwrap()),
        "Couldn't show designs/home.html: the design did not finish loading"
    );

    let call = looking.call(json!({"screen": SCREEN}));
    let look = looking.pending();
    looking.cancellation.cancel();
    assert!(tool_error(&call.join().unwrap()).contains("stopped"));
    assert!(looking.app.pending_looks().is_empty());
    assert!(matches!(
        looking
            .app
            .answer_look(&look.look_id, CaptureResult::Captured(png(10, 10))),
        Err(WorkbenchError::NotFound(_))
    ));
    let stored: i64 = looking
        .fixture
        .database()
        .query_row("SELECT COUNT(*) FROM agent_looks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(stored, 0);
}

#[test]
fn a_look_names_a_design_of_the_working_folder_at_a_bounded_size() {
    let looking = Looking::new(None);
    let _hold = looking.hold();
    for (arguments, refusal) in [
        (json!({}), "`screen` names"),
        (json!({"screen": "../outside.html"}), "not a path inside"),
        (json!({"screen": "README.md"}), "not a design"),
        (json!({"screen": "designs/missing.html"}), "no design"),
        (json!({"screen": "C:home.html"}), "no design"),
        (
            json!({"screen": SCREEN, "width": 50}),
            "`width` is a whole number",
        ),
        (
            json!({"screen": SCREEN, "height": 100_000}),
            "`height` is a whole number",
        ),
    ] {
        assert!(
            tool_error(&looking.call(arguments.clone()).join().unwrap()).contains(refusal),
            "{arguments}"
        );
    }
    assert!(looking.app.pending_looks().is_empty());
}

#[test]
fn closing_ends_a_waiting_look() {
    let looking = Looking::new(None);
    let _hold = looking.hold();
    let call = looking.call(json!({"screen": SCREEN}));
    looking.pending();
    looking.app.core.design_looks().close();
    assert!(tool_error(&call.join().unwrap()).contains("closing"));
}

#[test]
fn a_picture_is_recorded_only_while_its_call_still_waits_for_it() {
    let looking = Looking::new(None);
    let _hold = looking.hold();
    let call = looking.call(json!({"screen": SCREEN}));
    let look = looking.pending();
    let looks = looking.app.core.design_looks();
    let committed = std::cell::Cell::new(false);
    let commit = || {
        committed.set(true);
        Err(WorkbenchError::Unavailable("committed".into()))
    };
    // Not taken yet, and a look the call already forgot: nothing is committed.
    assert!(matches!(
        looks.complete(&look.look_id, commit),
        Err(WorkbenchError::NotFound(_))
    ));
    assert!(matches!(
        looks.complete("unknown", commit),
        Err(WorkbenchError::NotFound(_))
    ));
    assert!(!committed.get());
    // Taken, it commits, and its error is the commit's.
    looks.take(&look.look_id).unwrap();
    assert!(matches!(
        looks.complete(&look.look_id, commit),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert!(committed.get());
    looking.cancellation.cancel();
    looking.app.core.design_looks().close();
    call.join().unwrap();
}
