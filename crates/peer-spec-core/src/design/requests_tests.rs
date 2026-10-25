//! Design drafts and requests (SPEC-024 T2.3): durable drafts, relocation, the one-transaction
//! send through the shared submission path, the request's text, the composer's empty Send, the
//! Discussions listing, the shown places and the agent context entry.
use super::*;
use crate::agent::{DesignComposerRequest, SubmitAction, SubmitRequest};
use crate::anchors::{AnchorResolution, Utf16Range};
use crate::conversations::{DiscussionFilter, DiscussionSort};
use crate::discussions::DiscussionAttachment;
use crate::{DesignViewRequest, DesignViewSource, ProjectTrust};
use serde_json::json;
use std::path::PathBuf;

const WINDOW: &str = "main";
const ORIGIN: &str = "http://peerspec-design.localhost";
const DESIGN: &str = "designs/checkout.html";
const SOURCE: &str = "<!doctype html>
<html>
<head><title>Checkout</title></head>
<body>
<main class=\"page\">
<p class=\"price\">€0.20 / min</p>
<button class=\"pay\">Pay now</button>
</main>
</body>
</html>
";
const BRAND: &str = "designs/tokens.html";
const BRAND_SOURCE: &str = "<html><body><h1 class=\"title\">Tokens</h1></body></html>";

/// A trusted project with the specifications `specs/checkout` and `specs/brand`, each with one
/// design.
struct Fixture {
    project: PathBuf,
    app: Workbench,
    specification_id: String,
    brand_id: String,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-design-requests-{}", uuid::Uuid::new_v4()));
        let project = root.join("project");
        for (path, contents) in [
            ("specs/checkout/README.md", "# Checkout\n"),
            ("specs/checkout/designs/checkout.html", SOURCE),
            ("specs/brand/README.md", "# Brand\n"),
            ("specs/brand/designs/tokens.html", BRAND_SOURCE),
        ] {
            let path = project.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let added = app
            .add_project(project.to_str().unwrap(), "Shop", ProjectTrust::Trusted)
            .unwrap();
        let specifications = &added
            .catalog
            .projects
            .iter()
            .find(|candidate| candidate.id == added.project_id)
            .unwrap()
            .specifications;
        let id = |name: &str| {
            specifications
                .iter()
                .find(|specification| specification.relative_path.ends_with(name))
                .unwrap()
                .id
                .clone()
        };
        let specification_id = id("checkout");
        let brand_id = id("brand");
        Self {
            project,
            app,
            specification_id,
            brand_id,
        }
    }

    fn specification(&self) -> &str {
        &self.specification_id
    }

    fn revision(&self) -> String {
        files::digest(SOURCE.as_bytes())
    }

    fn design_file(&self) -> PathBuf {
        self.project.join("specs/checkout").join(DESIGN)
    }

    fn element(&self, tag: &str, words: &str) -> DesignPlaceInput {
        DesignPlaceInput {
            target: DesignPlaceTarget::Element {
                offset: offset_of(tag),
                stand_in: None,
            },
            specification_id: self.specification_id.clone(),
            screen_path: DESIGN.into(),
            screen_node: None,
            source_revision: self.revision(),
            words: words.into(),
            details: details(),
        }
    }

    fn screen(&self) -> DesignPlaceInput {
        DesignPlaceInput {
            target: DesignPlaceTarget::Screen,
            ..self.element("<button", "")
        }
    }

    fn draft(&self, places: Vec<DesignPlaceInput>, body: &str) -> DesignDraftInput {
        DesignDraftInput {
            body: body.into(),
            preferences: ComposerPreferences::default(),
            visibility: DiscussionVisibility::Everyone,
            viewport: viewport(),
            look_again: true,
            places,
        }
    }

    fn stored(&self) -> Option<DesignDraft> {
        self.app
            .open_design_draft(self.specification(), DESIGN)
            .unwrap()
    }

    fn save_input(&self, input: DesignDraftInput) -> DesignDraft {
        let expected = self.stored().map(|draft| draft.revision);
        self.app
            .save_design_draft(self.specification(), DESIGN, expected, input)
            .unwrap()
    }

    fn save(&self, places: Vec<DesignPlaceInput>, body: &str) -> DesignDraft {
        self.save_input(self.draft(places, body))
    }

