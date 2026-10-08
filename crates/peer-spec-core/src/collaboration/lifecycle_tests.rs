use super::*;
use crate::collaboration::identity::IdentityNamespace;
use crate::collaboration::protocol::scalar::WireUuid;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("peer-collaboration-{}", uuid::Uuid::new_v4())))
    }
    fn open(&self) -> Workbench {
        Workbench::open(Some(self.0.to_str().unwrap()), "test").unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct FakeComponent {
    running: AtomicBool,
    stops: AtomicUsize,
    fail: AtomicBool,
}
impl FakeComponent {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            running: AtomicBool::new(false),
            stops: AtomicUsize::new(0),
            fail: AtomicBool::new(false),
        })
    }
}
impl CollaborationComponent for FakeComponent {
    fn stop(&self) -> Result<(), CollaborationFailure> {
        self.running.store(false, Ordering::SeqCst);
        self.stops.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            Err(CollaborationFailure::ComponentShutdown)
        } else {
            Ok(())
        }
    }
}

#[test]
fn initial_off_and_on_off_persist_without_a_provider_or_auto_start() {
    let fixture = Fixture::new();
    let workbench = fixture.open();
    assert_eq!(
        workbench.collaboration_state().unwrap(),
        CollaborationState {
            phase: CollaborationPhase::Disabled,
            generation: Some(0)
        }
    );
    assert!(matches!(
        workbench.register_collaboration_component(FakeComponent::new()),
        Err(CollaborationGateError::Inactive)
    ));
    let namespace = workbench.collaboration_identity_namespace().unwrap();
    let state = workbench.set_collaboration_enabled(true).unwrap();
    assert_eq!(state.phase, CollaborationPhase::EnabledIdle);
    drop(workbench);
    let reopened = fixture.open();
    assert_eq!(reopened.collaboration_state().unwrap(), state);
    assert_eq!(
        reopened.collaboration_identity_namespace().unwrap(),
        namespace
    );
    let off = reopened.set_collaboration_enabled(false).unwrap();
    drop(reopened);
    assert_eq!(fixture.open().collaboration_state().unwrap(), off);
}

#[test]
fn missing_and_invalid_stored_state_are_typed_and_fail_closed() {
    for invalid in [false, true] {
        let fixture = Fixture::new();
        let workbench = fixture.open();
        if invalid {
            workbench.writer().unwrap().store.connection.execute_batch("PRAGMA ignore_check_constraints=ON; UPDATE collaboration_capability SET enabled=7,installation_uuid='bad';").unwrap();
        } else {
            workbench
                .writer()
                .unwrap()
                .store
                .connection
                .execute("DELETE FROM collaboration_capability", [])
                .unwrap();
        }
        drop(workbench);
        let reopened = fixture.open();
        let expected = if invalid {
            CollaborationFailure::InvalidStoredState
        } else {
            CollaborationFailure::MissingStoredState
        };
        assert_eq!(
            reopened.collaboration_state().unwrap(),
            CollaborationState {
                phase: CollaborationPhase::Failed(expected),
                generation: None
            }
        );
        assert_eq!(
            reopened.set_collaboration_enabled(true).unwrap().phase,
            CollaborationPhase::Failed(expected)
        );
        assert!(matches!(
            reopened.register_collaboration_component(FakeComponent::new()),
            Err(CollaborationGateError::Inactive)
        ));
    }
}

