//! Design drafts and requests (SPEC-024 T2.3, T4.2): durable drafts, relocation, the
//! one-transaction send through the shared submission path, the request's text, the composer's
//! empty Send, the Discussions listing, the shown places, the agent context entry and the
//! request's pictures as message attachments.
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
        self.send_with(request, Vec::new())
    }

    fn send_with(
        &self,
        request: DesignSubmitRequest,
        pictures: Vec<CapturedPicture>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        self.app.submit_design_request(WINDOW, request, pictures)
    }

    /// The attachments of message `message_id`, in order.
    fn message_attachments(&self, message_id: &str) -> Vec<crate::attachments::Attachment> {
        crate::attachments::list(
            &self.app.writer().unwrap().store.connection,
            crate::attachments::Holder::Message(message_id),
        )
        .unwrap()
    }

    /// The design pictures of the posted message of `receipt` as the transcript reads them.
    fn message_pictures(&self, receipt: &SubmitReceipt) -> Vec<MessageDesignPicture> {
        self.app
            .list_messages(&receipt.conversation_id, 0)
            .unwrap()
            .into_iter()
            .find(|message| message.id == receipt.message_id)
            .unwrap()
            .design_pictures
    }

    /// The `design_pictures` rows of `message_id`: ordinal, screen, attachment ordinal, reason.
    fn pictures(&self, message_id: &str) -> Vec<(i64, String, Option<i64>, Option<String>)> {
        let state = self.app.writer().unwrap();
        let mut query = state
            .store
            .connection
            .prepare(
                "SELECT ordinal,screen_path,attachment_ordinal,no_picture_reason FROM design_pictures
                 WHERE message_id=?1 AND role='Request' ORDER BY ordinal",
            )
            .unwrap();
        query
            .query_map([message_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// The selection dialog on `place` with `text` and the files `attached` added to it.
    fn dialog_with_files(
        &self,
        place: &DesignPlaceInput,
        text: &str,
        attached: &[Vec<u8>],
    ) -> crate::conversations::Draft {
        let mut draft = self.dialog(place, text);
        for (index, bytes) in attached.iter().enumerate() {
            draft = self
                .app
                .add_draft_attachment(
                    &draft.id,
                    draft.revision,
                    &format!("notes-{index}.txt"),
                    bytes,
                )
                .unwrap();
        }
        draft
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
        component: None,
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
            whole_design: true,
            state: None
        })
    );
    assert_eq!(
        listed(&other.conversation_id),
        Some(DesignRequestListing {
            places: 1,
            whole_design: false,
            state: None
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
fn an_area_follows_the_first_start_tag_and_keeps_its_region() {
    let fixture = Fixture::new();
    let region = Region {
        x: 16.0,
        y: 120.5,
        width: 240.0,
        height: 96.25,
        viewport_width: 393,
        viewport_height: 852,
    };
    let area = |words: &str| DesignPlaceInput {
        target: DesignPlaceTarget::Area { region },
        ..fixture.element("<button", words)
    };
    // A kept area relocates with the document's first start tag after an edit above it.
    let saved = fixture.save(vec![area("roomier")], "");
    let changed = SOURCE.replace(
        "<!doctype html>\n<html>",
        "<!doctype html>\n<!-- edited -->\n<html lang=\"en\">",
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
    assert!(!relocated.places[0].not_found);
    assert_eq!(relocated.places[0].source_revision, revision);
    assert_eq!(
        relocated.places[0].target,
        DesignPlaceTarget::Area { region }
    );

    // A sent area's discussion stays attached to the new first start tag and keeps its region.
    std::fs::write(fixture.design_file(), SOURCE).unwrap();
    let current = area("");
    let dialog = fixture.dialog(&current, "Give this part more room");
    let saved = fixture.save(Vec::new(), "");
    let receipt = fixture
        .send(fixture.request(&saved, Some(&dialog), Some(current), DesignAction::Describe))
        .unwrap();
    std::fs::write(fixture.design_file(), &changed).unwrap();
    let shown = fixture
        .app
        .design_request_places(&receipt.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(shown.places.len(), 1);
    assert_eq!(shown.places[0].target, DesignPlaceTarget::Area { region });
    assert_eq!(
        shown.places[0].anchor.original.element().unwrap().region,
        Some(region)
    );
    match &shown.places[0].anchor.current {
        DiscussionAttachment::Located(AnchorResolution::Attached(attachment)) => assert_eq!(
            attachment.range().start(),
            changed.find("<html").unwrap() as u64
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
            crate::agent::AgentActionIntent::RequestEdit,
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
                                  "computed_by": "PeerSpec"}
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

/// Every action, by a match without a wildcard: a new variant fails to compile here until the
/// test below covers it.
fn every_action() -> Vec<DesignAction> {
    let all = [
        DesignAction::Describe,
        DesignAction::Polish,
        DesignAction::Variations,
        DesignAction::ComponentEdit,
        DesignAction::ComponentUse,
        DesignAction::AddStates,
        DesignAction::FillContent,
        DesignAction::CheckSizes,
        DesignAction::NewScreen,
    ];
    for action in all {
        match action {
            DesignAction::Describe
            | DesignAction::Polish
            | DesignAction::Variations
            | DesignAction::ComponentEdit
            | DesignAction::ComponentUse
            | DesignAction::AddStates
            | DesignAction::FillContent
            | DesignAction::CheckSizes
            | DesignAction::NewScreen => {}
        }
    }
    all.to_vec()
}

/// SPEC-024 T5.8 (design §8, D58, D61): the actions are exactly the schema's list, the agent
/// context names each by its stored name, and the guide gives each its own instruction.
#[test]
fn the_actions_are_exactly_those_of_design_section_8() {
    let schema = SCHEMA
        .split_once("action TEXT NOT NULL CHECK(action IN (")
        .and_then(|(_, rest)| rest.split_once("))"))
        .unwrap()
        .0;
    let listed: Vec<String> = schema
        .split(',')
        .map(|name| name.trim().trim_matches('\'').to_owned())
        .collect();
    let actions = every_action();
    assert_eq!(
        actions
            .iter()
            .map(|action| action.as_str().to_owned())
            .collect::<Vec<_>>(),
        listed
    );
    let mut instructions = std::collections::BTreeSet::new();
    for action in actions {
        assert_eq!(
            serde_json::to_value(action).unwrap(),
            serde_json::Value::String(action.as_str().into())
        );
        assert_eq!(DesignAction::from_stored(action.as_str()).unwrap(), action);
        let instruction = crate::design::guide::design_guide(action).instruction;
        assert!(
            instruction.starts_with("This request: "),
            "{action:?} has no instruction"
        );
        assert!(
            instructions.insert(instruction),
            "{action:?} repeats an instruction"
        );
    }
    for cut in [
        "Match",
        "ComponentCreate",
        "StateOfScreen",
        "VariationsOfScreen",
    ] {
        assert!(DesignAction::from_stored(cut).is_err(), "{cut}");
    }
}

/// SPEC-024 T5.8 (REQ-181.1, D37): More ▸ Add states, Fill with realistic content and Check at
/// other sizes say what they ask, followed by the field's words; they name no component, the
/// agent context carries the action and its guide, and the dialog cannot send a new screen.
#[test]
fn more_actions_say_what_they_ask_with_the_words() {
    let fixture = Fixture::new();
    for (action, wording, guided) in [
        (
            DesignAction::AddStates,
            ADD_STATES_WORDING,
            "#empty, #loading, #error",
        ),
        (
            DesignAction::FillContent,
            FILL_CONTENT_WORDING,
            "realistic fixture content",
        ),
        (DesignAction::CheckSizes, CHECK_SIZES_WORDING, "360 × 780"),
    ] {
        let saved = fixture.save(vec![fixture.element("<p", "")], "");
        let receipt = fixture
            .send(fixture.request(&saved, None, None, action))
            .unwrap();
        assert_eq!(fixture.body(&receipt.message_id), wording);
        let context = {
            let state = fixture.app.writer().unwrap();
            crate::design::request_context::request_context(
                &state.store.connection,
                &state.store.directory,
                &receipt.message_id,
                crate::agent::AgentActionIntent::RequestEdit,
            )
            .unwrap()
            .unwrap()
        };
        assert_eq!(context.action, action);
        assert!(context.guide().instruction.contains(guided), "{action:?}");

        let saved = fixture.save(vec![fixture.element("<p", "for the trip list")], "");
        let receipt = fixture
            .send(fixture.request(&saved, None, None, action))
            .unwrap();
        assert_eq!(
            fixture.body(&receipt.message_id),
            format!("{wording}: for the trip list")
        );

        let saved = fixture.save(vec![fixture.element("<p", "")], "");
        let before = fixture.written();
        let error = fixture
            .send(DesignSubmitRequest {
                action_detail: Some("ps-button".into()),
                ..fixture.request(&saved, None, None, action)
            })
            .unwrap_err();
        assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
        assert_eq!(fixture.written(), before);
    }

    let saved = fixture.save(vec![fixture.element("<p", "a settings screen")], "");
    let before = fixture.written();
    let error = fixture
        .send(fixture.request(&saved, None, None, DesignAction::NewScreen))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    assert_eq!(fixture.written(), before);
}

/// SPEC-024 T5.7 (REQ-230.1): Variations asks for three alternatives of the selection, with the
/// field's words when there are any, and names no component.
#[test]
fn variations_ask_for_three_alternatives_with_the_words() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "")], "");
    let receipt = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Variations))
        .unwrap();
    assert_eq!(fixture.body(&receipt.message_id), VARIATIONS_WORDING);

    let saved = fixture.save(vec![fixture.element("<p", "bolder")], "");
    let receipt = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Variations))
        .unwrap();
    assert_eq!(
        fixture.body(&receipt.message_id),
        format!("{VARIATIONS_WORDING}: bolder")
    );

    let saved = fixture.save(vec![fixture.element("<p", "")], "");
    let before = fixture.written();
    let error = fixture
        .send(DesignSubmitRequest {
            action_detail: Some("ps-button".into()),
            ..fixture.request(&saved, None, None, DesignAction::Variations)
        })
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    assert_eq!(fixture.written(), before);
}

