//! Catalog presentation parity with the rules that used to live in `CatalogOrdering.swift`,
//! `SpecificationArchive.swift`, `RepositoryWorkspace.swift` and `WorkbenchViewModel.swift`
//! (REQ-047.1), checked on hand-built snapshots without a workbench.
use super::*;

fn specification(
    id: &str,
    title: &str,
    project: Option<&str>,
    relative: &str,
    available: bool,
    modified_at: Option<i64>,
    last_activity_at: Option<&str>,
) -> SpecificationRow {
    SpecificationRow {
        id: id.into(),
        project_id: project.map(Into::into),
        title: title.into(),
        path: match project {
            Some(project) => format!("/work/{project}/{relative}"),
            None => format!("/standalone/{title}"),
        },
        relative_path: relative.into(),
        available,
        modified_at,
        last_activity_at: last_activity_at.map(Into::into),
        cloud_synced: Some(false),
    }
}

/// A specification that is available, with the title as its folder name.
fn spec(id: &str, title: &str, project: &str) -> SpecificationRow {
    specification(
        id,
        title,
        Some(project),
        &format!("specs/{title}"),
        true,
        None,
        None,
    )
}

fn project(id: &str, specifications: Vec<SpecificationRow>) -> ProjectRow {
    ProjectRow {
        id: id.into(),
        label: id.to_uppercase(),
        path: format!("/work/{id}"),
        roots: vec!["specs".into()],
        specifications,
        warnings: Vec::new(),
        catalog_generation: 1,
        trust: crate::ProjectTrust::Trusted,
        cloud_synced: Some(false),
    }
}

fn sort(projects: ProjectSort, specifications: SpecificationSort, manual: &[&str]) -> CatalogSort {
    CatalogSort {
        projects,
        specifications,
        manual_project_order: manual.iter().map(|id| (*id).into()).collect(),
    }
}

fn manual() -> CatalogSort {
    sort(
        ProjectSort::Manual,
        SpecificationSort::AlphabeticalAscending,
        &[],
    )
}