#[test]
fn disable_stops_all_owned_work_fences_late_callbacks_and_reenable_never_replays() {
    let fixture = Fixture::new();
    let workbench = fixture.open();
    workbench.set_collaboration_enabled(true).unwrap();
    // Listener, advertisement, browser, connection, retry, Follow and receipt-recovery grant.
    let mut components = Vec::new();
    for _ in 0..7 {
        let component = FakeComponent::new();
        let registration = workbench
            .register_collaboration_component(component.clone())
            .unwrap();
        registration
            .with_active(|| component.running.store(true, Ordering::SeqCst))
            .unwrap();
        components.push((component, registration));
    }
    assert_eq!(
        workbench.collaboration_state().unwrap().phase,
        CollaborationPhase::Active
    );
    // Repeating enable is idempotent and does not end an active session.
    workbench.set_collaboration_enabled(true).unwrap();
    assert_eq!(
        workbench.collaboration_state().unwrap().phase,
        CollaborationPhase::Active
    );
    workbench.set_collaboration_enabled(false).unwrap();
    for (component, registration) in &components {
        assert!(!component.running.load(Ordering::SeqCst));
        assert_eq!(component.stops.load(Ordering::SeqCst), 1);
        assert_eq!(
            registration.with_active(|| panic!("obsolete work")),
            Err(CollaborationGateError::Obsolete)
        );
    }
    workbench.set_collaboration_enabled(true).unwrap();
    assert_eq!(
        workbench.collaboration_state().unwrap().phase,
        CollaborationPhase::EnabledIdle
    );
    for (_, registration) in components {
        assert_eq!(
            registration.with_active(|| ()),
            Err(CollaborationGateError::Obsolete)
        );
        registration.stop();
    }
}

#[test]
fn failed_preference_commit_disables_runtime_and_leaves_the_durable_choice_unchanged() {
    let fixture = Fixture::new();
    let workbench = fixture.open();
    workbench.set_collaboration_enabled(true).unwrap();
    let component = FakeComponent::new();
    let registration = workbench
        .register_collaboration_component(component.clone())
        .unwrap();
    registration
        .with_active(|| component.running.store(true, Ordering::SeqCst))
        .unwrap();
    // The UPDATE succeeds; the deferred foreign key makes COMMIT itself fail.
    workbench.writer().unwrap().store.connection.execute_batch("CREATE TABLE collaboration_commit_blocker(capability INTEGER REFERENCES collaboration_capability(id) DEFERRABLE INITIALLY DEFERRED); CREATE TRIGGER fail_collaboration AFTER UPDATE ON collaboration_capability BEGIN INSERT INTO collaboration_commit_blocker VALUES(2); END;").unwrap();
    assert_eq!(
        workbench.set_collaboration_enabled(false).unwrap().phase,
        CollaborationPhase::Failed(CollaborationFailure::PreferenceWrite)
    );
    assert!(!component.running.load(Ordering::SeqCst));
    assert_eq!(
        registration.with_active(|| ()),
        Err(CollaborationGateError::Obsolete)
    );
    assert!(
        read_capability(&workbench.writer().unwrap().store.connection)
            .unwrap()
            .enabled
    );
    assert_eq!(
        workbench
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT count(*) FROM collaboration_commit_blocker",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    workbench
        .writer()
        .unwrap()
        .store
        .connection
        .execute_batch("DROP TRIGGER fail_collaboration;")
        .unwrap();
    assert_eq!(
        workbench.set_collaboration_enabled(false).unwrap().phase,
        CollaborationPhase::Disabled
    );
    workbench.writer().unwrap().store.connection.execute_batch("CREATE TRIGGER fail_enable BEFORE UPDATE ON collaboration_capability BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert_eq!(
        workbench.set_collaboration_enabled(true).unwrap().phase,
        CollaborationPhase::Failed(CollaborationFailure::PreferenceWrite)
    );
    assert!(
        !read_capability(&workbench.writer().unwrap().store.connection)
            .unwrap()
            .enabled
    );
}

#[test]
fn another_local_workbench_cannot_change_the_same_installation() {
    let fixture = Fixture::new();
    let workbench = fixture.open();
    workbench.set_collaboration_enabled(true).unwrap();
    assert!(matches!(
        Workbench::open(Some(fixture.0.to_str().unwrap()), "second"),
        Err(WorkbenchError::StoreRefused(_))
    ));
    workbench.close().unwrap();
    assert_eq!(
        fixture.open().collaboration_state().unwrap().phase,
        CollaborationPhase::EnabledIdle
    );
}

#[test]
fn stop_failure_prevents_reenable_until_security_teardown_settles() {
    let fixture = Fixture::new();
    let workbench = fixture.open();
    workbench.set_collaboration_enabled(true).unwrap();
    let component = FakeComponent::new();
    component.fail.store(true, Ordering::SeqCst);
    let token = workbench
        .register_collaboration_component(component.clone())
        .unwrap();
    assert_eq!(
        workbench.set_collaboration_enabled(false).unwrap().phase,
        CollaborationPhase::Failed(CollaborationFailure::ComponentShutdown)
    );
    assert_eq!(
        workbench.set_collaboration_enabled(true).unwrap().phase,
        CollaborationPhase::Failed(CollaborationFailure::ComponentShutdown)
    );
    component.fail.store(false, Ordering::SeqCst);
    assert_eq!(
        workbench.set_collaboration_enabled(true).unwrap().phase,
        CollaborationPhase::EnabledIdle
    );
    assert_eq!(
        token.with_active(|| ()),
        Err(CollaborationGateError::Obsolete)
    );
}

#[test]
fn callbacks_and_disable_are_serialized_and_close_stops_forgotten_registrations() {
    let fixture = Fixture::new();
    let workbench = Arc::new(fixture.open());
    workbench.set_collaboration_enabled(true).unwrap();
    let component = FakeComponent::new();
    let token = workbench
        .register_collaboration_component(component.clone())
        .unwrap();
    let effects = Arc::new(AtomicUsize::new(0));
    let count = effects.clone();
    let worker = std::thread::spawn(move || {
        while token
            .with_active(|| {
                count.fetch_add(1, Ordering::SeqCst);
            })
            .is_ok()
        {}
        token
    });
    workbench.set_collaboration_enabled(false).unwrap();
    let after_disable = effects.load(Ordering::SeqCst);
    let token = worker.join().unwrap();
    assert_eq!(effects.load(Ordering::SeqCst), after_disable);
    workbench.set_collaboration_enabled(true).unwrap();
    let new_component = FakeComponent::new();
    drop(
        workbench
            .register_collaboration_component(new_component.clone())
            .unwrap(),
    );
    workbench.close().unwrap();
    assert_eq!(new_component.stops.load(Ordering::SeqCst), 1);
    assert!(matches!(
        workbench.collaboration_state(),
        Err(WorkbenchError::Closed(_))
    ));
    assert!(matches!(
        workbench.register_collaboration_component(FakeComponent::new()),
        Err(CollaborationGateError::Inactive)
    ));
    assert_eq!(
        token.with_active(|| ()),
        Err(CollaborationGateError::Obsolete)
    );
}

#[test]
fn invalid_uuid_cannot_become_an_identity_namespace() {
    let fixture = Fixture::new();
    let workbench = fixture.open();
    let uuid = WireUuid(uuid::Uuid::new_v4());
    assert_ne!(
        workbench.collaboration_identity_namespace().unwrap(),
        IdentityNamespace::for_installation(uuid)
    );
    workbench
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE collaboration_capability SET installation_uuid=?1",
            ["z".repeat(36)],
        )
        .unwrap();
    assert!(workbench.collaboration_identity_namespace().is_err());
}