/// Variations vary one place: several places are refused, and so is an element of a canvas
/// screen, with nothing written. A whole screen sent from a canvas is accepted, and its turn is
/// told to write three new screens beside it instead of variation markup.
#[test]
fn variations_take_one_place_and_a_canvas_varies_a_whole_screen() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", ""), fixture.screen()], "");
    let before = fixture.written();
    let error = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Variations))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    assert!(error.to_string().contains("one place at a time"), "{error}");
    assert_eq!(fixture.written(), before);

    std::fs::write(
        fixture.project.join("specs/checkout/flow.canvas"),
        r#"{"nodes":[{"id":"pay","type":"file","file":"designs/checkout.html","x":0,"y":0,"width":393,"height":852}],"edges":[]}"#,
    )
    .unwrap();
    let on_canvas = |place: DesignPlaceInput, expected: Option<i64>| {
        let place = DesignPlaceInput {
            screen_node: Some("pay".into()),
            ..place
        };
        fixture
            .app
            .save_design_draft(
                fixture.specification(),
                "flow.canvas",
                expected,
                fixture.draft(vec![place], ""),
            )
            .unwrap()
    };
    let element = on_canvas(fixture.element("<button", "bolder"), None);
    let error = fixture
        .send(fixture.request(&element, None, None, DesignAction::Variations))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Open the design file for Variations"),
        "{error}"
    );
    assert_eq!(fixture.written(), before);

    let screen = on_canvas(fixture.screen(), Some(element.revision));
    let receipt = fixture
        .send(fixture.request(&screen, None, None, DesignAction::Variations))
        .unwrap();
    let state = fixture.app.writer().unwrap();
    let context = crate::design::request_context::request_context(
        &state.store.connection,
        &state.store.directory,
        &receipt.message_id,
        crate::agent::AgentActionIntent::RequestEdit,
    )
    .unwrap()
    .unwrap();
    assert_eq!(context.canvas.as_deref(), Some("flow.canvas"));
    let guide = context.guide().text();
    for expected in [
        "-v1",
        "Variations of <screen name>",
        "80 pixels",
        "JSON Canvas 1.0",
    ] {
        assert!(guide.contains(expected), "{expected}");
    }
    assert!(!guide.contains("data-ps-variants"));
}

