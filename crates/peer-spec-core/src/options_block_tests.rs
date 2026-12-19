//! The options block grammar, its refusals, its markup and the message a choice posts
//! (SPEC-034 D10).
use super::*;

fn cards(json: &str) -> String {
    format!("```peer-spec-options\n{json}\n```\n")
}

fn render(body: &str, chosen: Option<&[u32]>) -> String {
    render_in(body, chosen, None)
}

/// `body` rendered as a discussion message whose option previews show in `previews`.
fn render_in(
    body: &str,
    chosen: Option<&[u32]>,
    previews: Option<&OptionPreviewContext>,
) -> String {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch("CREATE TABLE people(id TEXT, label TEXT, is_self INTEGER, pin TEXT);")
        .unwrap();
    let directory = std::env::temp_dir().join(format!("peer-options-{}", uuid::Uuid::new_v4()));
    let tokens = crate::peer_tokens::PeerTokenReader::load(&connection, &directory).unwrap();
    crate::reader::render_discussion_message(
        body,
        &tokens,
        &MessageReferences::without_specification(),
        chosen,
        previews,
    )
}

const THREE: &str = r#"{"question": "Which button?", "options": [
    {"title": " Solid ", "description": "Filled.", "preview": "<style>b{color:red}</style><b>Send</b>"},
    {"title": "Outline"},
    {"title": "<Text>", "description": "No border & no fill."}]}"#;