#[test]
fn disable_fences_callbacks_even_while_bounded_startup_is_finishing() {
    let fixture = Fixture::new();
    let workbench = Arc::new(fixture.open());
    workbench.set_collaboration_enabled(true).unwrap();
    let component = FakeComponent::new();
    let (started, starting) = std::sync::mpsc::channel();
    let (finish, finishing) = std::sync::mpsc::channel();
    let startup_workbench = Arc::clone(&workbench);
    let startup_component = Arc::clone(&component);
    let startup = std::thread::spawn(move || {
        startup_workbench.start_collaboration_component(startup_component, |token| {
            started.send(token).unwrap();
            finishing
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            Ok::<_, CollaborationGateError>(())
        })
    });
    let token = starting
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let disabling_workbench = Arc::clone(&workbench);
    let disabling = std::thread::spawn(move || {
        disabling_workbench
            .set_collaboration_enabled(false)
            .unwrap()
    });
    assert!(crate::test_support::wait_until(
        std::time::Duration::from_secs(2),
        || workbench.collaboration_state().unwrap().phase == CollaborationPhase::ShuttingDown
    ));
    assert!(token.with_active(|| ()).is_err());
    finish.send(()).unwrap();
    assert!(startup.join().unwrap().is_err());
    assert_eq!(
        disabling.join().unwrap().phase,
        CollaborationPhase::Disabled
    );
    assert_eq!(component.stops.load(Ordering::SeqCst), 1);
}