/// SPEC-024 T7.2 (REQ-235.3, D52): with `specs/brand` as the design system, Use here sends a
/// request on the screen naming a registered component (its own words when the field is empty),
/// and Edit is refused outside the design system's specification, without words and for a
/// component the system does not register; the agent context names the component.
#[test]
fn component_actions_name_a_component_of_the_design_system() {
    let fixture = Fixture::new();
    std::fs::write(
        fixture.project.join("specs/brand/components.js"),
        "customElements.define(\"ps-button\", class extends HTMLElement {});\n",
    )
    .unwrap();
    let project_id = fixture
        .app
        .list_catalog()
        .unwrap()
        .projects
        .into_iter()
        .find(|project| {
            project
                .specifications
                .iter()
                .any(|specification| specification.id == fixture.brand_id)
        })
        .unwrap()
        .id;
    let component = |action, detail: Option<&str>, words: &str| {
        let saved = fixture.save(vec![fixture.element("<button", words)], "");
        DesignSubmitRequest {
            action_detail: detail.map(str::to_owned),
            ..fixture.request(&saved, None, None, action)
        }
    };

    // Without a design system no component action is sent.
    let before = fixture.written();
    let error = fixture
        .send(component(DesignAction::ComponentUse, Some("ps-button"), ""))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    assert_eq!(fixture.written(), before);

    fixture
        .app
        .set_design_system(&project_id, Some(&fixture.brand_id), &Cancellation::new())
        .unwrap();
    for (action, detail, words) in [
        // Edit belongs to the design system's specification (D52).
        (DesignAction::ComponentEdit, Some("ps-button"), "Rounder"),
        // A component the system does not register, and none at all.
        (DesignAction::ComponentUse, Some("ps-card"), ""),
        (DesignAction::ComponentUse, Some("Button"), ""),
        (DesignAction::ComponentUse, None, ""),
        // Only a component action names one.
        (DesignAction::Describe, Some("ps-button"), "Bigger"),
    ] {
        let before = fixture.written();
        let error = fixture.send(component(action, detail, words)).unwrap_err();
        assert!(
            matches!(error, WorkbenchError::InvalidInput(_)),
            "{action:?} {detail:?}: {error}"
        );
        assert_eq!(fixture.written(), before, "{action:?} {detail:?}");
    }

    let receipt = fixture
        .send(component(DesignAction::ComponentUse, Some("ps-button"), ""))
        .unwrap();
    assert_eq!(fixture.body(&receipt.message_id), "Use ps-button here");
    let context = {
        let state = fixture.app.writer().unwrap();
        crate::design::request_context::request_context(
            &state.store.connection,
            &state.store.directory,
            &receipt.message_id,
            crate::agent::AgentActionIntent::RequestEdit,
        )
        .unwrap()
        .unwrap()
    };
    assert_eq!(context.action, DesignAction::ComponentUse);
    assert_eq!(context.component.as_deref(), Some("ps-button"));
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
            fixture.app.submit_design_screen(refused, None),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
    let posted = fixture
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let context = {
        let state = fixture.app.writer().unwrap();
        record_screen_request(&state.store.connection, &posted, None).unwrap();
        crate::design::request_context::request_context(
            &state.store.connection,
            &state.store.directory,
            &posted.message_id,
            crate::agent::AgentActionIntent::RequestEdit,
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
        record_screen_request(
            &fixture.app.writer().unwrap().store.connection,
            &reply,
            None
        ),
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

/// A PNG header of `width` × `height` pixels followed by `padding` bytes: what the core reads of
/// an image is its signature and header.
fn png(width: u32, height: u32, padding: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0x12, 0x34, 0x56, 0x78]);
    bytes.resize(bytes.len() + padding, 0);
    bytes
}

fn captured(bytes: Vec<u8>) -> CapturedPicture {
    CapturedPicture {
        screen_path: DESIGN.into(),
        variant: None,
        place: None,
        result: CaptureResult::Captured(bytes),
    }
}

/// SPEC-024 T4.2 (REQ-183.2, D53): a picture follows the dialog's own attachments on the posted
/// message and its screen and order are recorded beside it.
#[test]
fn a_picture_is_attached_after_the_dialogs_attachments_with_its_screen() {
    let fixture = Fixture::new();
    let current = fixture.element("<button", "");
    let dialog = fixture.dialog_with_files(&current, "Make it blue", &[b"spacing notes".to_vec()]);
    let saved = fixture.save(Vec::new(), "");
    let picture = png(786, 1704, 64);
    let receipt = fixture
        .send_with(
            fixture.request(&saved, Some(&dialog), Some(current), DesignAction::Describe),
            vec![captured(picture.clone())],
        )
        .unwrap();
    let attachments = fixture.message_attachments(&receipt.message_id);
    let names: Vec<_> = attachments.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["notes-0.txt", "screen-1.png"]);
    let shot = &attachments[1];
    assert_eq!(
        (
            shot.media_type.as_str(),
            shot.width,
            shot.height,
            shot.bytes
        ),
        ("image/png", Some(786), Some(1704), picture.len() as u64)
    );
    assert!(
        crate::storage::object_path(fixture.app.core.directory(), &shot.digest)
            .unwrap()
            .is_file()
    );
    assert_eq!(
        fixture.pictures(&receipt.message_id),
        [(1, DESIGN.to_owned(), Some(1), None)]
    );
    // The transcript reads the picture's screen and attachment with the message (REQ-183.3).
    assert_eq!(
        fixture.message_pictures(&receipt),
        [MessageDesignPicture {
            screen_path: DESIGN.to_owned(),
            variant: None,
            place: None,
            role: crate::design::request_context::PictureRole::Request,
            content: DesignPictureContent::Attached {
                attachment_id: shot.id.clone()
            },
        }]
    );
}