    /// The selection dialog's inline draft on `place` with `text` saved in its field.
    fn dialog(&self, place: &DesignPlaceInput, text: &str) -> crate::conversations::Draft {
        let draft = self
            .app
            .start_design_discussion_draft(
                self.specification(),
                &uuid::Uuid::new_v4().to_string(),
                DESIGN,
                &self.revision(),
                &place.target,
            )
            .unwrap();
        self.app
            .save_draft(&draft.id, draft.revision, "", text)
            .unwrap()
    }

    fn request(
        &self,
        draft: &DesignDraft,
        dialog: Option<&crate::conversations::Draft>,
        current: Option<DesignPlaceInput>,
        action: DesignAction,
    ) -> DesignSubmitRequest {
        DesignSubmitRequest {
            draft_id: draft.id.clone(),
            draft_revision: draft.revision,
            discussion_draft: dialog.map(|dialog| DraftRevision {
                draft_id: dialog.id.clone(),
                revision: dialog.revision,
            }),
            current_place: current,
            action,
            action_detail: None,
            view_ids: Vec::new(),
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: format!("design-{}-{}", draft.id, draft.revision),
            to: ComposerRecipient::Chat,
            answer_only: false,
            choice: None,
            refinement_id: None,
        }
    }

    fn send(&self, request: DesignSubmitRequest) -> Result<SubmitReceipt, WorkbenchError> {
        self.app.submit_design_request(WINDOW, request)
    }

    fn count(&self, sql: &str, parameter: &str) -> i64 {
        self.app
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(sql, [parameter], |row| row.get(0))
            .unwrap()
    }

    fn body(&self, message_id: &str) -> String {
        self.app
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT body FROM message_versions WHERE message_id=?1 AND version=1",
                [message_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    /// Everything a send writes, to show a refusal wrote nothing.
    fn written(&self) -> [i64; 4] {
        [
            self.count("SELECT COUNT(*) FROM conversations WHERE ?1=?1", ""),
            self.count("SELECT COUNT(*) FROM messages WHERE ?1=?1", ""),
            self.count("SELECT COUNT(*) FROM design_requests WHERE ?1=?1", ""),
            self.count(
                "SELECT COUNT(*) FROM design_places WHERE owner_kind='Message' AND ?1=?1",
                "",
            ),
        ]
    }
}

fn offset_of(tag: &str) -> u64 {
    SOURCE.find(tag).unwrap() as u64
}

fn viewport() -> DesignViewport {
    DesignViewport {
        width: 393,
        height: 852,
        name: Some("iPhone 16".into()),
    }
}

fn details() -> DesignPlaceDetails {
    DesignPlaceDetails {
        bounds: Some(DesignPlaceBox {
            x: 22.0,
            y: 410.0,
            width: 108.0,
            height: 64.0,
        }),
        viewport: viewport(),
        styles: BTreeMap::from([("color".to_owned(), "rgb(17, 24, 39)".to_owned())]),
        role: "button".into(),
        name: "Pay now".into(),
    }
}

#[test]
fn opening_a_design_creates_no_row_and_a_saved_draft_survives_a_restart() {
    let fixture = Fixture::new();
    assert_eq!(fixture.stored(), None);
    assert_eq!(
        fixture.count("SELECT COUNT(*) FROM design_drafts WHERE ?1=?1", ""),
        0,
        "opening writes nothing"
    );
    let saved = fixture.save(
        vec![
            fixture.element("<p", "make the price the hero"),
            fixture.screen(),
        ],
        "Thanks",
    );
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.body, "Thanks");
    assert_eq!(
        saved
            .places
            .iter()
            .map(|place| place.number)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(saved.places[1].target, DesignPlaceTarget::Screen);
    let Fixture { project, app, .. } = fixture;
    let state = project.parent().unwrap().join("state");
    drop(app);
    let app = Workbench::new(state.to_str().unwrap()).unwrap();
    assert_eq!(
        app.open_design_draft(&saved.specification_id, DESIGN)
            .unwrap(),
        Some(saved)
    );
}

#[test]
fn a_stale_revision_an_invalid_offset_and_a_changed_design_are_refused() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "")], "");
    let save = |expected, places| {
        fixture
            .app
            .save_design_draft(
                fixture.specification(),
                DESIGN,
                expected,
                fixture.draft(places, ""),
            )
            .unwrap_err()
    };
    assert!(matches!(
        save(None, Vec::new()),
        WorkbenchError::Conflict(_)
    ));
    assert!(matches!(
        save(Some(saved.revision + 1), Vec::new()),
        WorkbenchError::Conflict(_)
    ));
    let mut inside = fixture.element("<p", "");
    inside.target = DesignPlaceTarget::Element {
        offset: offset_of("<p") + 1,
        stand_in: None,
    };
    let error = save(Some(saved.revision), vec![inside]);
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    let mut older = fixture.element("<p", "");
    older.source_revision = files::digest(b"<p>an older revision</p>");
    let error = save(Some(saved.revision), vec![older]);
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");
    assert_eq!(fixture.stored(), Some(saved), "refusals change nothing");
}

