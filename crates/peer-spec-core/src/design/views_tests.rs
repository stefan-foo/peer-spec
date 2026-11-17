//! Design views: registration, path rules, scope, trust, navigation answers and accounting.
use super::*;
use crate::ProjectTrust;
use crate::design_protocol::{DesignBounds, PlaceBounds, PlaceReason};
use serde_json::json;
use std::path::PathBuf;

const ORIGIN: &str = "http://peerspec-design.localhost";
const WINDOW: &str = "main";
const DESIGN: &str = "designs/checkout.html";
const DESIGN_SOURCE: &str = "<!doctype html><html><head><link rel=\"stylesheet\" href=\"../../../brand/tokens.css\"></head><body><p>Pay</p></body></html>";

/// A project `project/` with the specification `specs/checkout`, a project-level stylesheet and
/// folders the inventory skips.
struct Fixture {
    root: PathBuf,
    project: PathBuf,
    app: Workbench,
    project_id: String,
    specification_id: String,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-design-views-{}", uuid::Uuid::new_v4()));
        let project = root.join("project");
        let specification = project.join("specs/checkout");
        for (path, contents) in [
            ("specs/checkout/README.md", "# Checkout\n"),
            ("specs/checkout/designs/checkout.html", DESIGN_SOURCE),
            ("specs/checkout/designs/other.html", "<p>Other</p>"),
            ("specs/checkout/designs/app.js", "console.log(1);"),
            ("brand/tokens.css", ":root { --brand: red; }"),
            ("brand/other.html", "<p>Outside the specification</p>"),
            (".git/config", "[core]"),
            ("node_modules/x/index.js", "1"),
        ] {
            let path = project.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        assert!(specification.is_dir());
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let added = app
            .add_project(project.to_str().unwrap(), "Shop", ProjectTrust::Trusted)
            .unwrap();
        let specification_id = added
            .catalog
            .projects
            .iter()
            .find(|candidate| candidate.id == added.project_id)
            .unwrap()
            .specifications[0]
            .id
            .clone();
        Self {
            root,
            project,
            app,
            project_id: added.project_id,
            specification_id,
        }
    }

    fn revision(&self) -> String {
        files::digest(DESIGN_SOURCE.as_bytes())
    }

    fn request(&self, revision: String) -> DesignViewRequest {
        DesignViewRequest {
            specification_id: self.specification_id.clone(),
            relative_path: DESIGN.into(),
            source: DesignViewSource::Live {
                expected_revision: revision,
            },
            replaces: None,
        }
    }

    fn register(&self) -> DesignView {
        self.app
            .register_design_view(
                WINDOW,
                ORIGIN,
                self.request(self.revision()),
                &Cancellation::new(),
            )
            .unwrap()
    }

    /// The request path of `relative`, resolved against the view's design URL as a browser does.
    fn path(&self, view: &DesignView, relative: &str) -> String {
        let design = view.url.strip_prefix(ORIGIN).unwrap();
        let mut names: Vec<&str> = design.split('/').collect();
        names.pop();
        for name in relative.split('/') {
            match name {
                ".." => {
                    if names.len() > 1 {
                        names.pop();
                    }
                }
                name => names.push(name),
            }
        }
        names.join("/")
    }

    fn get(&self, path: &str) -> Result<DesignServed, DesignRefusal> {
        self.app
            .design_resource(WINDOW, path, None, &Cancellation::new())
    }