/// SPEC-024 T4.2: a picture is a PNG or JPEG of one of the request's screens; anything else
/// refuses the send with nothing written.
#[test]
fn a_picture_with_a_wrong_signature_or_screen_is_refused_with_nothing_written() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "hero")], "");
    let request = fixture.request(&saved, None, None, DesignAction::Describe);
    let written = fixture.written();
    let mut gif = b"GIF89a".to_vec();
    gif.extend([16, 0, 16, 0, 0, 0, 0, b';']);
    for (pictures, expected) in [
        (
            vec![captured(b"not a picture".to_vec())],
            "not a PNG or JPEG",
        ),
        (vec![captured(gif)], "not a PNG or JPEG"),
        (
            vec![captured(b"\x89PNG\r\n\x1a\nbroken".to_vec())],
            "header",
        ),
        (
            vec![CapturedPicture {
                screen_path: "designs/other.html".into(),
                ..captured(png(10, 10, 0))
            }],
            "none of the request's places",
        ),
        (
            vec![captured(png(10, 10, 0)), captured(png(20, 20, 0))],
            "more than one picture",
        ),
        (
            vec![CapturedPicture {
                variant: Some(1),
                ..captured(png(10, 10, 0))
            }],
            "variants",
        ),
        // A close-up is of an element, point or area of the request (SPEC-034 D8); it has no place 2.
        (
            vec![CapturedPicture {
                place: Some(2),
                ..captured(png(10, 10, 0))
            }],
            "close-up",
        ),
    ] {
        let error = fixture.send_with(request.clone(), pictures).unwrap_err();
        assert!(
            matches!(&error, WorkbenchError::InvalidInput(message) if message.contains(expected)),
            "{error}"
        );
        assert_eq!(fixture.written(), written);
    }
    assert!(fixture.stored().is_some(), "the design draft is kept");
}

/// SPEC-024 T4.2 (REQ-183.1): a picture over 3.75 MiB or over 2576 pixels a side is refused.
#[test]
fn an_oversized_picture_is_refused_with_nothing_written() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "hero")], "");
    let request = fixture.request(&saved, None, None, DesignAction::Describe);
    let written = fixture.written();
    for picture in [
        png(800, 600, crate::attachments::MAX_IMAGE_BYTES as usize),
        png(MAXIMUM_PICTURE_EDGE + 1, 100, 0),
    ] {
        let error = fixture
            .send_with(request.clone(), vec![captured(picture)])
            .unwrap_err();
        assert!(matches!(error, WorkbenchError::Limit(_)), "{error}");
        assert_eq!(fixture.written(), written);
    }
    fixture
        .send_with(request, vec![captured(png(MAXIMUM_PICTURE_EDGE, 100, 0))])
        .unwrap();
}

/// SPEC-024 T4.2 (REQ-183.2): pictures count toward the message's attachment limits with the
/// dialog's attachments; over 10 attachments or 32 MiB the send is refused with that limit's
/// reason and nothing is posted.
#[test]
fn pictures_over_the_messages_attachment_limits_refuse_the_send_with_nothing_posted() {
    let fixture = Fixture::new();
    let current = fixture.element("<button", "");
    let small: Vec<Vec<u8>> = (0..crate::attachments::MAX_ATTACHMENTS)
        .map(|index| format!("note {index}").into_bytes())
        .collect();
    let large = vec![b'a'; 15 * 1024 * 1024];
    for (attached, reason) in [
        (small, "at most 10 attachments"),
        (vec![large.clone(), large], "32 MB together"),
    ] {
        let dialog = fixture.dialog_with_files(&current, "Make it blue", &attached);
        let saved = fixture.save(Vec::new(), "");
        let written = fixture.written();
        let error = fixture
            .send_with(
                fixture.request(
                    &saved,
                    Some(&dialog),
                    Some(current.clone()),
                    DesignAction::Describe,
                ),
                vec![captured(png(800, 600, 3 * 1024 * 1024))],
            )
            .unwrap_err();
        assert!(
            matches!(&error, WorkbenchError::Limit(message) if message.contains(reason)),
            "{error}"
        );
        assert_eq!(fixture.written(), written, "nothing is posted");
        assert_eq!(
            fixture.count("SELECT COUNT(*) FROM design_pictures WHERE ?1=?1", ""),
            0
        );
        assert!(fixture.stored().is_some(), "the design draft is kept");
        let kept = fixture.app.read_draft(&dialog.id).unwrap();
        assert_eq!(
            (kept.conversation_id, kept.revision),
            (None, dialog.revision)
        );
        fixture
            .app
            .clear_design_draft(&saved.id, saved.revision)
            .unwrap();
    }
}

