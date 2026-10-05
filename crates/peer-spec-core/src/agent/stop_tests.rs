//! A durable stop is observed during every provider setup phase within one second (REQ-054.3,
//! F-05). Each phase runs against a disposable JSONL provider that stalls in that phase; no model
//! service is contacted.
use super::*;
use crate::agent::{AgentConfiguration, policy, prompt_protocol, transport::Transport};
use crate::review::test_support::ProposalFixture;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A provider that answers every request except `stall`, which it never answers. `schema` stalls
/// the prompt-protocol schema generator instead.
fn stalled_provider(directory: &Path, stall: &str) -> PathBuf {
    let path = directory.join(format!("provider-{}", stall.replace('/', "-")));
    let script = r#"#!/usr/bin/python3
import json, sys, time
stall = STALL
if len(sys.argv) > 2 and sys.argv[2] == 'generate-json-schema':
    if stall == 'schema':
        time.sleep(60)
    sys.exit(1)
for line in sys.stdin:
    request = json.loads(line)
    if 'id' not in request:
        continue
    if request['method'] == stall:
        time.sleep(60)
        continue
    result = {'data': [], 'nextCursor': None} if request['method'] == 'model/list' else {'config': {}}
    print(json.dumps({'id': request['id'], 'result': result}), flush=True)
"#
    .replace("STALL", &serde_json::to_string(stall).unwrap());
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    path
}

fn configuration(executable: &Path) -> AgentConfiguration {
    AgentConfiguration {
        executable_path: executable.to_string_lossy().into_owned(),
        model: "fixture".into(),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: false,
        debug_diagnostics: false,
    }
}

/// Runs `phase` with a run checkpoint, commits the durable stop 300 ms later and asserts that the
/// checkpoint observed cancellation within one second of the commit, independently of teardown.
fn assert_stop_observed(
    fixture: &ProposalFixture,
    phase: &str,
    run: impl FnOnce(&StopCheckpoint) -> Result<(), WorkbenchError>,
) {
    let app = fixture.app();
    let database = fixture.database();
    database
        .execute("DELETE FROM agent_reservations", [])
        .unwrap();
    database.execute(
        "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'fixture-owner')",
        rusqlite::params![fixture.run_id, fixture.conversation_id, fixture.specification_id],
    ).unwrap();
    let stop = StopCheckpoint::for_run(app.core.clone(), &fixture.run_id, &Cancellation::new());
    let path = fixture.root.join("state/workbench.sqlite");
    let requester = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        rusqlite::Connection::open(path)
            .unwrap()
            .execute("UPDATE agent_reservations SET cancel_requested=1", [])
            .unwrap();
        Instant::now()
    });
    let token = stop.cancellation().clone();
    let observer = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while token.check().is_ok() {
            assert!(Instant::now() < deadline, "stop was never observed");
            std::thread::sleep(Duration::from_millis(1));
        }
        Instant::now()
    });
    let error = run(&stop).unwrap_err();
    let observed = observer.join().unwrap();
    let requested = requester.join().unwrap();
    assert!(
        matches!(error, WorkbenchError::Cancelled(_)),
        "{phase}: {error}"
    );
    assert!(
        observed.duration_since(requested) <= Duration::from_secs(1),
        "{phase} observed the stop after {:?}",
        observed.duration_since(requested)
    );
}

#[test]
fn durable_stop_is_observed_during_every_setup_phase_within_one_second() {
    let fixture = ProposalFixture::new();
    let directory = fixture.root.join("providers");
    std::fs::create_dir_all(directory.join("scratch")).unwrap();
    let directory = directory.canonicalize().unwrap();
    let scratch = directory.join("scratch");

    let initialize = stalled_provider(&directory, "initialize");
    assert_stop_observed(&fixture, "process start and initialize", |stop| {
        Transport::spawn(&initialize, &directory, &scratch, &[], stop, false).map(drop)
    });

    let discovery = stalled_provider(&directory, "model/list");
    assert_stop_observed(&fixture, "discovery", |stop| {
        policy::discover(&discovery, &directory, &scratch, None, stop, false).map(drop)
    });

    let schema = stalled_provider(&directory, "schema");
    assert_stop_observed(&fixture, "prompt protocol", |stop| {
        prompt_protocol::verify(&schema, &scratch, stop)
    });

    let runtime = stalled_provider(&directory, "command/exec");
    assert_stop_observed(&fixture, "runtime proof", |stop| {
        policy::verify_runtime(&runtime, &scratch, &configuration(&runtime), stop)
    });

    let integrations = stalled_provider(&directory, "config/read");
    assert_stop_observed(&fixture, "integration settings", |stop| {
        let mut transport =
            Transport::spawn(&integrations, &directory, &scratch, &[], stop, false)?;
        policy::verify_integrations(&mut transport, &directory).map(drop)
    });

    let thread = stalled_provider(&directory, "thread/start");
    assert_stop_observed(&fixture, "thread start", |stop| {
        let mut transport = Transport::spawn(&thread, &directory, &scratch, &[], stop, false)?;
        transport
            .request("thread/start", serde_json::json!({}))
            .map(drop)
    });
}

#[test]
fn an_unreadable_stop_flag_is_retried_and_a_later_stop_is_still_observed() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let database = fixture.database();
    database
        .execute("DELETE FROM agent_reservations", [])
        .unwrap();
    database.execute(
        "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'fixture-owner')",
        rusqlite::params![fixture.run_id, fixture.conversation_id, fixture.specification_id],
    ).unwrap();
    let stop = StopCheckpoint::for_run(app.core.clone(), &fixture.run_id, &Cancellation::new());
    database
        .execute_batch("ALTER TABLE agent_reservations RENAME TO hidden_reservations;")
        .unwrap();
    assert!(
        stop.check().is_ok(),
        "a failed read is retried, not taken for a stop"
    );
    database
        .execute_batch(
            "ALTER TABLE hidden_reservations RENAME TO agent_reservations;
             UPDATE agent_reservations SET cancel_requested=1;",
        )
        .unwrap();
    std::thread::sleep(DURABLE_INTERVAL);
    assert!(matches!(stop.check(), Err(WorkbenchError::Cancelled(_))));
}
