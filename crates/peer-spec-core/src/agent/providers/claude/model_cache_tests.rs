//! SPEC-021 REQ-140.1: discovery runs once per program identity and discovery invocation; a
//! replaced program, another invocation or a refresh discovers again; lookups that must not
//! start a process answer only from the cache; the fallback is kept with its reason.
use super::*;
use crate::agent::ModelSource;
use crate::test_support::fake_provider;
use serde_json::{Value, json};
use std::path::PathBuf;

struct Fixture {
    folder: PathBuf,
    executable: PathBuf,
    log: PathBuf,
}

impl Fixture {
    fn new(mut script: Value) -> Self {
        let folder = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-claude-model-cache-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let folder = crate::platform::canonicalize(&folder).unwrap();
        let log = folder.join("discovery.jsonl");
        script["discovery_log"] = json!(log);
        let executable = fake_provider::install_claude(&folder, &script);
        Self {
            folder,
            executable,
            log,
        }
    }

    fn models(&self, cache: &ClaudeModelCache, freshness: Freshness) -> ClaudeModels {
        cache
            .models(
                None,
                &self.executable,
                &self.folder,
                &self.folder,
                freshness,
                &Cancellation::new(),
            )
            .unwrap()
    }

    fn discoveries(&self) -> usize {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .count()
    }