/// SPEC-024 T4.2 (REQ-183.4): a failed capture is recorded with its reason and the request is
/// still sent.
#[test]
fn a_failed_capture_is_recorded_with_its_reason() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "hero")], "");
    let receipt = fixture
        .send_with(
            fixture.request(&saved, None, None, DesignAction::Describe),
            vec![CapturedPicture {
                screen_path: DESIGN.into(),
                variant: None,
                place: None,
                result: CaptureResult::Failed("  The window was minimised.  ".into()),
            }],
        )
        .unwrap();
    assert!(fixture.message_attachments(&receipt.message_id).is_empty());
    assert_eq!(
        fixture.pictures(&receipt.message_id),
        [(
            1,
            DESIGN.to_owned(),
            None,
            Some("The window was minimised.".to_owned())
        )]
    );
    assert_eq!(
        fixture.message_pictures(&receipt),
        [MessageDesignPicture {
            screen_path: DESIGN.to_owned(),
            variant: None,
            place: None,
            role: crate::design::request_context::PictureRole::Request,
            content: DesignPictureContent::Missing {
                reason: "The window was minimised.".to_owned()
            },
        }]
    );
    let saved = fixture.save(vec![fixture.element("<p", "hero")], "");
    let error = fixture
        .send_with(
            fixture.request(&saved, None, None, DesignAction::Describe),
            vec![CapturedPicture {
                screen_path: DESIGN.into(),
                variant: None,
                place: None,
                result: CaptureResult::Failed(" ".into()),
            }],
        )
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
}

/// SPEC-024 T4.2 (D53): a retry with the same identity returns the stored receipt and drops its
/// pictures.
#[test]
fn a_retry_returns_the_receipt_and_drops_its_pictures() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "hero")], "");
    let request = fixture.request(&saved, None, None, DesignAction::Describe);
    let receipt = fixture
        .send_with(request.clone(), vec![captured(png(800, 600, 0))])
        .unwrap();
    let written = fixture.written();
    let retried = png(400, 300, 0);
    assert_eq!(
        fixture
            .send_with(request.clone(), vec![captured(retried.clone())])
            .unwrap(),
        receipt
    );
    assert_eq!(
        fixture
            .send_with(request, vec![captured(b"not a picture".to_vec())])
            .unwrap(),
        receipt,
        "a retry does not look at its pictures"
    );
    assert_eq!(fixture.written(), written);
    assert_eq!(fixture.message_attachments(&receipt.message_id).len(), 1);
    assert_eq!(fixture.pictures(&receipt.message_id).len(), 1);
    assert!(
        !crate::storage::object_path(fixture.app.core.directory(), &files::digest(&retried))
            .unwrap()
            .exists(),
        "the retry's picture is not installed"
    );
}

/// SPEC-024 T4.2: a picture goes with its discussion; once nothing references it, the storage
/// sweep removes its object.
#[test]
fn a_picture_is_swept_once_its_discussion_is_deleted() {
    let fixture = Fixture::new();
    let saved = fixture.save(vec![fixture.element("<p", "hero")], "");
    let receipt = fixture
        .send_with(
            fixture.request(&saved, None, None, DesignAction::Describe),
            vec![captured(png(800, 600, 16))],
        )
        .unwrap();
    let digest = fixture.message_attachments(&receipt.message_id)[0]
        .digest
        .clone();
    let object = crate::storage::object_path(fixture.app.core.directory(), &digest).unwrap();
    let sweep = || {
        fixture
            .app
            .clear_storage(&Cancellation::new(), std::time::Duration::ZERO)
            .unwrap()
    };
    sweep();
    assert!(object.is_file(), "the message keeps its picture");
    let preview = fixture
        .app
        .preview_discussion_deletion(&receipt.conversation_id)
        .unwrap();
    fixture
        .app
        .delete_discussion(&receipt.conversation_id, &preview.revision_token)
        .unwrap();
    assert_eq!(
        fixture.count("SELECT COUNT(*) FROM design_pictures WHERE ?1=?1", ""),
        0
    );
    assert_eq!(
        fixture.count("SELECT COUNT(*) FROM attachments WHERE ?1=?1", ""),
        0
    );
    sweep();
    assert!(!object.exists(), "the unreferenced picture is swept");
}