#[test]
fn places_of_two_specifications_are_refused_with_nothing_written() {
    let fixture = Fixture::new();
    let brand = DesignPlaceInput {
        target: DesignPlaceTarget::Element {
            offset: BRAND_SOURCE.find("<h1").unwrap() as u64,
            stand_in: None,
        },
        specification_id: fixture.brand_id.clone(),
        screen_path: BRAND.into(),
        source_revision: files::digest(BRAND_SOURCE.as_bytes()),
        ..fixture.element("<p", "use the brand colour")
    };
    let saved = fixture.save(vec![fixture.element("<p", "bigger"), brand], "");
    let before = fixture.written();
    let error = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Describe))
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::MixedSpecifications(_)),
        "{error}"
    );
    assert_eq!(error.code(), "mixed_specifications");
    assert_eq!(fixture.written(), before);
    assert_eq!(fixture.stored(), Some(saved), "the draft is kept");
}

#[test]
fn relocation_follows_moved_places_flags_lost_ones_and_send_refuses_them() {
    let fixture = Fixture::new();
    let saved = fixture.save(
        vec![
            fixture.element("<p", "hero"),
            fixture.element("<button", "blue"),
        ],
        "",
    );
    let changed = SOURCE
        .replace("<p class=\"price\">€0.20 / min</p>\n", "")
        .replace(
            "<main class=\"page\">",
            "<main class=\"page\">\n<h2>Ride</h2>",
        );
    std::fs::write(fixture.design_file(), &changed).unwrap();
    let revision = files::digest(changed.as_bytes());
    let relocated = fixture
        .app
        .relocate_design_draft(
            &saved.id,
            saved.revision,
            fixture.specification(),
            DESIGN,
            &revision,
        )
        .unwrap();
    assert_eq!(relocated.revision, saved.revision + 1);
    assert!(relocated.places[0].not_found, "the removed paragraph");
    assert_eq!(relocated.places[0].source_revision, fixture.revision());
    assert!(!relocated.places[1].not_found);
    assert_eq!(relocated.places[1].source_revision, revision);
    assert_eq!(
        relocated.places[1].target,
        DesignPlaceTarget::Element {
            offset: changed.find("<button").unwrap() as u64,
            stand_in: None,
        }
    );
    let before = fixture.written();
    let error = fixture
        .send(fixture.request(&relocated, None, None, DesignAction::Describe))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");
    assert_eq!(fixture.written(), before);
    let error = fixture
        .app
        .relocate_design_draft(
            &saved.id,
            saved.revision,
            fixture.specification(),
            DESIGN,
            &revision,
        )
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::Conflict(_)),
        "stale: {error}"
    );
}

#[test]
fn a_replayed_send_returns_its_receipt_and_another_digest_is_refused() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "hero")], "");
    let request = fixture.request(&saved, None, None, DesignAction::Describe);
    let receipt = fixture.send(request.clone()).unwrap();
    assert_eq!(receipt.action, SubmitAction::None);
    assert_eq!(fixture.stored(), None, "sending deletes the design draft");
    let written = fixture.written();
    assert_eq!(
        fixture.send(request.clone()).unwrap(),
        receipt,
        "the replay returns the receipt although the draft is gone"
    );
    assert_eq!(fixture.written(), written);
    let error = fixture
        .send(DesignSubmitRequest {
            content_digest: "design-other".into(),
            ..request
        })
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
}