    fn settings(&self) -> ClaudeCodeSettings {
        ClaudeCodeSettings {
            enabled: true,
            executable_path: Some(self.executable.to_string_lossy().into_owned()),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.folder).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

#[test]
fn discovery_is_cached_by_program_identity_and_refreshed_on_request() {
    let fixture = Fixture::new(json!({}));
    let cache = ClaudeModelCache::default();
    assert!(
        cache.known(&fixture.settings()).is_none(),
        "nothing is known before a discovery"
    );
    let first = fixture.models(&cache, Freshness::Cached);
    let second = fixture.models(&cache, Freshness::Cached);
    assert_eq!(first, second);
    assert_eq!(first.source, ModelSource::Program);
    assert_eq!(fixture.discoveries(), 1, "a hit starts nothing");
    assert_eq!(cache.known(&fixture.settings()), Some(first.clone()));
    assert!(
        cache
            .known(&ClaudeCodeSettings {
                enabled: false,
                ..fixture.settings()
            })
            .is_none(),
        "a turned-off Claude Code knows no models"
    );

    fixture.models(&cache, Freshness::Refresh);
    assert_eq!(fixture.discoveries(), 2, "Refresh models discovers again");

    fake_provider::change_bytes(&fixture.executable, "replaced");
    assert!(
        cache.known(&fixture.settings()).is_none(),
        "a replaced program is not known until it is discovered"
    );
    fixture.models(&cache, Freshness::Cached);
    assert_eq!(fixture.discoveries(), 3, "a replaced program is a miss");
    assert!(cache.known(&fixture.settings()).is_some());
}

#[test]
fn cached_version_is_reused_for_an_unchanged_program_and_invalidated_on_replacement() {
    let fixture = Fixture::new(json!({}));
    let cache = ClaudeModelCache::default();
    let read = || cache.require_ready(&fixture.settings(), &fixture.folder, &Cancellation::new());
    assert_eq!(read().unwrap(), fixture.executable);
    // Change only the scripted replies, leaving the executable untouched.
    // A repeated version check would reject the old version before reading auth.
    fake_provider::write_script(
        &fixture.executable,
        &json!({"version":"1.0.0", "auth":{"loggedIn":false, "authMethod":"none"}}),
    );
    assert!(read().unwrap_err().to_string().contains("not signed in"));
    fake_provider::write_script(&fixture.executable, &json!({"version":"1.0.0"}));
    assert_eq!(read().unwrap(), fixture.executable);
    fake_provider::change_bytes(&fixture.executable, "replacement");
    assert!(read().unwrap_err().to_string().contains("older than"));
}

/// A focus check republishes cached models; an earlier refresh that subsequently completes
/// must leave the same list available to new composers and turns.
#[test]
fn a_late_refresh_keeps_the_models_a_newer_status_read_accepted() {
    let fixture = Fixture::new(json!({}));
    let cache = ClaudeModelCache::default();
    let current = fixture.models(&cache, Freshness::Cached);
    let earlier = model_reads::next_read();
    let settings_read = |read, freshness| {
        cache
            .models(
                Some(read),
                &fixture.executable,
                &fixture.folder,
                &fixture.folder,
                freshness,
                &Cancellation::new(),
            )
            .unwrap()
    };
    assert_eq!(
        settings_read(model_reads::next_read(), Freshness::Cached),
        current
    );
    fake_provider::write_script(&fixture.executable, &json!({"discovery":"refuse"}));
    assert_eq!(settings_read(earlier, Freshness::Refresh), current);
    assert_eq!(cache.known(&fixture.settings()), Some(current));
}

/// The key covers the discovery invocation: an entry for the same program under another
/// invocation is a miss, and the digest changes with the environment discovery adds.
#[test]
fn discovery_is_cached_by_the_discovery_invocation() {
    let fixture = Fixture::new(json!({}));
    let cache = ClaudeModelCache::default();
    let program = cache
        .digests
        .identity(&fixture.executable, "Claude Code")
        .unwrap();
    cache.lock().insert(
        CacheKey {
            program,
            configuration: "another invocation",
        },
        ModelObservation {
            read: model_reads::next_read(),
            models: ClaudeModels::curated("stale".into()),
        },
    );
    let models = fixture.models(&cache, Freshness::Cached);
    assert_eq!(models.source, ModelSource::Program);
    assert_eq!(fixture.discoveries(), 1);

    let invocation = invocation::discovery_command(&fixture.executable);
    let mut telemetry_on = invocation::discovery_command(&fixture.executable);
    telemetry_on.env_remove("DISABLE_TELEMETRY");
    let mut another_argument = invocation::discovery_command(&fixture.executable);
    another_argument.arg("--verbose");
    let digest = command_digest(&invocation);
    assert_eq!(
        digest,
        command_digest(&invocation::discovery_command(&fixture.executable))
    );
    assert_eq!(
        digest,
        configuration_digest(),
        "the executable is not part of it"
    );
    assert_ne!(digest, command_digest(&telemetry_on));
    assert_ne!(digest, command_digest(&another_argument));
}

/// SCN-408: a failed discovery's fallback is kept with its reason, so turns use what the status
/// reported until Refresh models tries again.
#[test]
fn the_fallback_is_kept_until_a_refresh() {
    let fixture = Fixture::new(json!({"discovery": "refuse"}));
    let cache = ClaudeModelCache::default();
    let models = fixture.models(&cache, Freshness::Cached);
    assert!(matches!(models.source, ModelSource::Curated { .. }));
    assert_eq!(fixture.models(&cache, Freshness::Cached), models);
    assert_eq!(fixture.discoveries(), 1);
    fixture.models(&cache, Freshness::Refresh);
    assert_eq!(fixture.discoveries(), 2);
}

/// A status read asks only a program it found ready or signed out; otherwise the curated list
/// carries why, and a turned-off Claude Code lists nothing.
#[test]
fn a_status_without_a_program_to_ask_reports_the_curated_list_and_why() {
    let fixture = Fixture::new(json!({}));
    let cache = ClaudeModelCache::default();
    let status = |state: InstallState| {
        ProviderStatus::new(
            crate::agent::ProviderKind::ClaudeCode,
            true,
            Some(fixture.executable.to_string_lossy().into_owned()),
            None,
            state,
            crate::agent::SignInState::NotSignedIn,
        )
    };
    let read = |status: ProviderStatus| {
        let (status, models) = cache
            .for_status(
                model_reads::next_read(),
                status,
                &fixture.folder,
                Freshness::Cached,
                &Cancellation::new(),
            )
            .unwrap();
        (status.model_source, models)
    };
    let (source, models) = read(status(InstallState::NotSignedIn));
    assert_eq!(source, ModelSource::Program);
    assert_eq!(models.len(), 3);
    assert_eq!(fixture.discoveries(), 1);

    let (source, models) = read(status(InstallState::TooOld {
        minimum: "2.1.296".into(),
    }));
    assert!(
        matches!(&source, ModelSource::Curated { reason } if reason.contains("older than 2.1.296")),
        "{source:?}"
    );
    assert_eq!(models, super::super::models::models());
    assert_eq!(fixture.discoveries(), 1, "a too old program is not asked");

    let (_, models) = read(ProviderStatus::disabled(
        crate::agent::ProviderKind::ClaudeCode,
    ));
    assert!(models.is_empty());
}