    fn accounting(&self, view: &DesignView) -> DesignViewAccounting {
        self.app
            .design_view_accounting(WINDOW, &view.view_id)
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn design_path(view: &DesignView) -> String {
    view.url.strip_prefix(ORIGIN).unwrap().to_owned()
}

#[test]
fn a_live_view_serves_the_served_copy_with_the_probe_and_project_files() {
    let fixture = Fixture::new();
    let view = fixture.register();
    assert_eq!(view.view_id.len(), 32);
    assert!(view.view_id.bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(view.scripts);
    assert_eq!(view.revision, fixture.revision());
    assert_eq!(
        view.url,
        format!(
            "{ORIGIN}/{}/{}specs/checkout/designs/checkout.html",
            view.view_id,
            ".peer-spec/".repeat(8)
        )
    );

    let served = fixture.get(&design_path(&view)).unwrap();
    assert!(served.scripts);
    let DesignBody::Document(document) = served.body else {
        panic!("the design is served as a document");
    };
    assert!(document.contains(&format!(
        "<head data-ps-at=\"21\"><script src=\"/{}/__peerspec/probe.js\"></script>",
        view.view_id
    )));
    assert!(document.contains("<p data-ps-at="));

    assert_eq!(
        fixture
            .get(&format!("/{}/__peerspec/probe.js", view.view_id))
            .unwrap()
            .body,
        DesignBody::Probe
    );
    let stylesheet = fixture
        .get(&fixture.path(&view, "../../../brand/tokens.css"))
        .unwrap();
    assert_eq!(
        stylesheet.body,
        DesignBody::File {
            bytes: b":root { --brand: red; }".to_vec(),
            media_type: "text/css; charset=utf-8",
        }
    );
    fixture.get(&fixture.path(&view, "app.js")).unwrap();
    let accounting = fixture.accounting(&view);
    assert_eq!(
        accounting.loaded_paths,
        ["brand/tokens.css", "specs/checkout/designs/app.js"]
    );
    assert!(accounting.blocked.is_empty());
}

#[test]
fn a_history_view_serves_a_kept_version_and_the_live_other_files() {
    let fixture = Fixture::new();
    let edited = DESIGN_SOURCE.replace("Pay", "Place order");
    let receipt = crate::own_changes::write_own_change(
        &fixture.app.core,
        &fixture.specification_id,
        DESIGN,
        &fixture.revision(),
        edited.as_bytes(),
        crate::own_changes::OwnChangeRecord {
            kind: crate::OwnChangeKind::OwnChange,
            summary: "Text “Pay” → “Place order”".into(),
            undoes: None,
        },
    )
    .unwrap();
    let register = |entry_id, side| {
        let mut request = fixture.request(String::new());
        request.source = DesignViewSource::HistoryVersion { entry_id, side };
        fixture
            .app
            .register_design_view(WINDOW, ORIGIN, request, &Cancellation::new())
    };
    let served_text = |view: &DesignView| match fixture.get(&design_path(view)).unwrap().body {
        DesignBody::Document(document) => document,
        body => panic!("the design is served as a document, not {body:?}"),
    };

    let before = register(receipt.entry_id, HistorySide::Before).unwrap();
    assert_eq!(before.revision, fixture.revision());
    assert!(served_text(&before).contains("Pay</p>"));
    let after = register(receipt.entry_id, HistorySide::After).unwrap();
    assert_eq!(after.revision, receipt.revision);
    assert!(served_text(&after).contains("Place order</p>"));
    // The version's other files are the live ones, and the probe still serves.
    let stylesheet = fixture
        .get(&fixture.path(&before, "../../../brand/tokens.css"))
        .unwrap();
    assert!(matches!(stylesheet.body, DesignBody::File { .. }));
    // A later edit of the file does not change what the view shows.
    std::fs::write(
        fixture.project.join("specs/checkout").join(DESIGN),
        "<p>Newer</p>",
    )
    .unwrap();
    assert!(served_text(&before).contains("Pay</p>"));

    assert!(matches!(
        register(receipt.entry_id + 1, HistorySide::After),
        Err(WorkbenchError::OwnChangeRefused {
            refusal: crate::OwnChangeRefusal::NoLongerInHistory,
            ..
        })
    ));
    let mut request = fixture.request(String::new());
    request.relative_path = "README.md".into();
    request.source = DesignViewSource::HistoryVersion {
        entry_id: receipt.entry_id,
        side: HistorySide::After,
    };
    assert!(matches!(
        fixture
            .app
            .register_design_view(WINDOW, ORIGIN, request, &Cancellation::new()),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

#[test]
fn request_paths_are_normalised_strictly() {
    let outside = BlockedReason::OutsideProject;
    let pad = ".peer-spec/".repeat(8);
    let file = |path: &str| Ok(Target::File(SpecPath::parse(path).unwrap()));
    assert_eq!(
        resolve_target(&format!("{pad}a/b.css"), &outside),
        file("a/b.css")
    );
    assert_eq!(
        resolve_target(&format!("{pad}my%20file.css"), &outside),
        file("my file.css")
    );
    assert_eq!(
        resolve_target(&format!("{pad}caf%C3%A9.css"), &outside),
        file("caf\u{e9}.css")
    );
    for refused in [
        format!("{pad}a/../b.css"),
        format!("{pad}a/%2e%2e/b.css"),
        format!("{pad}./b.css"),
        format!("{pad}%2Fetc/passwd"),
        format!("{pad}C:/Windows/win.ini"),
        format!("{pad}C%3A/Windows/win.ini"),
        format!("{pad}a%5Cb.css"),
        format!("{pad}a\\b.css"),
        format!("{pad}a//b.css"),
        format!("{pad}a/"),
        format!("{pad}a%zz.css"),
        format!("{pad}a%ff.css"),
        format!("{pad}a%00.css"),
        format!("{pad}{}", "a".repeat(4_097)),
        pad.trim_end_matches('/').to_owned(),
    ] {
        assert!(
            matches!(
                resolve_target(&refused, &outside),
                Err(RefusedPath {
                    reason: BlockedReason::InvalidPath,
                    ..
                })
            ),
            "{refused}"
        );
    }
    let above = format!("{}brand/tokens.css", ".peer-spec/".repeat(6));
    assert_eq!(
        resolve_target(&above, &outside),
        Err(RefusedPath {
            reason: BlockedReason::OutsideProject,
            display: "../../brand/tokens.css".into(),
        })
    );
    assert_eq!(
        resolve_target("x.css", &BlockedReason::NotShared),
        Err(RefusedPath {
            reason: BlockedReason::NotShared,
            display: format!("{}x.css", "../".repeat(8)),
        })
    );
    for skipped in [
        ".git/config",
        ".GIT/config",
        "node_modules/x/index.js",
        "a/.peer-spec/x",
        "deriveddata/x",
    ] {
        assert!(
            matches!(
                resolve_target(&format!("{pad}{skipped}"), &outside),
                Err(RefusedPath {
                    reason: BlockedReason::Skipped,
                    ..
                })
            ),
            "{skipped}"
        );
    }
    assert_eq!(resolve_target(PROBE_PATH, &outside), Ok(Target::Probe));
}

#[test]
fn files_outside_the_project_skipped_folders_and_missing_files_are_refused_and_listed() {
    let fixture = Fixture::new();
    let view = fixture.register();
    let refusal = |relative: &str| fixture.get(&fixture.path(&view, relative)).unwrap_err();
    assert_eq!(
        refusal("../../../.git/config").status,
        DesignRefusalStatus::Forbidden
    );
    assert_eq!(
        refusal("../../../node_modules/x/index.js").status,
        DesignRefusalStatus::Forbidden
    );
    assert_eq!(refusal("missing.css").status, DesignRefusalStatus::NotFound);
    assert_eq!(
        refusal("../../../../../outside.css").status,
        DesignRefusalStatus::Forbidden
    );
    let id = &view.view_id;
    assert_eq!(
        fixture.get(&format!("/{id}/a%5Cb.css")).unwrap_err().status,
        DesignRefusalStatus::BadRequest
    );
    let accounting = fixture.accounting(&view);
    let reasons: Vec<(&str, &BlockedReason)> = accounting
        .blocked
        .iter()
        .map(|entry| (entry.url.as_str(), &entry.reason))
        .collect();
    assert_eq!(
        reasons,
        [
            (".git/config", &BlockedReason::Skipped),
            ("node_modules/x/index.js", &BlockedReason::Skipped),
            (
                "specs/checkout/designs/missing.css",
                &BlockedReason::Missing
            ),
            ("../../outside.css", &BlockedReason::OutsideProject),
            ("a%5Cb.css", &BlockedReason::InvalidPath),
        ]
    );
    assert!(
        accounting
            .blocked
            .iter()
            .all(|entry| entry.kind == BlockedKind::File)
    );
    assert_eq!(accounting.blocked_count, 5);
    assert!(accounting.loaded_paths.is_empty());
}

#[test]
fn a_file_above_the_asset_limit_is_refused() {
    let fixture = Fixture::new();
    let large = std::fs::File::create(fixture.project.join("brand/large.bin")).unwrap();
    large.set_len(files::ASSET_LIMIT + 1).unwrap();
    drop(large);
    let view = fixture.register();
    assert_eq!(
        fixture
            .get(&fixture.path(&view, "../../../brand/large.bin"))
            .unwrap_err()
            .status,
        DesignRefusalStatus::TooLarge
    );
    assert_eq!(
        fixture.accounting(&view).blocked[0].reason,
        BlockedReason::TooLarge
    );
}

#[test]
fn other_html_files_and_document_requests_get_no_content_and_are_listed() {
    let fixture = Fixture::new();
    let view = fixture.register();
    assert_eq!(
        fixture
            .get(&fixture.path(&view, "other.html"))
            .unwrap()
            .body,
        DesignBody::NoContent
    );
    let navigation = fixture
        .app
        .design_resource(
            WINDOW,
            &fixture.path(&view, "app.js"),
            Some("iframe"),
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(navigation.body, DesignBody::NoContent);
    let design = fixture
        .app
        .design_resource(
            WINDOW,
            &design_path(&view),
            Some("document"),
            &Cancellation::new(),
        )
        .unwrap();
    assert!(matches!(design.body, DesignBody::Document(_)));
    let accounting = fixture.accounting(&view);
    assert_eq!(
        accounting.blocked,
        [
            BlockedRequest {
                kind: BlockedKind::Navigation,
                url: "specs/checkout/designs/other.html".into(),
                reason: BlockedReason::NavigationBlocked,
            },
            BlockedRequest {
                kind: BlockedKind::Navigation,
                url: "specs/checkout/designs/app.js".into(),
                reason: BlockedReason::NavigationBlocked,
            },
        ]
    );
}

#[test]
fn an_untrusted_project_runs_no_scripts_and_gets_no_probe() {
    let fixture = Fixture::new();
    fixture
        .app
        .set_project_trust(&fixture.project_id, ProjectTrust::Untrusted)
        .unwrap();
    let view = fixture.register();
    assert!(!view.scripts);
    let served = fixture.get(&design_path(&view)).unwrap();
    assert!(!served.scripts);
    let DesignBody::Document(document) = served.body else {
        panic!("the design is served as a document");
    };
    assert!(!document.contains("<script"));
    assert!(document.contains("data-ps-at="));
    assert_eq!(
        fixture
            .get(&format!("/{}/__peerspec/probe.js", view.view_id))
            .unwrap_err()
            .status,
        DesignRefusalStatus::NotFound
    );
    let message = fixture
        .app
        .check_design_message(
            WINDOW,
            &view.view_id,
            &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "key",
                     "payload": { "key": "Escape", "code": "Escape", "shift": false, "alt": false, "control": false, "meta": false } }),
            false,
        )
        .unwrap();
    assert!(matches!(message, DesignMessage::Rejected { .. }));

    let policy = design_content_security_policy(ORIGIN, false);
    assert!(policy.contains("script-src 'none';"));
    assert!(!policy.contains("unsafe-eval"));
}

#[test]
fn a_view_of_a_project_that_stops_being_trusted_serves_no_more_scripts() {
    let fixture = Fixture::new();
    let view = fixture.register();
    assert!(view.scripts);
    fixture
        .app
        .set_project_trust(&fixture.project_id, ProjectTrust::Untrusted)
        .unwrap();
    let served = fixture.get(&design_path(&view)).unwrap();
    assert!(!served.scripts);
    let DesignBody::Document(document) = served.body else {
        panic!("the design is served as a document");
    };
    assert!(!document.contains("<script"));
    assert_eq!(
        fixture
            .get(&format!("/{}/__peerspec/probe.js", view.view_id))
            .unwrap_err()
            .status,
        DesignRefusalStatus::NotFound
    );
    let message = fixture
        .app
        .check_design_message(
            WINDOW,
            &view.view_id,
            &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "clear",
                     "payload": { "shift": false } }),
            false,
        )
        .unwrap();
    assert!(matches!(message, DesignMessage::Rejected { .. }));
}

#[test]
fn names_shaped_like_windows_short_names_are_refused() {
    let pad = ".peer-spec/".repeat(8);
    for refused in ["NODE_M~1/x/index.js", "a/GIT~2/config", "photo~1.png"] {
        assert!(
            matches!(
                resolve_target(&format!("{pad}{refused}"), &BlockedReason::OutsideProject),
                Err(RefusedPath {
                    reason: BlockedReason::InvalidPath,
                    ..
                })
            ),
            "{refused}"
        );
    }
    assert_eq!(
        resolve_target(&format!("{pad}a~b.css"), &BlockedReason::OutsideProject),
        Ok(Target::File(SpecPath::parse("a~b.css").unwrap()))
    );
}

#[test]
fn a_registration_over_the_view_limit_keeps_the_view_it_would_replace() {
    let fixture = Fixture::new();
    let first = fixture.register();
    for _ in 1..MAXIMUM_VIEWS {
        fixture.register();
    }
    let mut other = fixture.request(fixture.revision());
    other.relative_path = "designs/other.html".into();
    other.source = DesignViewSource::Live {
        expected_revision: files::digest(b"<p>Other</p>"),
    };
    other.replaces = Some(ReplacedView {
        view_id: first.view_id.clone(),
        navigation_blocked: false,
    });
    // Another design does not replace the first view, so the registry is full.
    assert!(matches!(
        fixture
            .app
            .register_design_view(WINDOW, ORIGIN, other, &Cancellation::new()),
        Err(WorkbenchError::Limit(_))
    ));
    fixture.get(&design_path(&first)).unwrap();
    // A reload of the same design frees the view it replaces, even with the registry full.
    let mut reload = fixture.request(fixture.revision());
    reload.replaces = Some(ReplacedView {
        view_id: first.view_id.clone(),
        navigation_blocked: false,
    });
    fixture
        .app
        .register_design_view(WINDOW, ORIGIN, reload, &Cancellation::new())
        .unwrap();
    assert!(fixture.get(&design_path(&first)).is_err());
}

#[test]
fn the_policy_names_the_design_origin_the_allowed_hosts_and_no_connections() {
    let policy = design_content_security_policy("peerspec-design://localhost", true);
    let directive = |name: &str| {
        policy
            .split("; ")
            .find_map(|part| part.strip_prefix(&format!("{name} ")))
            .unwrap_or_else(|| panic!("{policy} has no {name}"))
            .to_owned()
    };
    assert_eq!(directive("default-src"), "'none'");
    assert_eq!(
        directive("script-src"),
        "peerspec-design://localhost 'unsafe-inline' 'unsafe-eval' https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com"
    );
    assert_eq!(
        directive("font-src"),
        "peerspec-design://localhost data: https://fonts.gstatic.com https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com"
    );
    assert_eq!(
        directive("img-src"),
        "peerspec-design://localhost data: blob:"
    );
    for none in [
        "connect-src",
        "frame-src",
        "worker-src",
        "manifest-src",
        "form-action",
        "base-uri",
    ] {
        assert_eq!(directive(none), "'none'", "{none}");
    }
    assert_eq!(directive("sandbox"), "allow-scripts");
    assert!(!policy.contains("'self'"));
}

#[test]
fn a_stale_revision_is_refused_at_registration_and_when_served() {
    let fixture = Fixture::new();
    let stale = fixture.app.register_design_view(
        WINDOW,
        ORIGIN,
        fixture.request(files::digest(b"other")),
        &Cancellation::new(),
    );
    assert!(matches!(stale, Err(WorkbenchError::Conflict(_))));

    let view = fixture.register();
    std::fs::write(
        fixture.project.join("specs/checkout/designs/checkout.html"),
        "<p>Changed</p>",
    )
    .unwrap();
    assert_eq!(
        fixture.get(&design_path(&view)).unwrap_err().status,
        DesignRefusalStatus::Conflict
    );
    assert_eq!(
        fixture.accounting(&view).blocked[0].reason,
        BlockedReason::Changed
    );
}

#[test]
fn agent_copies_variations_and_unknown_proposals_are_not_available() {
    let fixture = Fixture::new();
    for source in [
        DesignViewSource::ProposalBefore {
            proposal_id: uuid::Uuid::new_v4().to_string(),
        },
        DesignViewSource::ProposalAfter {
            proposal_id: "p".into(),
            variant: Some(2),
        },
        // A run without a pending look shows no agent copy.
        DesignViewSource::AgentCopy {
            run_id: uuid::Uuid::new_v4().to_string(),
            variant: None,
        },
    ] {
        let mut request = fixture.request(fixture.revision());
        request.source = source;
        assert!(matches!(
            fixture
                .app
                .register_design_view(WINDOW, ORIGIN, request, &Cancellation::new()),
            Err(WorkbenchError::Unavailable(_))
        ));
    }
    let mut request = fixture.request(fixture.revision());
    request.relative_path = "README.md".into();
    assert!(matches!(
        fixture
            .app
            .register_design_view(WINDOW, ORIGIN, request, &Cancellation::new()),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

#[test]
fn an_ended_view_and_another_windows_view_are_refused() {
    let fixture = Fixture::new();
    let view = fixture.register();
    let escape = json!({ "peerSpecProtocol": 1, "kind": "message", "name": "key",
        "payload": { "key": "Escape", "code": "Escape", "shift": false, "alt": false, "control": false, "meta": false } });
    assert_eq!(
        fixture
            .app
            .design_resource(
                "discussion-x",
                &design_path(&view),
                None,
                &Cancellation::new()
            )
            .unwrap_err()
            .status,
        DesignRefusalStatus::NotFound
    );
    assert!(matches!(
        fixture
            .app
            .check_design_message("discussion-x", &view.view_id, &escape, false),
        Err(WorkbenchError::NotFound(_))
    ));
    // Another window cannot end it either.
    fixture.app.end_design_view("discussion-x", &view.view_id);
    assert!(fixture.get(&design_path(&view)).is_ok());

    fixture.app.end_design_view(WINDOW, &view.view_id);
    assert_eq!(
        fixture.get(&design_path(&view)).unwrap_err().status,
        DesignRefusalStatus::NotFound
    );
    assert!(matches!(
        fixture
            .app
            .check_design_message(WINDOW, &view.view_id, &escape, false),
        Err(WorkbenchError::NotFound(_))
    ));
    fixture.app.end_design_view(WINDOW, &view.view_id);

    let other = fixture.register();
    fixture.app.end_design_views_of_window(WINDOW);
    assert!(fixture.get(&design_path(&other)).is_err());
    assert_eq!(
        fixture.get("/not-a-view/x.css").unwrap_err().status,
        DesignRefusalStatus::NotFound
    );
}

#[test]
fn a_copy_serves_the_same_design_to_its_own_window_only() {
    let fixture = Fixture::new();
    let view = fixture.register();
    let export = "page-export-1";
    assert!(matches!(
        fixture
            .app
            .copy_design_view("discussion-x", &view.view_id, export, ORIGIN),
        Err(WorkbenchError::NotFound(_))
    ));
    let copy = fixture
        .app
        .copy_design_view(WINDOW, &view.view_id, export, ORIGIN)
        .unwrap();
    assert_ne!(copy.view_id, view.view_id);
    assert_eq!(copy.file_name, "checkout.html");
    let copy_path = copy.url.strip_prefix(ORIGIN).unwrap();
    assert_eq!(
        copy_path.replacen(&copy.view_id, &view.view_id, 1),
        design_path(&view)
    );
    let served = fixture
        .app
        .design_resource(export, copy_path, Some("document"), &Cancellation::new())
        .unwrap();
    // The same served copy, its probe under the copy's own id.
    assert_eq!(
        format!("{served:?}").replace(&copy.view_id, &view.view_id),
        format!("{:?}", fixture.get(&design_path(&view)).unwrap())
    );
    // The main window cannot load the copy, nor the export window the original.
    assert!(fixture.get(copy_path).is_err());
    assert!(
        fixture
            .app
            .design_resource(export, &design_path(&view), None, &Cancellation::new())
            .is_err()
    );
    // Each ends on its own.
    fixture.app.end_design_view(WINDOW, &view.view_id);
    assert!(
        fixture
            .app
            .design_resource(export, copy_path, None, &Cancellation::new())
            .is_ok()
    );
    fixture.app.end_design_views_of_window(export);
    assert!(
        fixture
            .app
            .design_resource(export, copy_path, None, &Cancellation::new())
            .is_err()
    );
}

#[test]
fn a_guest_sees_only_the_shared_specification_folder() {
    let fixture = Fixture::new();
    fixture
        .app
        .core
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,host_label,role,state)
             VALUES(?1,?2,?3,'{}','Host','viewer','active')",
            rusqlite::params![
                fixture.specification_id,
                fixture.project_id,
                uuid::Uuid::new_v4().to_string()
            ],
        )
        .unwrap();
    let view = fixture.register();
    assert_eq!(
        view.url,
        format!(
            "{ORIGIN}/{}/{}designs/checkout.html",
            view.view_id,
            ".peer-spec/".repeat(8)
        )
    );
    fixture.get(&fixture.path(&view, "app.js")).unwrap();
    assert_eq!(
        fixture
            .get(&fixture.path(&view, "../../../brand/tokens.css"))
            .unwrap_err()
            .status,
        DesignRefusalStatus::Forbidden
    );
    let accounting = fixture.accounting(&view);
    assert_eq!(accounting.loaded_paths, ["designs/app.js"]);
    assert_eq!(
        accounting.blocked,
        [BlockedRequest {
            kind: BlockedKind::File,
            url: "../../brand/tokens.css".into(),
            reason: BlockedReason::NotShared,
        }]
    );
}

#[test]
fn messages_record_blocked_loads_resolve_links_and_check_their_view() {
    let fixture = Fixture::new();
    let view = fixture.register();
    let check = |name: &str, payload: serde_json::Value| {
        fixture
            .app
            .check_design_message(
                WINDOW,
                &view.view_id,
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": name, "payload": payload }),
                false,
            )
            .unwrap()
    };
    assert_eq!(
        check(
            "ready",
            json!({ "viewID": view.view_id, "width": 800, "height": 1200, "fontsReady": true })
        ),
        DesignMessage::Ready {
            width: 800.0,
            height: 1200.0,
            fonts_ready: true,
        }
    );
    assert!(matches!(
        check(
            "ready",
            json!({ "viewID": "0".repeat(32), "width": 800, "height": 1200, "fontsReady": true })
        ),
        DesignMessage::Rejected { .. }
    ));
    let blocked = json!({ "entries": [
        { "kind": "connection", "url": "https://api.example.com/x", "directive": "connect-src" },
        { "kind": "connection", "url": "https://api.example.com/x", "directive": "connect-src" },
    ] });
    assert_eq!(
        check("blocked", blocked),
        DesignMessage::Blocked {
            listed: 1,
            count: 2,
        }
    );
    assert_eq!(
        fixture.accounting(&view).blocked,
        [BlockedRequest {
            kind: BlockedKind::Connection,
            url: "https://api.example.com/x".into(),
            reason: BlockedReason::Policy {
                directive: "connect-src".into(),
            },
        }]
    );
    let link = |url: String, kind: &str| match check("link", json!({ "url": url, "kind": kind })) {
        DesignMessage::Link { link } => link,
        other => panic!("expected a link, got {other:?}"),
    };
    assert_eq!(
        link(
            format!("{}#paid", fixture.path(&view, "other.html")),
            "design"
        ),
        DesignLink::Design {
            relative_path: "designs/other.html".into(),
            fragment: Some("paid".into()),
        }
    );
    let stylesheet = fixture.path(&view, "../../../brand/tokens.css");
    assert_eq!(
        link(stylesheet.clone(), "design"),
        DesignLink::NotOpenable { url: stylesheet }
    );
    for target in [
        "../../../brand/other.html",
        "../../../../other.html",
        "nested%2Fother.html",
    ] {
        let url = fixture.path(&view, target);
        assert_eq!(link(url.clone(), "design"), DesignLink::NotOpenable { url });
    }
    assert_eq!(
        link("/0123/other.html".into(), "design"),
        DesignLink::NotOpenable {
            url: "/0123/other.html".into()
        }
    );
    assert_eq!(
        link("https://example.com/docs".into(), "other"),
        DesignLink::External {
            url: "https://example.com/docs".into()
        }
    );
    assert_eq!(
        link("javascript:alert(1)".into(), "other"),
        DesignLink::NotOpenable {
            url: "javascript:alert(1)".into()
        }
    );
    assert_eq!(
        link("#top".into(), "fragment"),
        DesignLink::Fragment {
            fragment: "top".into()
        }
    );
    assert!(matches!(
        check(
            "key",
            json!({ "key": "Delete", "code": "Delete", "shift": false, "alt": false, "control": false, "meta": false })
        ),
        DesignMessage::Dropped { .. }
    ));
}

#[test]
fn a_replacing_view_carries_the_blocked_list_and_lists_the_undone_navigation() {
    let fixture = Fixture::new();
    let first = fixture.register();
    fixture
        .get(&fixture.path(&first, "missing.css"))
        .unwrap_err();
    let mut request = fixture.request(fixture.revision());
    request.replaces = Some(ReplacedView {
        view_id: first.view_id.clone(),
        navigation_blocked: true,
    });
    let second = fixture
        .app
        .register_design_view(WINDOW, ORIGIN, request, &Cancellation::new())
        .unwrap();
    assert_ne!(second.view_id, first.view_id);
    assert!(fixture.get(&design_path(&first)).is_err());
    let accounting = fixture.accounting(&second);
    assert_eq!(accounting.blocked_count, 2);
    assert_eq!(
        accounting
            .blocked
            .iter()
            .map(|entry| entry.reason.clone())
            .collect::<Vec<_>>(),
        [BlockedReason::Missing, BlockedReason::NavigationBlocked]
    );
}

/// The interface sends every field; `null` says none (`crate::wire`).
#[test]
fn a_view_request_requires_every_field() {
    let request: DesignViewRequest = serde_json::from_value(json!({
        "specification_id": "s",
        "relative_path": "a.html",
        "source": { "Live": { "expected_revision": "r" } },
        "replaces": null,
    }))
    .unwrap();
    assert_eq!(request.replaces, None);
    assert!(
        serde_json::from_value::<DesignViewRequest>(json!({
            "specification_id": "s",
            "relative_path": "a.html",
            "source": { "Live": { "expected_revision": "r" } },
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<DesignViewSource>(json!({ "AgentCopy": { "run_id": "r" } }))
            .is_err()
    );
}

/// REQ-189.2: every offset a frame names must be a start tag of the revision the view serves; a
/// pick gets the place's tag and whether it holds only text from the source, never from the frame.
#[test]
fn places_named_by_the_frame_must_be_start_tags_of_the_revision() {
    let fixture = Fixture::new();
    let view = fixture.register();
    let check = |name: &str, payload: serde_json::Value| {
        fixture
            .app
            .check_design_message(
                WINDOW,
                &view.view_id,
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": name, "payload": payload }),
                true,
            )
            .unwrap()
    };
    let rejected = |message: DesignMessage| match message {
        DesignMessage::Rejected { reason, .. } => reason,
        other => panic!("expected a rejection, got {other:?}"),
    };
    let paragraph = DESIGN_SOURCE.find("<p>").unwrap() as u32;
    let body = DESIGN_SOURCE.find("<body>").unwrap() as u32;
    let bounds = json!({ "x": 0, "y": 0, "width": 100, "height": 20 });
    let styles = json!({
        "fontFamily": "serif", "fontSize": "16px", "fontWeight": "400", "lineHeight": "normal",
        "color": "rgb(0, 0, 0)", "backgroundColor": "rgba(0, 0, 0, 0)", "display": "block",
        "width": "100px", "height": "20px", "margin": "16px 0px", "padding": "0px", "gap": "normal",
        "borderRadius": "0px",
    });
    let pick = |offset: u32, reason: &str, clicked: &str| {
        check(
            "pick",
            json!({
                "offset": offset, "reason": reason,
                "path": [{ "tag": "html", "id": "", "classes": "" }, { "tag": "body", "id": "", "classes": "" },
                         { "tag": clicked, "id": "", "classes": "" }],
                "text": "Pay", "content": "Pay", "bounds": bounds, "styles": styles,
                "role": "paragraph", "name": "", "shift": true, "double": false,
                "component": null,
            }),
        )
    };

    assert_eq!(
        check(
            "hover",
            json!({ "offset": paragraph, "bounds": bounds, "component": null })
        ),
        DesignMessage::Hover {
            offset: Some(paragraph),
            bounds: Some(DesignBounds {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 20.0,
            }),
            component: None,
        }
    );
    assert_eq!(
        check(
            "hover",
            json!({ "offset": null, "bounds": null, "component": null })
        ),
        DesignMessage::Hover {
            offset: None,
            bounds: None,
            component: None,
        }
    );
    // Inside a tag, in text and past the end are no places.
    for offset in [paragraph + 1, paragraph + 3, DESIGN_SOURCE.len() as u32] {
        assert_eq!(
            rejected(check(
                "hover",
                json!({ "offset": offset, "bounds": bounds, "component": null })
            )),
            format!("{offset} is not a start tag of the design on screen")
        );
        assert!(matches!(
            pick(offset, "own", "p"),
            DesignMessage::Rejected { .. }
        ));
    }

    let DesignMessage::Pick { pick: own } = pick(paragraph, "own", "p") else {
        panic!("a pick of the paragraph is accepted");
    };
    assert_eq!(
        (
            own.offset,
            own.tag.as_str(),
            own.reason,
            own.text_only,
            own.shift
        ),
        (paragraph, "p", PlaceReason::Own, true, true)
    );
    assert_eq!((own.content.as_deref(), own.double), (Some("Pay"), false));
    assert_eq!(own.path.len(), 3);
    let DesignMessage::Pick { pick: made } = pick(body, "scriptMade", "button") else {
        panic!("an element made by script is placed on its nearest source element");
    };
    assert_eq!(
        (made.tag.as_str(), made.reason, made.text_only),
        ("body", PlaceReason::ScriptMade, false)
    );
    assert!(matches!(
        pick(paragraph, "own", "span"),
        DesignMessage::Rejected { .. }
    ));
    assert!(matches!(
        pick(body, "browserAdded", "div"),
        DesignMessage::Rejected { .. }
    ));
    // A component the frame reports names a start tag of the revision as well.
    let component = |offset: u32| {
        json!({ "offset": offset, "reason": "own", "tag": "body", "role": "", "name": "",
                "children": 1, "bounds": bounds, "item": 1, "cell": null })
    };
    assert_eq!(
        rejected(check(
            "hover",
            json!({ "offset": paragraph, "bounds": bounds, "component": component(body + 1) })
        )),
        format!("{} is not a start tag of the design on screen", body + 1)
    );
    let DesignMessage::Hover {
        component: Some(hovered),
        ..
    } = check(
        "hover",
        json!({ "offset": paragraph, "bounds": bounds, "component": component(body) }),
    )
    else {
        panic!("a hover with its component is accepted");
    };
    assert_eq!(hovered.offset, u64::from(body));
    assert_eq!(
        rejected(check(
            "pick",
            json!({
                "offset": paragraph, "reason": "own",
                "path": [{ "tag": "p", "id": "", "classes": "" }],
                "text": "Pay", "content": "Pay", "bounds": bounds, "styles": styles,
                "role": "paragraph", "name": "", "shift": false, "double": false,
                "component": component(body + 1),
            }),
        )),
        format!("{} is not a start tag of the design on screen", body + 1)
    );

    assert_eq!(
        check("clear", json!({ "shift": false })),
        DesignMessage::Clear { shift: false }
    );
    let place = |offset: u32| {
        json!({ "offset": offset, "bounds": null, "visible": false, "styles": null })
    };
    assert_eq!(
        check(
            "boxes",
            json!({ "places": [place(paragraph), place(body)] })
        ),
        DesignMessage::Boxes {
            places: vec![
                PlaceBounds {
                    offset: paragraph,
                    bounds: None,
                    visible: false,
                    styles: None,
                },
                PlaceBounds {
                    offset: body,
                    bounds: None,
                    visible: false,
                    styles: None,
                },
            ],
        }
    );
    assert_eq!(
        rejected(check(
            "boxes",
            json!({ "places": [place(paragraph), place(paragraph + 1)] })
        )),
        format!(
            "{} is not a start tag of the design on screen",
            paragraph + 1
        )
    );
}