#[test]
fn the_dialogs_draft_is_taken_and_its_words_are_the_message() {
    let fixture = Fixture::new();
    let current = fixture.element("<button", "");
    let dialog = fixture.dialog(&current, "Make it blue");
    let saved = fixture.save(Vec::new(), "");
    let receipt = fixture
        .send(fixture.request(&saved, Some(&dialog), Some(current), DesignAction::Describe))
        .unwrap();
    assert_eq!(receipt.draft_id, dialog.id, "the dialog's draft is taken");
    assert_eq!(fixture.body(&receipt.message_id), "Make it blue");
    let reply = fixture.app.read_draft(&dialog.id).unwrap();
    assert_eq!(
        reply.conversation_id.as_deref(),
        Some(receipt.conversation_id.as_str())
    );
    assert_eq!(
        fixture.count(
            "SELECT COUNT(*) FROM design_places WHERE owner_kind='Message' AND owner_id=?1",
            &receipt.message_id
        ),
        1
    );
    assert_eq!(
        fixture.count(
            "SELECT COUNT(*) FROM design_places WHERE owner_kind='Draft' AND ?1=?1",
            ""
        ),
        0,
        "the places moved to the message"
    );
}

#[test]
fn an_empty_field_makes_a_draft_and_an_empty_request_is_sent_as_polish() {
    let fixture = Fixture::new();
    let saved = fixture.save(Vec::new(), "");
    let current = fixture.element("<button", "");
    // The core owns D32: an empty Describe request is a Polish request.
    let receipt = fixture
        .send(fixture.request(&saved, None, Some(current), DesignAction::Describe))
        .unwrap();
    assert_eq!(fixture.body(&receipt.message_id), POLISH_WORDING);
    assert_eq!(
        fixture.count(
            "SELECT COUNT(*) FROM design_requests WHERE action='Polish' AND message_id=?1",
            &receipt.message_id,
        ),
        1
    );
    let made = fixture.app.read_draft(&receipt.draft_id).unwrap();
    assert_eq!(made.scope, DiscussionScope::Inline);
    assert_eq!(
        made.conversation_id.as_deref(),
        Some(receipt.conversation_id.as_str())
    );

    let saved = fixture.save(vec![fixture.element("<p", "bigger")], "");
    let before = fixture.written();
    let error = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Polish))
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::InvalidInput(_)),
        "Polish has nothing written: {error}"
    );
    assert_eq!(fixture.written(), before);
}

#[test]
fn drafts_are_keyed_on_the_canonical_path_of_a_design_in_the_inventory() {
    let fixture = Fixture::new();
    let saved = fixture
        .app
        .save_design_draft(
            fixture.specification(),
            "./designs//checkout.html",
            None,
            fixture.draft(vec![fixture.element("<p", "hero")], ""),
        )
        .unwrap();
    assert_eq!(saved.relative_path, DESIGN);
    assert_eq!(fixture.stored(), Some(saved.clone()));
    assert_eq!(
        fixture
            .app
            .open_design_draft(fixture.specification(), "designs/./checkout.html/")
            .unwrap(),
        Some(saved)
    );
    for (path, unavailable) in [
        ("designs/missing.html", true),
        ("README.md", false),
        ("../brand/designs/tokens.html", false),
    ] {
        let error = fixture
            .app
            .save_design_draft(
                fixture.specification(),
                path,
                None,
                fixture.draft(Vec::new(), ""),
            )
            .unwrap_err();
        if unavailable {
            assert!(
                matches!(error, WorkbenchError::Unavailable(_)),
                "{path}: {error}"
            );
        } else {
            assert!(
                matches!(error, WorkbenchError::InvalidInput(_)),
                "{path}: {error}"
            );
        }
    }
}

#[test]
fn several_places_post_the_numbered_list_then_the_note() {
    let fixture = Fixture::new();
    let saved = fixture.save(
        vec![fixture.element("<p", "Bigger"), fixture.screen()],
        "Thanks",
    );
    let current = fixture.element("<button", "");
    let dialog = fixture.dialog(&current, "Blue");
    let receipt = fixture
        .send(fixture.request(&saved, Some(&dialog), Some(current), DesignAction::Describe))
        .unwrap();
    assert_eq!(
        fixture.body(&receipt.message_id),
        "1. Bigger\n2. the whole screen\n3. Blue\n\nThanks"
    );
}