/// SPEC-024 T6.3 (REQ-232.5, REQ-231.5): a canvas has one draft whose places are on its screens;
/// a request sent from it holds places on two screens with their nodes and records the canvas, so
/// the agent context freezes the canvas map. The designs' own drafts stay empty.
#[test]
fn a_canvas_draft_holds_places_on_two_screens_and_its_request_names_the_canvas() {
    let fixture = Fixture::new();
    let done = "<!doctype html>\n<html><body><h1 id=\"done\">Done</h1></body></html>\n";
    let folder = fixture.project.join("specs/checkout");
    std::fs::write(folder.join("designs/done.html"), done).unwrap();
    std::fs::write(
        folder.join("flow.canvas"),
        r#"{"nodes":[{"id":"pay","type":"file","file":"designs/checkout.html","x":0,"y":0,"width":393,"height":852},{"id":"done","type":"file","file":"designs/done.html","x":500,"y":0,"width":393,"height":852}],"edges":[]}"#,
    )
    .unwrap();
    let first = DesignPlaceInput {
        screen_node: Some("pay".into()),
        ..fixture.element("<button", "bluer")
    };
    let saved = fixture
        .app
        .save_design_draft(
            fixture.specification(),
            "flow.canvas",
            None,
            fixture.draft(vec![first], ""),
        )
        .unwrap();
    assert_eq!(saved.relative_path, "flow.canvas");
    assert_eq!(saved.places[0].screen_node.as_deref(), Some("pay"));
    assert!(
        fixture.stored().is_none(),
        "the design's own draft stays empty"
    );
    let other = DesignPlaceInput {
        target: DesignPlaceTarget::Element {
            offset: done.find("<h1").unwrap() as u64,
            stand_in: None,
        },
        screen_path: "designs/done.html".into(),
        screen_node: Some("done".into()),
        source_revision: files::digest(done.as_bytes()),
        ..fixture.element("<button", "")
    };
    let receipt = fixture
        .send(fixture.request(&saved, None, Some(other), DesignAction::Describe))
        .unwrap();
    let canvas: Option<String> = fixture
        .app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT canvas_path FROM design_requests WHERE message_id=?1",
            [&receipt.message_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(canvas.as_deref(), Some("flow.canvas"));
    assert_eq!(
        fixture.count(
            "SELECT COUNT(DISTINCT screen_node) FROM design_places WHERE owner_kind='Message' AND owner_id=?1",
            &receipt.message_id
        ),
        2
    );
    assert!(
        fixture
            .app
            .open_design_draft(fixture.specification(), "flow.canvas")
            .unwrap()
            .is_none(),
        "the canvas's draft is gone once sent"
    );
}

/// SPEC-024 T6.6 (REQ-237.2): Add > New screen on a canvas records the canvas and the node the
/// screen goes beside, and its turn receives the request entry with them and the guide that adds
/// the node; a target that is not a canvas or names an empty node is refused.
#[test]
fn a_screen_request_from_a_canvas_names_the_canvas_and_the_node_beside() {
    let fixture = Fixture::new();
    let owner = DiscussionOwner::specification(fixture.specification());
    let posted = |canvas: Option<ScreenOnCanvas>| {
        let draft = fixture
            .app
            .start_chat_draft(&owner, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let draft = fixture
            .app
            .save_draft(&draft.id, draft.revision, "", "A paused ride screen")
            .unwrap();
        let posted = fixture
            .app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let state = fixture.app.writer().unwrap();
        record_screen_request(&state.store.connection, &posted, canvas.as_ref())
            .map(|()| posted.message_id.clone())
    };
    for refused in [
        ScreenOnCanvas {
            canvas_path: "designs/ride.html".into(),
            beside: None,
        },
        ScreenOnCanvas {
            canvas_path: "app.canvas".into(),
            beside: Some(String::new()),
        },
    ] {
        assert!(matches!(
            posted(Some(refused)),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
    let message_id = posted(Some(ScreenOnCanvas {
        canvas_path: "app.canvas".into(),
        beside: Some("riding".into()),
    }))
    .unwrap();
    let state = fixture.app.writer().unwrap();
    let context = crate::design::request_context::request_context(
        &state.store.connection,
        &state.store.directory,
        &message_id,
        crate::agent::AgentActionIntent::RequestEdit,
    )
    .unwrap()
    .unwrap();
    assert_eq!(context.action, DesignAction::NewScreen);
    assert_eq!(context.canvas.as_deref(), Some("app.canvas"));
    assert_eq!(context.beside.as_deref(), Some("riding"));
    assert!(context.component.is_none());
    assert!(context.has_entry());
    let guide = context.guide().text();
    assert!(guide.contains("JSON Canvas") && guide.contains("\"beside\""));
    let entry: serde_json::Value =
        serde_json::from_str(&context.entry(|_| None, false, true).unwrap()).unwrap();
    assert_eq!(entry["beside"], "riding");
    assert_eq!(entry["canvas"], "app.canvas");
}

/// A point at (`x`, `y`) of the design shown at [`viewport`], on the element whose start tag is `tag`.
fn point_at(fixture: &Fixture, tag: &str, x: f64, y: f64) -> DesignPlaceInput {
    DesignPlaceInput {
        target: DesignPlaceTarget::Point {
            offset: offset_of(tag),
            stand_in: None,
            point: DesignPoint {
                x,
                y,
                viewport_width: 393,
                viewport_height: 852,
            },
        },
        ..fixture.element(tag, "")
    }
}

/// SPEC-034 D8: a point is anchored on the element under it and stored as a point; the agent
/// receives the point, the viewport, the element under it and a close-up picture of it.
#[test]
fn a_point_reaches_the_agent_with_its_element_and_its_close_up() {
    let fixture = Fixture::new();
    let current = point_at(&fixture, "<button", 48.5, 432.0);
    let dialog = fixture.dialog(&current, "Round this corner");
    let saved = fixture.save(Vec::new(), "");
    let receipt = fixture
        .send_with(
            fixture.request(
                &saved,
                Some(&dialog),
                Some(current.clone()),
                DesignAction::Describe,
            ),
            vec![
                captured(png(786, 1704, 0)),
                CapturedPicture {
                    place: Some(1),
                    ..captured(png(64, 64, 0))
                },
            ],
        )
        .unwrap();
    assert_eq!(
        fixture.count(
            "SELECT COUNT(*) FROM design_places WHERE owner_id=?1 AND kind='Point'",
            &receipt.message_id
        ),
        1
    );
    let shown = fixture
        .app
        .design_request_places(&receipt.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(shown.places[0].target, current.target);
    assert_eq!(
        fixture
            .message_pictures(&receipt)
            .iter()
            .map(|picture| picture.place)
            .collect::<Vec<_>>(),
        [None, Some(1)]
    );
    let context = {
        let state = fixture.app.writer().unwrap();
        crate::design::request_context::request_context(
            &state.store.connection,
            &state.store.directory,
            &receipt.message_id,
            crate::agent::AgentActionIntent::RequestEdit,
        )
        .unwrap()
        .unwrap()
    };
    let start = offset_of("<button");
    let end = (SOURCE.find("</button>").unwrap() + "</button>".len()) as u64;
    assert_eq!(
        serde_json::to_value(&context.places).unwrap(),
        json!([{
            "number": 1,
            "kind": "Point",
            "words": "Round this corner",
            "screen": {"file": DESIGN, "node": null, "state": null,
                       "revision": fixture.revision()},
            "element": {"tag": "button", "path": ["html", "body", "main.page", "button.pay"],
                        "text": "Pay now", "stand_in": null},
            "source": {"bytes": [start, end], "lines": [7, 7]},
            "point": {"x": 48.5, "y": 432.0},
            "box": {"x": 22.0, "y": 410.0, "width": 108.0, "height": 64.0},
            "styles": {"color": "rgb(17, 24, 39)"},
            "accessibility": {"role": "button", "name": "Pay now", "computed_by": "PeerSpec"}
        }])
    );
    assert_eq!(
        serde_json::to_value(&context.viewport).unwrap(),
        json!({"width": 393, "height": 852, "name": "iPhone 16"})
    );
    let entry: serde_json::Value =
        serde_json::from_str(&context.entry(|_| None, false, true).unwrap()).unwrap();
    assert_eq!(entry["images"][0]["place"], serde_json::Value::Null);
    assert_eq!(entry["images"][1]["place"], 1);
    assert_eq!(
        entry["images"][1]["shows"],
        "a close-up of the numbered place on the screen (for a pointed element, its whole component)"
    );
}

/// SPEC-034 D8: a point outside the screen it was pointed at is refused.
#[test]
fn a_point_outside_its_screen_is_refused() {
    let fixture = Fixture::new();
    for (x, y) in [(393.5, 10.0), (-1.0, 10.0), (10.0, 900.0)] {
        let outside = point_at(&fixture, "<button", x, y);
        let error = fixture
            .app
            .start_design_discussion_draft(
                fixture.specification(),
                &uuid::Uuid::new_v4().to_string(),
                DESIGN,
                &fixture.revision(),
                &outside.target,
            )
            .unwrap_err();
        assert!(
            matches!(&error, WorkbenchError::InvalidInput(message) if message.contains("outside")),
            "{error}"
        );
    }
}

/// SPEC-035 T13: once an answer in a design discussion offers options with previews, the
/// transcript carries the context they show in: the design's current styles (inline and linked),
/// its classes and the size of the request's place; no script of the design. A discussion
/// without options reads no design.
#[test]
fn a_design_discussions_option_previews_show_in_the_designs_context() {
    let fixture = Fixture::new();
    let current = fixture.element("<button", "");
    let dialog = fixture.dialog(&current, "Redesign this button");
    let saved = fixture.save(Vec::new(), "");
    let receipt = fixture
        .send(fixture.request(&saved, Some(&dialog), Some(current), DesignAction::Describe))
        .unwrap();
    let conversation = receipt.conversation_id.clone();
    let context = |fixture: &Fixture| {
        let state = fixture.app.writer().unwrap();
        fixture
            .app
            .option_preview_context(&state.store.connection, &conversation)
            .unwrap()
    };
    assert_eq!(context(&fixture), None, "no options yet");

    std::fs::write(
        fixture.design_file(),
        "<html><head><style>.pay { border-radius: 99px; }</style>\
         <link rel=\"stylesheet\" href=\"theme.css\"><script>window.secret = 1;</script></head>\
         <body class=\"dark\"><button class=\"pay\">Pay now</button></body></html>",
    )
    .unwrap();
    std::fs::write(
        fixture.project.join("specs/checkout/designs/theme.css"),
        ":root { --accent: #0a84ff; }",
    )
    .unwrap();
    let answer = uuid::Uuid::new_v4().to_string();
    {
        let state = fixture.app.writer().unwrap();
        crate::conversations::append_agent_message(
            &state.store.connection,
            &conversation,
            &answer,
            "Two directions:\n\n```peer-spec-options\n{\"options\": [\
             {\"title\": \"Pill\", \"preview\": \"<button class=\\\"pay\\\">Pay</button>\"},\
             {\"title\": \"Square\"}]}\n```\n",
            "codex:fixture",
            &receipt.message_id,
            &[],
        )
        .unwrap();
    }
    let context = context(&fixture).expect("the design's context");
    let json: serde_json::Value = serde_json::from_str(context.json()).unwrap();
    assert_eq!(
        json,
        json!({
            "styles": ".pay { border-radius: 99px; }\n:root { --accent: #0a84ff; }",
            "bodyClass": "dark",
            "width": 108,
            "height": 64,
        })
    );
    let html = fixture
        .app
        .list_messages(&conversation, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == answer)
        .unwrap()
        .html;
    assert!(
        html.contains(&format!("data-ps-option-context=\"{}\"", context.encoded())),
        "{html}"
    );
}

const TABLE_SOURCE: &str = "<!doctype html>
<html>
<body>
<main>
<table class=\"plans\">
<tr><th>Plan</th><th>Price</th></tr>
<tr><th>Pro</th><td>€12</td></tr>
</table>
<section class=\"list\"></section>
</main>
</body>
</html>
";

/// A component reported with a pick: `offset` of its place, why it is there, and its cell.
fn component(
    offset: u64,
    reason: PlaceReason,
    tag: &str,
    cell: Option<DesignPlaceCell>,
) -> DesignPlaceComponent {
    DesignPlaceComponent {
        offset,
        reason,
        tag: tag.into(),
        role: if tag == "table" {
            "table".into()
        } else {
            "list".into()
        },
        name: "Plans".into(),
        children: 2,
        bounds: DesignPlaceBox {
            x: 0.0,
            y: 100.0,
            width: 300.0,
            height: 80.0,
        },
        item: cell.is_none().then_some(2),
        cell,
    }
}

/// Design §6: a pointed table cell reaches the agent with its table (its whole range and lines)
/// and the cell's row, column and headers; a component the design's script made carries the
/// range of its nearest ancestor in the file and says so.
#[test]
fn a_pointed_cell_reaches_the_agent_with_its_table_and_a_script_made_list_its_ancestor() {
    let fixture = Fixture::new();
    std::fs::write(fixture.design_file(), TABLE_SOURCE).unwrap();
    let revision = files::digest(TABLE_SOURCE.as_bytes());
    let at = |tag: &str| TABLE_SOURCE.find(tag).unwrap() as u64;
    let place = |offset: u64, stand_in: Option<StandIn>, component: DesignPlaceComponent| {
        DesignPlaceInput {
            target: DesignPlaceTarget::Element { offset, stand_in },
            source_revision: revision.clone(),
            details: DesignPlaceDetails {
                component: Some(component),
                ..details()
            },
            ..fixture.element("<button", "Change the prices")
        }
    };
    let cell = DesignPlaceCell {
        row: 2,
        column: 2,
        row_header: "Pro".into(),
        column_header: "Price".into(),
    };
    let stand_in = StandIn {
        reason: crate::anchors::StandInReason::ScriptMade,
        path: vec![
            "html".into(),
            "body".into(),
            "main".into(),
            "section.list".into(),
            "ul".into(),
            "li".into(),
        ],
        text_excerpt: "Second".into(),
    };
    let saved = fixture.save(
        vec![
            place(
                at("<td"),
                None,
                component(at("<table"), PlaceReason::Own, "table", Some(cell)),
            ),
            place(
                at("<section"),
                Some(stand_in),
                component(at("<section"), PlaceReason::ScriptMade, "ul", None),
            ),
        ],
        "",
    );
    let receipt = fixture
        .send(fixture.request(&saved, None, None, DesignAction::Describe))
        .unwrap();
    let context = {
        let state = fixture.app.writer().unwrap();
        crate::design::request_context::request_context(
            &state.store.connection,
            &state.store.directory,
            &receipt.message_id,
            crate::agent::AgentActionIntent::RequestEdit,
        )
        .unwrap()
        .unwrap()
    };
    let table_end = (TABLE_SOURCE.find("</table>").unwrap() + "</table>".len()) as u64;
    let places = serde_json::to_value(&context.places).unwrap();
    assert_eq!(
        places[0]["component"],
        json!({
            "tag": "table", "role": "table", "name": "Plans", "children": 2,
            "box": {"x": 0.0, "y": 100.0, "width": 300.0, "height": 80.0},
            "source": {"bytes": [at("<table"), table_end], "lines": [5, 8]},
            "cell": {"row": 2, "column": 2, "row_header": "Pro", "column_header": "Price"}
        })
    );
    let section_end = (TABLE_SOURCE.find("</section>").unwrap() + "</section>".len()) as u64;
    assert_eq!(
        places[1]["component"]["source"],
        json!({"bytes": [at("<section"), section_end], "lines": [9, 9]})
    );
    assert_eq!(
        places[1]["component"]["source_note"],
        "The <ul> component was made by the design's script and is not in the file: source is the range of its nearest ancestor in the file, <section>."
    );
    assert_eq!(places[1]["component"]["item"], json!({"index": 2, "of": 2}));
}

/// A component offset that is not a start tag of the place's design is refused when it is kept.
#[test]
fn a_component_that_is_not_a_start_tag_is_refused() {
    let fixture = Fixture::new();
    let mut place = fixture.element("<button", "");
    place.details.component = Some(component(
        offset_of("<main") + 1,
        PlaceReason::Own,
        "main",
        None,
    ));
    let expected = fixture.stored().map(|draft| draft.revision);
    let error = fixture
        .app
        .save_design_draft(
            fixture.specification(),
            DESIGN,
            expected,
            fixture.draft(vec![place], ""),
        )
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
}

/// A changed design moves a place's component with its element: it stays the same source
/// ancestor of the element.
#[test]
fn relocation_moves_the_component_with_its_element() {
    let fixture = Fixture::new();
    let mut place = fixture.element("<button", "");
    place.details.component = Some(component(
        offset_of("<main"),
        PlaceReason::Own,
        "main",
        None,
    ));
    let saved = fixture.save(vec![place], "");
    let changed = SOURCE.replace("<body>", "<body>\n<header>Ride</header>");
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
    assert_eq!(
        relocated.places[0]
            .details
            .component
            .as_ref()
            .map(|component| component.offset),
        Some(changed.find("<main").unwrap() as u64)
    );
}

/// Places kept before components were reported have none and still load; a place without one
/// stores no component field.
#[test]
fn a_place_stored_without_a_component_still_loads() {
    let stored = r#"{"bounds":null,"viewport":{"width":393,"height":852,"name":null},"styles":{},"role":"","name":"","not_found":false}"#;
    let (details, not_found) = serde_json::from_str::<StoredDetails>(stored)
        .unwrap()
        .split();
    assert_eq!(details.component, None);
    assert!(!not_found);
    assert_eq!(
        serde_json::to_string(&StoredDetails::of(&details, false)).unwrap(),
        stored
    );
}
