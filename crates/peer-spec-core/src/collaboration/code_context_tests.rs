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
        distance: None,
        head_facts: None,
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
    let shown = status_with(vec![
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
    assert_eq!(
        status_with(vec![person("Ana", true, false, Some(host))]),
        None
    );
}

fn status_of(people: Vec<PresentPerson>) -> CodeContextStatus {
    status_with(people).unwrap()
}

fn status_with(people: Vec<PresentPerson>) -> Option<CodeContextStatus> {
    status(
        people,
        LocalCode::missing(CheckoutMissing::NotRead, Vec::new()),
    )
}

/// Removes a fixture folder when the test ends.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn at(head: &str) -> Option<RepositoryState> {
    Some(RepositoryState {
        branch: Some("main".into()),
        head: Some(head.into()),
        outside_spec_changes: false,
    })
}

#[test]
fn git_counts_how_far_each_head_is_from_the_host_and_nothing_is_guessed() {
    use crate::test_support::git::{repository, run};
    let folder = Folder(
        crate::test_support::non_repository_temp_dir()
            .join(format!("peer-distance-{}", uuid::Uuid::new_v4())),
    );
    let (repo, data) = (folder.0.join("repo"), folder.0.join("data"));
    std::fs::create_dir_all(&data).unwrap();
    // main: first, host, next; side: first, s1, s2; other: an unrelated root.
    let first = repository(&repo, &[("README.md", "x\n")]);
    let commit = |message: &str| {
        run(&repo, &["commit", "--allow-empty", "-m", message]);
        run(&repo, &["rev-parse", "HEAD"])
    };
    let host = commit("Host");
    let next = commit("Next");
    run(&repo, &["switch", "-c", "side", &first]);
    commit("Side one");
    let side = commit("Side two");
    run(&repo, &["switch", "--orphan", "other"]);
    let other = commit("Other root");
    let missing = "f".repeat(40);

    let mut people = vec![
        person("Ana", true, true, at(&host)),
        person("Ahead", false, false, at(&next)),
        person("Behind", false, false, at(&first)),
        person("Diverged", false, false, at(&side)),
        person("Missing", false, false, at(&missing)),
        person("Unrelated", false, false, at(&other)),
        person("Unlinked", false, false, None),
    ];
    let distances = CommitFacts::default();
    assert!(distances.attach(&mut people), "nothing is counted yet");
    let repositories: Vec<Option<RepositoryState>> = people
        .iter()
        .map(|person| person.repository.clone())
        .collect();
    let count = |folder: Option<&Path>| {
        distances
            .count(
                &data,
                folder,
                at(&host).as_ref(),
                repositories.iter().map(Option::as_ref),
                &Cancellation::new(),
            )
            .unwrap()
    };
    assert!(count(Some(&repo)));
    assert!(!distances.attach(&mut people), "every pair is counted");
    let shown = status_of(people);
    let distance = |ahead, behind| Some(CommitDistance { ahead, behind });
    let found: Vec<Option<CommitDistance>> =
        shown.people.iter().map(|person| person.distance).collect();
    assert_eq!(
        found,
        vec![
            None,
            distance(1, 0),
            distance(0, 1),
            distance(2, 1),
            None,
            None,
            None,
        ]
    );
    assert_eq!(shown.people[4].state, CodeContextState::DifferentCommit);

    // Counted distances stay; nothing new is found while the checkout stays. Without one every
    // HEAD becomes unknown, once.
    assert!(!count(Some(&repo)));
    assert!(count(None));
    assert!(!count(None));
    let mut again = vec![
        person("Ana", true, true, at(&host)),
        person("Ahead", false, false, at(&next)),
    ];
    assert!(!distances.attach(&mut again));
    assert_eq!(again[1].distance, distance(1, 0));

    // A pair not counted while this device lacked the commits is counted once it holds them.
    let later = CommitFacts::default();
    let pair = [at(&next)];
    let count_later = |folder: Option<&Path>| {
        later
            .count(
                &data,
                folder,
                at(&host).as_ref(),
                pair.iter().map(Option::as_ref),
                &Cancellation::new(),
            )
            .unwrap()
    };
    count_later(None);
    assert!(
        count_later(Some(&repo)),
        "counted once both commits are here"
    );
}