/// The rows a posted inline discussion leaves: its drafts, the taken draft's versions, its
/// anchor evidence, the discussion's anchor, the submission and its receipt.
fn discussion_rows(fixture: &Fixture, receipt: &SubmitReceipt) -> [i64; 6] {
    [
        fixture.count(
            "SELECT COUNT(*) FROM drafts WHERE conversation_id=?1",
            &receipt.conversation_id,
        ),
        fixture.count(
            "SELECT COUNT(*) FROM draft_versions WHERE draft_id=?1",
            &receipt.draft_id,
        ),
        fixture.count(
            "SELECT COUNT(*) FROM discussion_anchors WHERE draft_id=?1",
            &receipt.draft_id,
        ),
        fixture.count(
            "SELECT COUNT(*) FROM conversation_anchors WHERE conversation_id=?1",
            &receipt.conversation_id,
        ),
        fixture.count(
            "SELECT COUNT(*) FROM submissions WHERE draft_id=?1",
            &receipt.draft_id,
        ),
        fixture.count(
            "SELECT COUNT(*) FROM submission_receipts WHERE message_id=?1",
            &receipt.message_id,
        ),
    ]
}

#[test]
fn a_design_discussion_has_the_rows_of_one_posted_with_submit_and_act() {
    let fixture = Fixture::new();
    let readme = fixture
        .app
        .read_document(fixture.specification(), "README.md")
        .unwrap();
    let inline = fixture
        .app
        .start_discussion_draft(
            fixture.specification(),
            &uuid::Uuid::new_v4().to_string(),
            "README.md",
            &readme.revision,
            Utf16Range::new(2, 10),
        )
        .unwrap();
    let inline = fixture
        .app
        .save_draft(&inline.id, inline.revision, "", "A passage note")
        .unwrap();
    let passage = fixture
        .app
        .submit_and_act(SubmitRequest {
            draft_id: inline.id.clone(),
            draft_revision: inline.revision,
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: "passage".into(),
            to: ComposerRecipient::Chat,
            answer_only: false,
            choice: None,
            refinement_id: None,
        })
        .unwrap();
    let current = fixture.element("<button", "");
    let dialog = fixture.dialog(&current, "Make it blue");
    let saved = fixture.save(Vec::new(), "");
    let design = fixture
        .send(fixture.request(&saved, Some(&dialog), Some(current), DesignAction::Describe))
        .unwrap();
    assert_eq!(
        discussion_rows(&fixture, &design),
        discussion_rows(&fixture, &passage)
    );
    let anchor = fixture
        .app
        .read_conversation_anchor(&design.conversation_id, None)
        .unwrap()
        .unwrap();
    assert_eq!(anchor.original.kind(), crate::anchors::AnchorKind::Element);
    assert_eq!(anchor.original.range().start(), offset_of("<button"));
}

#[test]
fn only_me_is_kept_and_a_whole_design_request_is_listed_as_such() {
    let fixture = Fixture::new();
    let saved = fixture.save_input(DesignDraftInput {
        visibility: DiscussionVisibility::OnlyMe,
        ..fixture.draft(vec![fixture.screen(), fixture.element("<p", "")], "Tighter")
    });
    let receipt = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Describe))
        .unwrap();
    assert_eq!(
        fixture
            .app
            .read_conversation(&receipt.conversation_id)
            .unwrap()
            .visibility,
        DiscussionVisibility::OnlyMe
    );
    let elements = fixture.save(vec![fixture.element("<p", "Bigger")], "");
    let other = fixture
        .send(fixture.request(&elements, None, None, DesignAction::Describe))
        .unwrap();
    let page = fixture
        .app
        .discussion_summaries(
            fixture.specification(),
            None,
            DiscussionFilter::All,
            DiscussionSort::LatestActivity,
            None,
        )
        .unwrap();
    let listed = |id: &str| {
        page.items
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .design_request
    };
    assert_eq!(
        listed(&receipt.conversation_id),
        Some(DesignRequestListing {
            places: 2,
            whole_design: true
        })
    );
    assert_eq!(
        listed(&other.conversation_id),
        Some(DesignRequestListing {
            places: 1,
            whole_design: false
        })
    );
}

