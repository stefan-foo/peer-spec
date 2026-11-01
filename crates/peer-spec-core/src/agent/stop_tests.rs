//! A durable stop is observed during every provider setup phase within one second (REQ-054.3,
//! F-05). Each phase runs against a disposable JSONL provider that stalls in that phase; no model
//! service is contacted.
use super::*;
use crate::agent::{
    AgentConfiguration,
    providers::codex::{policy, prompt_protocol, transport::Transport},
};
use crate::review::test_support::ProposalFixture;
use std::path::{Path, PathBuf};

/// A provider that answers every request except `stall`, which it never answers. `schema` stalls
/// the prompt-protocol schema generator instead.
fn stalled_provider(directory: &Path, stall: &str) -> PathBuf {
    let schema_steps = if stall == "schema" {
        serde_json::json!([{"stall": true}])
    } else {
        serde_json::json!([])
    };
    crate::test_support::fake_provider::install(
        directory,
        &format!("provider-{}", stall.replace('/', "-")),
        &serde_json::json!({
            "schema": {"steps": schema_steps, "exit": 1},
            "rules": [
                {"method": stall, "steps": [{"stall": true}]},
                {"method": "model/list", "steps": [{"respond": {"data": [], "nextCursor": null}}]}
            ],
            // Codex's Windows sandbox is elevated, so the Windows runtime proof reaches its command.
            "default": [{"respond": {"config": {"windows": {"sandbox": "elevated"}}}}]
        }),
    )
}

fn configuration(executable: &Path) -> AgentConfiguration {
    AgentConfiguration {
        executable_path: executable.to_string_lossy().into_owned(),
        model: crate::agent::ModelRef::codex("fixture"),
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

/// The provider folder of `fixture`, with its scratch folder.
fn provider_folder(fixture: &ProposalFixture) -> (PathBuf, PathBuf) {
    let directory = fixture.root.join("providers");
    std::fs::create_dir_all(directory.join("scratch")).unwrap();
    let directory = crate::platform::canonicalize(&directory).unwrap();
    let scratch = directory.join("scratch");
    (directory, scratch)
}

#[test]
fn durable_stop_is_observed_during_every_transport_setup_phase_within_one_second() {
    let fixture = ProposalFixture::new();
    let (directory, scratch) = provider_folder(&fixture);

    let initialize = stalled_provider(&directory, "initialize");
    assert_stop_observed(&fixture, "process start and initialize", |stop| {
        Transport::spawn(&initialize, &directory, &scratch, &[], stop, false).map(drop)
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
fn durable_stop_is_observed_during_every_provider_check_within_one_second() {
    let fixture = ProposalFixture::new();
    let (directory, scratch) = provider_folder(&fixture);

    let discovery = stalled_provider(&directory, "model/list");
    assert_stop_observed(&fixture, "discovery", |stop| {
        policy::discover(
            &discovery,
            &directory,
            &scratch,
            &crate::agent::SessionSwitches::default(),
            stop,
        )
        .map(drop)
    });

    let schema = stalled_provider(&directory, "schema");
    assert_stop_observed(&fixture, "prompt protocol", |stop| {
        prompt_protocol::verify(
            &schema,
            &scratch,
            &[],
            stop,
            crate::agent::providers::codex::provider_cache::ProtocolContract::default(),
        )
        .map(drop)
    });

    let runtime = stalled_provider(&directory, "command/exec");
    assert_stop_observed(&fixture, "runtime proof", |stop| {
        policy::verify_runtime(
            &runtime,
            &runtime,
            &scratch,
            &configuration(&runtime),
            &crate::agent::policy::ContainmentPolicy {
                denied_reads: Vec::new(),
            },
            stop,
        )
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