fn ids(rows: &[ProjectRow]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

fn spec_ids(rows: &[SpecificationRow]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

fn view(
    catalog: &CatalogSnapshot,
    sort: &CatalogSort,
    query: &str,
    visibility: CatalogVisibility,
) -> CatalogPresentation {
    present(1, catalog, sort, query, &HashMap::new(), visibility)
}

fn snapshot(projects: Vec<ProjectRow>) -> CatalogSnapshot {
    CatalogSnapshot {
        projects,
        standalone_specs: Vec::new(),
    }
}

/// Newest available modification wins; unavailable specifications and unknown dates rank last;
/// ties fall back to the saved manual order, then to catalog order.
#[test]
fn projects_sort_by_newest_available_update_with_manual_order_as_tie_break() {
    let dated = |id: &str, modified: Option<i64>, available: bool| {
        specification(id, id, Some("p"), id, available, modified, None)
    };
    let catalog = snapshot(vec![
        project("a", vec![dated("a1", Some(10), true)]),
        project(
            "b",
            vec![dated("b1", Some(30), false), dated("b2", Some(20), true)],
        ),
        project("c", vec![dated("c1", None, true)]),
        project("d", vec![dated("d1", Some(20), true)]),
        project("e", Vec::new()),
    ]);
    let by_update = |manual: &[&str]| {
        let sort = sort(
            ProjectSort::LastUpdate,
            SpecificationSort::AlphabeticalAscending,
            manual,
        );
        let view = view(&catalog, &sort, "", CatalogVisibility::Sidebar);
        view.projects
            .iter()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>()
    };
    // b and d tie on 20 (b's 30 is unavailable); c and e have no date. Catalog order breaks ties.
    assert_eq!(by_update(&[]), ["b", "d", "a", "c", "e"]);
    // The saved manual order breaks them first.
    assert_eq!(by_update(&["d", "b", "e"]), ["d", "b", "a", "e", "c"]);
}

#[test]
fn projects_sort_by_latest_available_activity() {
    let active = |id: &str, at: Option<&str>, available: bool| {
        specification(id, id, Some("p"), id, available, None, at)
    };
    let catalog = snapshot(vec![
        project("a", vec![active("a1", Some("2026-01-01T00:00:00Z"), true)]),
        project("b", vec![active("b1", Some("2026-03-01T00:00:00Z"), false)]),
        project("c", vec![active("c1", Some("2026-02-01T00:00:00Z"), true)]),
    ]);
    let sort = sort(
        ProjectSort::LastActivity,
        SpecificationSort::AlphabeticalAscending,
        &[],
    );
    let view = view(&catalog, &sort, "", CatalogVisibility::Sidebar);
    assert_eq!(ids(&view.projects), ["c", "a", "b"]);
}

/// Saved identities come first in their saved order; every other project follows in catalog order.
#[test]
fn manual_order_ranks_saved_projects_before_unknown_ones() {
    let catalog = snapshot(vec![
        project("a", Vec::new()),
        project("b", Vec::new()),
        project("c", Vec::new()),
        project("d", Vec::new()),
    ]);
    let sort = sort(
        ProjectSort::Manual,
        SpecificationSort::AlphabeticalAscending,
        &["gone", "c", "a"],
    );
    let view = view(&catalog, &sort, "", CatalogVisibility::Sidebar);
    assert_eq!(ids(&view.projects), ["c", "a", "b", "d"]);
}

#[test]
fn specifications_sort_by_update_with_unknown_dates_last_and_name_as_tie_break() {
    let dated = |id: &str, title: &str, modified: Option<i64>| {
        specification(
            id,
            title,
            Some("p"),
            &format!("specs/{id}"),
            true,
            modified,
            None,
        )
    };
    let catalog = snapshot(vec![project(
        "p",
        vec![
            dated("1", "Zulu", Some(5)),
            dated("2", "Alpha", None),
            dated("3", "Mike", Some(5)),
            dated("4", "Bravo", Some(9)),
        ],
    )]);
    let sort = sort(ProjectSort::Manual, SpecificationSort::LastUpdate, &[]);
    let view = view(&catalog, &sort, "", CatalogVisibility::Sidebar);
    assert_eq!(
        spec_ids(&view.projects[0].specifications),
        ["4", "3", "1", "2"]
    );
}

#[test]
fn specifications_sort_by_activity_with_unknown_activity_last() {
    let active = |id: &str, title: &str, at: Option<&str>| {
        specification(id, title, Some("p"), &format!("specs/{id}"), true, None, at)
    };
    let catalog = snapshot(vec![project(
        "p",
        vec![
            active("1", "Alpha", None),
            active("2", "Bravo", Some("2026-01-01T00:00:00Z")),
            active("3", "Charlie", Some("2026-02-01T00:00:00Z")),
        ],
    )]);
    let sort = sort(ProjectSort::Manual, SpecificationSort::LastActivity, &[]);
    let view = view(&catalog, &sort, "", CatalogVisibility::Sidebar);
    assert_eq!(spec_ids(&view.projects[0].specifications), ["3", "2", "1"]);
}

/// Names compare folded and with numbers by value; descending reverses only the name order, so
/// equal names keep ascending relative-path order.
#[test]
fn specifications_sort_alphabetically_with_numbers_by_value() {
    let named = |id: &str, title: &str, relative: &str| {
        specification(id, title, Some("p"), relative, true, None, None)
    };
    let catalog = snapshot(vec![project(
        "p",
        vec![
            named("1", "spec 10", "specs/a"),
            named("2", "Spec 2", "specs/b"),
            named("3", "Éclair", "specs/c"),
            named("4", "Spec 2", "specs/a"),
            named("5", "apple", "specs/d"),
        ],
    )]);
    let ascending = sort(
        ProjectSort::Manual,
        SpecificationSort::AlphabeticalAscending,
        &[],
    );
    let view_ascending = view(&catalog, &ascending, "", CatalogVisibility::Sidebar);
    assert_eq!(
        spec_ids(&view_ascending.projects[0].specifications),
        ["5", "3", "4", "2", "1"]
    );
    let descending = sort(
        ProjectSort::Manual,
        SpecificationSort::AlphabeticalDescending,
        &[],
    );
    let view_descending = view(&catalog, &descending, "", CatalogVisibility::Sidebar);
    assert_eq!(
        spec_ids(&view_descending.projects[0].specifications),
        ["1", "4", "2", "3", "5"]
    );
}

#[test]
fn standalone_specifications_are_sorted_like_project_ones() {
    let standalone = |id: &str, title: &str| specification(id, title, None, "", true, None, None);
    let catalog = CatalogSnapshot {
        projects: Vec::new(),
        standalone_specs: vec![standalone("1", "Beta"), standalone("2", "Alpha")],
    };
    let view = view(&catalog, &manual(), "", CatalogVisibility::Sidebar);
    assert_eq!(spec_ids(&view.standalone_specs), ["2", "1"]);
}

/// The sidebar shows current sources only; the archive lists every unavailable specification in
/// catalog order, from projects and standalone, independent of the query and the visibility.
#[test]
fn archive_split_separates_unavailable_specifications() {
    let missing = |id: &str, project: Option<&str>| {
        specification(id, id, project, &format!("specs/{id}"), false, None, None)
    };
    let catalog = CatalogSnapshot {
        projects: vec![
            project("a", vec![spec("a1", "One", "a"), missing("a2", Some("a"))]),
            project("b", vec![missing("b1", Some("b"))]),
        ],
        standalone_specs: vec![
            specification("s1", "Kept", None, "", true, None, None),
            missing("s2", None),
        ],
    };
    let sidebar = view(&catalog, &manual(), "", CatalogVisibility::Sidebar);
    assert_eq!(spec_ids(&sidebar.projects[0].specifications), ["a1"]);
    assert!(sidebar.projects[1].specifications.is_empty());
    assert_eq!(spec_ids(&sidebar.standalone_specs), ["s1"]);
    assert_eq!(spec_ids(&sidebar.archived), ["a2", "b1", "s2"]);

    let complete = view(&catalog, &manual(), "", CatalogVisibility::Complete);
    // Names sort alphabetically: "a2" (the folder name of the missing one) precedes "One".
    assert_eq!(spec_ids(&complete.projects[0].specifications), ["a2", "a1"]);
    assert_eq!(spec_ids(&complete.standalone_specs), ["s1", "s2"]);
    assert_eq!(spec_ids(&complete.archived), ["a2", "b1", "s2"]);

    let searched = view(&catalog, &manual(), "One", CatalogVisibility::Sidebar);
    assert_eq!(spec_ids(&searched.archived), ["a2", "b1", "s2"]);
}

/// A saved selection limits the sidebar of its project only. An empty selection hides everything;
/// a project without a record shows everything; the complete view ignores selections.
#[test]
fn worktree_subset_restricts_the_sidebar_projection_only() {
    let catalog = snapshot(vec![
        project("a", vec![spec("a1", "One", "a"), spec("a2", "Two", "a")]),
        project("b", vec![spec("b1", "One", "b")]),
        project("c", vec![spec("c1", "One", "c")]),
    ]);
    let selections: HashMap<String, HashSet<String>> = HashMap::from([
        (
            "a".into(),
            HashSet::from(["specs/Two".to_owned(), "specs/Gone".to_owned()]),
        ),
        ("c".into(), HashSet::new()),
    ]);
    let sidebar = present(
        1,
        &catalog,
        &manual(),
        "",
        &selections,
        CatalogVisibility::Sidebar,
    );
    assert_eq!(spec_ids(&sidebar.projects[0].specifications), ["a2"]);
    assert_eq!(spec_ids(&sidebar.projects[1].specifications), ["b1"]);
    assert!(sidebar.projects[2].specifications.is_empty());
    let complete = present(
        1,
        &catalog,
        &manual(),
        "",
        &selections,
        CatalogVisibility::Complete,
    );
    assert_eq!(spec_ids(&complete.projects[0].specifications), ["a1", "a2"]);
}

/// A search matches the whole catalog before selections apply, keeps the project order of the
/// whole catalog, and a project that matches by label retains all its specifications.
#[test]
fn search_keeps_whole_catalog_order_and_matches_before_the_subset() {
    let dated = |id: &str, title: &str, project: &str, modified: i64| {
        specification(
            id,
            title,
            Some(project),
            &format!("specs/{id}"),
            true,
            Some(modified),
            None,
        )
    };
    let mut gamma = project("c", vec![dated("c1", "Other", "c", 10)]);
    gamma.label = "Gamma".into();
    let catalog = snapshot(vec![
        project(
            "a",
            vec![
                dated("a1", "Alpha", "a", 100),
                dated("a2", "Needle", "a", 1),
            ],
        ),
        project("b", vec![dated("b1", "Needle", "b", 50)]),
        gamma,
    ]);
    let by_update = sort(
        ProjectSort::LastUpdate,
        SpecificationSort::AlphabeticalAscending,
        &[],
    );
    // Over the whole catalog a (100) precedes b (50); the matching subset would put b (50) before
    // a (1), because a's only matching specification is old.
    let searched = view(&catalog, &by_update, "needle", CatalogVisibility::Sidebar);
    assert_eq!(ids(&searched.projects), ["a", "b"]);
    assert_eq!(spec_ids(&searched.projects[0].specifications), ["a2"]);

    let by_label = view(&catalog, &by_update, "gamma", CatalogVisibility::Sidebar);
    assert_eq!(ids(&by_label.projects), ["c"]);
    assert_eq!(spec_ids(&by_label.projects[0].specifications), ["c1"]);

    let hidden: HashMap<String, HashSet<String>> = HashMap::from([("b".into(), HashSet::new())]);
    let restricted = present(
        1,
        &catalog,
        &by_update,
        "needle",
        &hidden,
        CatalogVisibility::Sidebar,
    );
    assert_eq!(ids(&restricted.projects), ["a", "b"]);
    assert!(restricted.projects[1].specifications.is_empty());
}

#[test]
fn the_view_carries_the_generation_it_was_computed_from() {
    let view = present(
        7,
        &snapshot(Vec::new()),
        &manual(),
        "",
        &HashMap::new(),
        CatalogVisibility::Sidebar,
    );
    assert_eq!(view.catalog_generation, 7);
}

/// A checkout root contains a folder only when every component of the root is a component of the
/// folder: `/work/b` never contains `/work/bc` (REQ-047.1; the old `root + "/"` checks).
#[test]
fn membership_compares_path_components_not_string_prefixes() {
    let mut inside = project("b", vec![spec("b1", "One", "b")]);
    inside.path = "/work/b".into();
    let mut nested = project("n", vec![spec("n1", "One", "n")]);
    nested.path = "/work/b/nested".into();
    nested.specifications[0].path = "/work/b/nested/specs/One".into();
    let mut sibling = project("bc", vec![spec("bc1", "One", "bc")]);
    sibling.path = "/work/bc".into();
    let standalone = SpecificationRow {
        path: "/work/b/standalone".into(),
        ..specification("s1", "S", None, "", false, None, None)
    };
    let lookalike = SpecificationRow {
        path: "/work/bc/standalone".into(),
        ..specification("s2", "S", None, "", true, None, None)
    };
    let mut catalog = snapshot(vec![inside, nested, sibling]);
    catalog.standalone_specs = vec![standalone, lookalike];
    let found = membership(&catalog, Path::new("/work/b"));
    assert_eq!(found.project_ids, ["b", "n"]);
    assert_eq!(found.specification_ids, ["b1", "n1", "s1"]);
    let exact = membership(&catalog, Path::new("/work/b/nested"));
    assert_eq!(exact.project_ids, ["n"]);
    assert!(
        membership(&catalog, Path::new("/work/bcd"))
            .project_ids
            .is_empty()
    );
    // A trailing separator names the same folder.
    assert_eq!(
        membership(&catalog, Path::new("/work/b/")).project_ids,
        ["b", "n"]
    );
}

#[test]
fn a_dragged_project_moves_among_opened_ones_and_closed_projects_keep_their_place() {
    let order = || vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
    let saved = [
        "a".to_owned(),
        "x".to_owned(),
        "b".to_owned(),
        "c".to_owned(),
        "y".to_owned(),
    ];
    // Drop `a` into the gap after `b` (gap 2): the gap index counts positions before removal.
    assert_eq!(
        moved_order(order(), &saved, "a", 2).unwrap(),
        ["b", "a", "c", "x", "y"]
    );
    // Drop `c` at the front.
    assert_eq!(
        moved_order(order(), &saved, "c", 0).unwrap(),
        ["c", "a", "b", "x", "y"]
    );
    // The last gap places the project last; dropping in its own gap changes nothing.
    assert_eq!(
        moved_order(order(), &saved, "a", 3).unwrap(),
        ["b", "c", "a", "x", "y"]
    );
    assert_eq!(
        moved_order(order(), &saved, "b", 1).unwrap(),
        ["a", "b", "c", "x", "y"]
    );
    assert!(matches!(
        moved_order(order(), &saved, "a", 4),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        moved_order(order(), &saved, "missing", 0),
        Err(WorkbenchError::Unavailable(_))
    ));
}

#[test]
fn natural_order_compares_digit_runs_by_value() {
    assert_eq!(natural_cmp("spec 2", "spec 10"), Ordering::Less);
    assert_eq!(natural_cmp("spec 02", "spec 2"), Ordering::Equal);
    assert_eq!(natural_cmp("a1b", "a1c"), Ordering::Less);
    assert_eq!(natural_cmp("abc", "abcd"), Ordering::Less);
    assert_eq!(natural_cmp("", ""), Ordering::Equal);
}