#[test]
fn shown_places_are_relocated_to_the_current_design() {
    let fixture = Fixture::new();
    let saved = fixture.save(
        vec![
            fixture.element("<p", "hero"),
            fixture.element("<button", "blue"),
        ],
        "",
    );
    let receipt = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Describe))
        .unwrap();
    let changed = SOURCE.replace(
        "<main class=\"page\">",
        "<main class=\"page\">\n<h2>Ride</h2>",
    );
    std::fs::write(fixture.design_file(), &changed).unwrap();
    let shown = fixture
        .app
        .design_request_places(&receipt.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(shown.message_id, receipt.message_id);
    assert_eq!(shown.action, DesignAction::Describe);
    assert_eq!(shown.viewport, viewport());
    assert_eq!(shown.places.len(), 2);
    assert_eq!(shown.places[1].words, "blue");
    match &shown.places[1].anchor.current {
        DiscussionAttachment::Located(AnchorResolution::Attached(attachment)) => assert_eq!(
            attachment.range().start(),
            changed.find("<button").unwrap() as u64
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_discussion_without_a_design_request_shows_no_places() {
    let fixture = Fixture::new();
    let readme = fixture
        .app
        .read_document(fixture.specification(), "README.md")
        .unwrap();
    let draft = fixture
        .app
        .start_discussion_draft(
            fixture.specification(),
            &uuid::Uuid::new_v4().to_string(),
            "README.md",
            &readme.revision,
            Utf16Range::new(2, 10),
        )
        .unwrap();
    let draft = fixture
        .app
        .save_draft(&draft.id, draft.revision, "", "A note")
        .unwrap();
    let receipt = fixture
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    assert!(
        fixture
            .app
            .design_request_places(&receipt.conversation_id)
            .unwrap()
            .is_none()
    );
}

#[test]
fn the_composer_offers_an_empty_send_only_with_a_selection_or_kept_places() {
    let fixture = Fixture::new();
    let state = |discussion_draft_id: Option<String>, selection_open| {
        fixture
            .app
            .design_composer_state(DesignComposerRequest {
                specification_id: fixture.specification().to_owned(),
                relative_path: DESIGN.into(),
                discussion_draft_id,
                selection_open,
            })
            .unwrap()
            .send_without_text
    };
    assert!(!state(None, false), "nothing selected and nothing kept");
    assert!(state(None, true), "Polish of the open selection");
    fixture.save(vec![fixture.element("<p", "")], "");
    assert!(state(None, false), "the kept places");
    let dialog = fixture.dialog(&fixture.element("<button", ""), "Blue");
    assert!(!state(Some(dialog.id.clone()), true), "the field has text");
    assert!(
        !fixture
            .app
            .composer_state_for_draft(&dialog.id)
            .unwrap()
            .send_without_text,
        "other composers never send empty"
    );
}

#[test]
fn the_request_and_its_views_blocked_files_reach_the_agent_context() {
    let fixture = Fixture::new();
    let view = fixture
        .app
        .register_design_view(
            WINDOW,
            ORIGIN,
            DesignViewRequest {
                specification_id: fixture.specification_id.clone(),
                relative_path: DESIGN.into(),
                source: DesignViewSource::Live {
                    expected_revision: fixture.revision(),
                },
                replaces: None,
            },
            &Cancellation::new(),
        )
        .unwrap();
    let design = view.url.strip_prefix(ORIGIN).unwrap();
    let missing = design.replace("checkout.html", "missing.png");
    assert!(
        fixture
            .app
            .design_resource(WINDOW, &missing, Some("image"), &Cancellation::new())
            .is_err()
    );
    let saved = fixture.save(Vec::new(), "");
    let current = fixture.element("<button", "");
    let dialog = fixture.dialog(&current, "Make it blue");
    let receipt = fixture
        .send(DesignSubmitRequest {
            view_ids: vec![view.view_id.clone()],
            ..fixture.request(&saved, Some(&dialog), Some(current), DesignAction::Describe)
        })
        .unwrap();
    let context = {
        let state = fixture.app.writer().unwrap();
        crate::design::request_context::request_context(
            &state.store.connection,
            &state.store.directory,
            &receipt.message_id,
        )
        .unwrap()
        .unwrap()
    };
    let start = offset_of("<button");
    let end = (SOURCE.find("</button>").unwrap() + "</button>".len()) as u64;
    assert_eq!(
        serde_json::to_value(&context).unwrap(),
        json!({
            "action": "Describe",
            "canvas": null,
            "viewport": {"width": 393, "height": 852, "name": "iPhone 16"},
            "places": [{
                "number": 1,
                "kind": "Element",
                "words": "Make it blue",
                "screen": {"file": DESIGN, "node": null, "state": null,
                           "revision": fixture.revision()},
                "element": {"tag": "button", "path": ["html", "body", "main.page", "button.pay"],
                            "text": "Pay now", "stand_in": null},
                "source": {"bytes": [start, end], "lines": [7, 7]},
                "box": {"x": 22.0, "y": 410.0, "width": 108.0, "height": 64.0},
                "styles": {"color": "rgb(17, 24, 39)"},
                "accessibility": {"role": "button", "name": "Pay now",
                                  "computed_by": "Peer Spec"}
            }],
            "blocked_requests": [{"kind": "File",
                                  "url": "specs/checkout/designs/missing.png",
                                  "reason": "Missing"}]
        })
    );
}

#[test]
fn a_view_that_shows_none_of_the_places_designs_is_refused() {
    let fixture = Fixture::new();
    let view = fixture
        .app
        .register_design_view(
            WINDOW,
            ORIGIN,
            DesignViewRequest {
                specification_id: fixture.brand_id.clone(),
                relative_path: BRAND.into(),
                source: DesignViewSource::Live {
                    expected_revision: files::digest(BRAND_SOURCE.as_bytes()),
                },
                replaces: None,
            },
            &Cancellation::new(),
        )
        .unwrap();
    let saved = fixture.save(vec![fixture.element("<p", "bigger")], "");
    let before = fixture.written();
    let error = fixture
        .send(DesignSubmitRequest {
            view_ids: vec![view.view_id.clone()],
            ..fixture.request(&saved, None, None, DesignAction::Describe)
        })
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    assert_eq!(fixture.written(), before);
}

#[test]
fn actions_of_later_increments_are_not_available_yet() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "three ways")], "");
    let before = fixture.written();
    let error = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Variations))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Unavailable(_)), "{error}");
    assert_eq!(fixture.written(), before);
}