#[test]
fn a_minimal_block_needs_only_titles_and_defaults_to_one_choice() {
    let Ok(OptionsBlock::Cards {
        question,
        multiple,
        options,
    }) = parse(THREE)
    else {
        panic!("{:?}", parse(THREE));
    };
    assert_eq!(question.as_deref(), Some("Which button?"));
    assert!(!multiple);
    assert_eq!(options[0].title, "Solid", "titles are trimmed");
    assert_eq!(options[1].description, None);
    assert_eq!(options[1].preview, None);

    let Ok(OptionsBlock::Page { page, question }) = parse(r#"{"page": "proposals/buttons.html"}"#)
    else {
        panic!("a page needs only its path");
    };
    assert_eq!(
        (page.path.as_str(), page.title.as_str(), question),
        ("proposals/buttons.html", "buttons.html", None)
    );
}

#[test]
fn invalid_blocks_are_refused_with_their_reason() {
    let long = "x".repeat(61);
    let preview = "x".repeat(MAXIMUM_OPTION_PREVIEW_BYTES as usize + 1);
    for (source, expected) in [
        ("not json".to_owned(), "Malformed"),
        (r#"{"options": [{"title": "A"}]}"#.to_owned(), "OptionCount(1)"),
        (
            r#"{"options": [{"title": "A"},{"title": "B"},{"title": "C"},{"title": "D"},{"title": "E"}]}"#
                .to_owned(),
            "OptionCount(5)",
        ),
        (r#"{"options": [{"title": "A"},{"title": "B"}], "colour": 1}"#.to_owned(), "Malformed"),
        (r#"{"options": [{"title": "A"},{"title": "B"}], "page": "a.html"}"#.to_owned(), "Form"),
        (r#"{"page": "a.html", "multiple": true}"#.to_owned(), "Form"),
        (r#"{"question": "Q"}"#.to_owned(), "Form"),
        (r#"{"options": [{"title": " "},{"title": "B"}]}"#.to_owned(), "Blank"),
        (format!(r#"{{"options": [{{"title": "{long}"}},{{"title": "B"}}]}}"#), "TooLong"),
        (r#"{"options": [{"title": "A", "description": "one\ntwo"},{"title": "B"}]}"#.to_owned(), "LineBreak"),
        (format!(r#"{{"options": [{{"title": "A", "preview": "{preview}"}},{{"title": "B"}}]}}"#), "TooLong"),
        (r#"{"page": "../outside.html"}"#.to_owned(), "PagePath"),
        (r#"{"page": "/abs.html"}"#.to_owned(), "PagePath"),
        (r#"{"page": "https://example.com/a.html"}"#.to_owned(), "PagePath"),
        (r#"{"page": "notes.md"}"#.to_owned(), "PageKind"),
    ] {
        let refused = parse(&source).expect_err(&source);
        assert!(format!("{refused:?}").starts_with(expected), "{source}: {refused:?}");
    }
}

#[test]
fn the_first_block_becomes_cards_with_inert_previews_and_escaped_words() {
    let html = render(&format!("Here:\n\n{}", cards(THREE)), None);
    assert!(
        html.contains("<div class=\"peer-options\" data-ps-options=\"single\">"),
        "{html}"
    );
    assert!(
        html.contains("<p class=\"peer-options-question\">Which button?</p>"),
        "{html}"
    );
    assert_eq!(
        html.matches("class=\"peer-option\" data-ps-option=")
            .count(),
        3,
        "{html}"
    );
    let encoded = crate::base64::encode(
        b"<style>b{color:red}</style><b>Send</b>",
        crate::base64::STANDARD,
        true,
    );
    assert!(
        html.contains(&format!("data-ps-option-preview=\"{encoded}\"")),
        "{html}"
    );
    assert!(
        !html.contains("<style>") && !html.contains("<b>Send"),
        "{html}"
    );
    assert!(
        html.contains("&lt;Text&gt;") && html.contains("No border &amp; no fill."),
        "{html}"
    );
    assert!(
        !html.contains("peer-spec-options"),
        "the source is not shown: {html}"
    );
}

#[test]
fn a_chosen_block_marks_its_cards() {
    let html = render(&cards(THREE), Some(&[1]));
    assert!(
        html.contains("class=\"peer-options is-answered\""),
        "{html}"
    );
    assert!(
        html.contains("class=\"peer-option is-chosen\" data-ps-option=\"1\""),
        "{html}"
    );
    assert_eq!(html.matches("is-chosen").count(), 1);
}

#[test]
fn invalid_later_and_quoted_blocks_stay_visible_code() {
    let invalid = render(&cards(r#"{"options": []}"#), None);
    assert!(
        invalid.contains("class=\"peer-options-invalid\""),
        "{invalid}"
    );
    assert!(
        invalid.contains("title=\"Options not shown: the block has 0 options"),
        "{invalid}"
    );
    assert!(
        invalid.contains("<code class=\"language-peer-spec-options\">{&quot;options&quot;: []}"),
        "{invalid}"
    );

    let twice = render(&format!("{}\n{}", cards(THREE), cards(THREE)), None);
    assert_eq!(twice.matches("data-ps-options=").count(), 1, "{twice}");
    assert!(twice.contains("only its first options block"), "{twice}");

    let one_line = r#"{"options": [{"title": "A"}, {"title": "B"}]}"#;
    let quoted = render(
        &format!("> ```peer-spec-options\n> {one_line}\n> ```\n"),
        None,
    );
    assert!(!quoted.contains("data-ps-options="), "{quoted}");
    assert!(quoted.contains("language-peer-spec-options"), "{quoted}");

    let elsewhere = crate::reader::render_message(&cards(THREE));
    assert!(
        !elsewhere.contains("data-ps-options="),
        "only discussion messages: {elsewhere}"
    );
}

#[test]
fn a_page_card_links_only_a_page_that_exists() {
    let html = render(
        &cards(r#"{"page": "proposals/buttons.html", "title": "Eight styles"}"#),
        None,
    );
    assert!(
        html.contains("<div class=\"peer-options is-page\">"),
        "{html}"
    );
    assert!(
        html.contains("<span class=\"peer-options-page is-missing\""),
        "{html}"
    );
    assert!(!html.contains("data-ps-doc="), "{html}");
}

#[test]
fn the_choice_names_its_options_in_order() {
    let Ok(block) = parse(THREE) else { panic!() };
    assert_eq!(block.choose(&[1]).unwrap().text, "Option 2 — Outline");
    for refused in [&[][..], &[0, 1], &[3], &[1, 1]] {
        assert!(
            matches!(block.choose(refused), Err(WorkbenchError::InvalidInput(_))),
            "{refused:?}"
        );
    }
    let Ok(several) = parse(&THREE.replacen('{', "{\"multiple\": true, ", 1)) else {
        panic!()
    };
    let choice = several.choose(&[2, 0]).unwrap();
    assert_eq!(choice.chosen, [0, 2]);
    assert_eq!(
        choice.text,
        "- Option 1 — Solid\n\n  ```html\n  <style>b{color:red}</style><b>Send</b>\n  ```\n- Option 3 — <Text>"
    );
    let Ok(page) = parse(r#"{"page": "a.html"}"#) else {
        panic!()
    };
    assert!(page.choose(&[0]).is_err());
}

/// SPEC-035 T13: choosing an option with a preview sends its HTML with it, in one fenced block
/// that no backticks in the HTML can end.
#[test]
fn a_chosen_preview_is_sent_as_its_html() {
    let Ok(block) = parse(THREE) else { panic!() };
    assert_eq!(
        block.choose(&[0]).unwrap().text,
        "Option 1 — Solid\n\n```html\n<style>b{color:red}</style><b>Send</b>\n```"
    );
    let Ok(ticks) = parse(
        r#"{"options": [{"title": "Code", "preview": "<code>````x</code>\n"}, {"title": "B"}]}"#,
    ) else {
        panic!()
    };
    let text = ticks.choose(&[0]).unwrap().text;
    assert_eq!(
        text,
        "Option 1 — Code\n\n`````html\n<code>````x</code>\n`````"
    );
    let html = render(&text, None);
    assert_eq!(html.matches("<pre").count(), 1, "{html}");
    assert!(html.contains("&lt;code&gt;````x&lt;/code&gt;"), "{html}");
}

/// SPEC-035 T13: in a design discussion a cards block with a preview carries the design context
/// its previews show in; a block without previews, and any block outside a design discussion,
/// does not.
#[test]
fn cards_with_previews_carry_the_design_context() {
    let design = "<html class=\"theme\"><head><style>:root{--accent:#0a84ff}</style></head><body></body></html>";
    let map = crate::design::source_map::SourceMap::parse(design).unwrap();
    let context = OptionPreviewContext::compose(&map, 120, 40, |_| Ok(None)).unwrap();
    let attribute = format!("data-ps-option-context=\"{}\"", context.encoded());
    let shown = render_in(&cards(THREE), None, Some(&context));
    assert!(
        shown.contains(&format!(
            "<div class=\"peer-options\" data-ps-options=\"single\" {attribute}>"
        )),
        "{shown}"
    );
    assert!(!render(&cards(THREE), None).contains("data-ps-option-context"));
    let plain = render_in(
        &cards(r#"{"options": [{"title": "A"}, {"title": "B"}]}"#),
        None,
        Some(&context),
    );
    assert!(!plain.contains("data-ps-option-context"), "{plain}");
}

#[test]
fn the_first_block_outside_quotes_is_the_one_chosen_from() {
    let body = format!("> ```peer-spec-options\n> {{}}\n> ```\n\n{}", cards(THREE));
    assert!(matches!(
        first_in(&body),
        Some(Ok(OptionsBlock::Cards { .. }))
    ));
    assert!(first_in("No options.").is_none());
    assert!(matches!(
        first_in(&cards("{")),
        Some(Err(OptionsBlockError::Malformed(_)))
    ));
}
