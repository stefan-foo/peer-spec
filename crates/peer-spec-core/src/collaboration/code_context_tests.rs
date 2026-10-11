//! The divergence rule (D16) and the status interfaces show, without Git or a network.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn code(branch: Option<&str>, head: char, outside: bool) -> RepositoryState {
    RepositoryState {
        branch: branch.map(Into::into),
        head: Some(head.to_string().repeat(40)),
        outside_spec_changes: outside,
    }
}

fn person(
    label: &str,
    host: bool,
    own: bool,
    repository: Option<RepositoryState>,
) -> PresentPerson {
    PresentPerson {
        label: label.into(),
        pin: None,
        is_self: own,
        is_host: host,
        repository,
    }
}

#[test]
fn the_same_head_matches_whatever_the_branch() {
    let dev = code(Some("dev"), 'a', false);
    let new_branch = code(Some("feature/x"), 'a', false);
    assert_eq!(
        context_state(Some(&dev), Some(&new_branch)),
        CodeContextState::Matches
    );
    let detached = code(None, 'a', false);
    assert_eq!(
        context_state(Some(&dev), Some(&detached)),
        CodeContextState::Matches
    );
}

#[test]
fn a_different_head_or_outside_changes_diverge() {
    let host = code(Some("main"), 'a', false);
    assert_eq!(
        context_state(Some(&host), Some(&code(Some("main"), 'b', false))),
        CodeContextState::DifferentCommit
    );
    assert_eq!(
        context_state(Some(&host), Some(&code(Some("main"), 'a', true))),
        CodeContextState::UncommittedCode
    );
    // The host's own uncommitted code is reported on the host.
    let dirty = code(Some("main"), 'a', true);
    assert_eq!(
        context_state(Some(&dirty), Some(&dirty)),
        CodeContextState::UncommittedCode
    );
}

#[test]
fn no_checkout_or_nothing_to_compare_is_not_a_divergence() {
    let host = code(Some("main"), 'a', false);
    assert_eq!(
        context_state(Some(&host), None),
        CodeContextState::NoCodeContext
    );
    assert_eq!(context_state(None, Some(&host)), CodeContextState::Unknown);
    let unborn = RepositoryState {
        branch: Some("main".into()),
        head: None,
        outside_spec_changes: false,
    };
    assert_eq!(
        context_state(Some(&host), Some(&unborn)),
        CodeContextState::Unknown
    );
}

#[test]
fn the_status_names_everyone_and_warns_only_for_divergence() {
    let host = code(Some("main"), 'a', false);
    let shown = status(vec![
        person("Ana", true, false, Some(host.clone())),
        person("", false, true, Some(code(Some("feature/x"), 'b', false))),
        person("Bo", false, false, None),
    ])
    .unwrap();
    assert!(!shown.aligned);
    assert_eq!(shown.you.state, CodeContextState::DifferentCommit);
    assert_eq!(shown.you.branch.as_deref(), Some("feature/x"));
    assert_eq!(shown.you.head_short.as_deref(), Some("bbbbbbb"));
    assert_eq!(shown.people[0].state, CodeContextState::Matches);
    assert!(shown.people[0].is_host);
    assert_eq!(shown.people[2].state, CodeContextState::NoCodeContext);

    // An unlinked guest alone does not make anyone diverge.
    let unlinked = status_of(vec![
        person("Ana", true, false, Some(host.clone())),
        person("", false, true, None),
    ]);
    assert!(unlinked.aligned);
    assert_eq!(unlinked.you.state, CodeContextState::NoCodeContext);

    // Alone, the host is never warned.
    let alone = status_of(vec![person("Ana", true, true, Some(code(None, 'a', true)))]);
    assert!(alone.aligned);
    assert_eq!(alone.you.state, CodeContextState::UncommittedCode);

    // Without this device's person there is nothing to show.
    assert_eq!(status(vec![person("Ana", true, false, Some(host))]), None);
}

fn status_of(people: Vec<PresentPerson>) -> CodeContextStatus {
    status(people).unwrap()
}

#[test]
fn the_watch_refreshes_at_start_on_wake_and_stops_promptly() {
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&reads);
    let mut watch = CodeWatch::start(move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    assert!(crate::test_support::wait_until(
        Duration::from_secs(5),
        || reads.load(Ordering::SeqCst) == 1
    ));
    watch.wake();
    assert!(crate::test_support::wait_until(
        Duration::from_secs(5),
        || reads.load(Ordering::SeqCst) == 2
    ));
    let started = std::time::Instant::now();
    watch.stop();
    assert!(started.elapsed() < REFRESH_INTERVAL);
    let after = reads.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(reads.load(Ordering::SeqCst), after);
}