/// SPEC-024 T2.7: Design a screen sends only to your own agent as an editing request, and a
/// posted screen request is a placeless `NewScreen` request that lists as no design discussion.
#[test]
fn a_screen_request_is_recorded_with_its_message_and_names_no_place() {
    let fixture = Fixture::new();
    let owner = DiscussionOwner::specification(fixture.specification());
    let draft = fixture
        .app
        .start_chat_draft(&owner, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = fixture
        .app
        .save_draft(&draft.id, draft.revision, "", "A settings screen")
        .unwrap();
    let request = |to: ComposerRecipient, answer_only: bool| SubmitRequest {
        draft_id: draft.id.clone(),
        draft_revision: draft.revision,
        submission_id: uuid::Uuid::new_v4().to_string(),
        content_digest: "screen".into(),
        to,
        answer_only,
        choice: None,
        refinement_id: None,
    };
    for refused in [
        request(ComposerRecipient::Chat, false),
        request(ComposerRecipient::OwnAgent, true),
    ] {
        assert!(matches!(
            fixture.app.submit_design_screen(refused),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
    let posted = fixture
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let context = {
        let state = fixture.app.writer().unwrap();
        record_screen_request(&state.store.connection, &posted).unwrap();
        crate::design::request_context::request_context(
            &state.store.connection,
            &state.store.directory,
            &posted.message_id,
        )
        .unwrap()
        .unwrap()
    };
    assert_eq!(context.action, DesignAction::NewScreen);
    assert!(context.places.is_empty() && context.blocked_requests.is_empty());
    // A later message of the discussion does not start it, so it requests no screen.
    let reply = Submission {
        message_id: uuid::Uuid::new_v4().to_string(),
        ..posted.clone()
    };
    assert!(matches!(
        record_screen_request(&fixture.app.writer().unwrap().store.connection, &reply),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(
        fixture
            .app
            .design_request_places(&posted.conversation_id)
            .unwrap()
            .is_none()
    );
}