#[test]
fn only_the_most_recently_used_pairs_are_kept_and_never_one_in_use() {
    let mut counted = CountedPairs::default();
    let names: Vec<String> = (0..=KEPT_PAIRS).map(|index| index.to_string()).collect();
    let uncountable = Counted::Uncountable { held: true };
    for name in &names {
        let used = HashSet::from([("host", name.as_str())]);
        counted.update([(("host".to_owned(), name.clone()), uncountable)], &used);
    }
    assert_eq!(counted.pairs.len(), KEPT_PAIRS);
    assert!(
        counted.get("host", "0").is_none(),
        "the oldest pair is forgotten"
    );
    assert!(counted.get("host", &names[KEPT_PAIRS]).is_some());
    assert!(
        !counted.due("host", "1"),
        "a pair whose commits were both held stays counted"
    );
}

fn on(branch: Option<&str>, head: &str) -> Option<RepositoryState> {
    Some(RepositoryState {
        branch: branch.map(Into::into),
        head: Some(head.into()),
        outside_spec_changes: false,
    })
}

#[test]
fn git_tells_which_heads_are_here_and_which_branches_were_pushed_as_of_the_last_fetch() {
    use crate::test_support::git::{repository, run};
    use CommitAvailability::{Missing, Present};
    use RemoteBranchState::{NoRemote, NotPushed, Pushed, Unknown};
    let folder = Folder(
        crate::test_support::non_repository_temp_dir()
            .join(format!("peer-head-facts-{}", uuid::Uuid::new_v4())),
    );
    let (repo, data) = (folder.0.join("repo"), folder.0.join("data"));
    std::fs::create_dir_all(&data).unwrap();
    let pushed = repository(&repo, &[("README.md", "x\n")]);
    let check = |people: &[Option<RepositoryState>]| {
        let facts = CommitFacts::default();
        facts
            .count(
                &data,
                Some(&repo),
                None,
                people.iter().map(Option::as_ref),
                &Cancellation::new(),
            )
            .unwrap();
        let mut present: Vec<PresentPerson> = people
            .iter()
            .map(|repository| person("P", false, false, repository.clone()))
            .collect();
        assert!(!facts.attach(&mut present), "every HEAD is checked");
        present
            .into_iter()
            .map(|person| {
                person
                    .head_facts
                    .map(|facts| (facts.commit, facts.remote_branch))
            })
            .collect::<Vec<_>>()
    };

    // Without a remote nothing can be pushed.
    assert_eq!(
        check(&[on(Some("main"), &pushed)]),
        vec![Some((Present, NoRemote))]
    );

    let remote = folder.0.join("remote.git");
    run(
        &folder.0,
        &[
            "clone",
            "--bare",
            repo.to_str().unwrap(),
            remote.to_str().unwrap(),
        ],
    );
    run(
        &repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    run(&repo, &["fetch", "origin"]);
    run(&repo, &["commit", "--allow-empty", "-m", "Local"]);
    let local = run(&repo, &["rev-parse", "HEAD"]);
    let missing = "f".repeat(40);
    assert_eq!(
        check(&[
            on(Some("main"), &pushed),
            // A commit after the fetch is not on the remote's branch.
            on(Some("main"), &local),
            // A branch the remote never had.
            on(Some("feature/x"), &pushed),
            // A commit this repository lacks is on none of its branches.
            on(Some("main"), &missing),
            // Detached, or a name that cannot be a branch: nothing to look for.
            on(None, &pushed),
            on(Some("a..b"), &pushed),
            None,
        ]),
        vec![
            Some((Present, Pushed)),
            Some((Present, NotPushed)),
            Some((Present, NotPushed)),
            Some((Missing, NotPushed)),
            Some((Present, Unknown)),
            Some((Present, Unknown)),
            None,
        ]
    );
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
