use super::*;

const PROBE_SRC: &str = "/0123456789abcdef0123456789abcdef/__peerspec/probe.js";

fn probe() -> ProbeScript {
    ProbeScript::new(PROBE_SRC).expect("valid probe source")
}

/// One line per element: `tag ns start-tag | full range | end | parent`.
fn outline(map: &SourceMap<'_>) -> Vec<String> {
    let source = map.source();
    map.elements()
        .iter()
        .map(|element| {
            let end = match element.end() {
                ElementEnd::Void => "void".to_owned(),
                ElementEnd::SelfClosing => "self-closing".to_owned(),
                ElementEnd::EndTag(range) => format!("end {}", &source[range.clone()]),
                ElementEnd::Unclosed => "unclosed".to_owned(),
            };
            let parent = element
                .parent()
                .and_then(|parent| map.element(parent))
                .map_or("-".to_owned(), |parent| parent.tag().to_owned());
            let namespace = match element.namespace() {
                Namespace::Html => "",
                Namespace::Svg => " svg",
                Namespace::MathMl => " math",
            };
            format!(
                "{}{namespace} {} | {} | {end} | {parent}",
                element.tag(),
                &source[element.start_tag()],
                &source[element.full_range()],
            )
        })
        .collect()
}

/// Removes what the served copy inserts: the probe markup once and every ` data-ps-at="<n>"`.
/// Independent of the implementation, so the round trip proves the insertions are all there is.
fn strip_served(served: &str) -> String {
    let without_probe = served
        .replacen(probe().markup(), "", 1)
        .replacen(FRAME_STYLE, "", 1);
    let marker = " data-ps-at=\"";
    let mut original = String::new();
    let mut rest = without_probe.as_str();
    while let Some(found) = rest.find(marker) {
        original.push_str(&rest[..found]);
        let after = &rest[found + marker.len()..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        assert!(digits > 0 && after.as_bytes().get(digits) == Some(&b'"'));
        rest = &after[digits + 1..];
    }
    original.push_str(rest);
    original
}

#[test]
fn edge_inputs_give_the_expected_elements() {
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "unclosed p ends where its parent ends",
            "<div><p>one<p>two</div>",
            &[
                "div <div> | <div><p>one<p>two</div> | end </div> | -",
                "p <p> | <p> | unclosed | div",
                "p <p> | <p> | unclosed | div",
            ],
        ),
        (
            "script text with </div> inside",
            "<div><script>if (a</div>) {}</script><span>x</span></div>",
            &[
                "div <div> | <div><script>if (a</div>) {}</script><span>x</span></div> | end </div> | -",
                "script <script> | <script>if (a</div>) {}</script> | end </script> | div",
                "span <span> | <span>x</span> | end </span> | div",
            ],
        ),
        (
            "> inside quoted attribute values",
            "<a title=\"a > b\" data-x='c>d'>link</a>",
            &[
                "a <a title=\"a > b\" data-x='c>d'> | <a title=\"a > b\" data-x='c>d'>link</a> | end </a> | -",
            ],
        ),
        (
            "SVG CDATA hides markup; an HTML CDATA is a bogus comment",
            "<svg><![CDATA[ a > <g> ]]><g/></svg><div><![CDATA[ a > <b>x</b> ]]></div>",
            &[
                "svg svg <svg> | <svg><![CDATA[ a > <g> ]]><g/></svg> | end </svg> | -",
                "g svg <g/> | <g/> | self-closing | svg",
                "div <div> | <div><![CDATA[ a > <b>x</b> ]]></div> | end </div> | -",
                "b <b> | <b>x</b> | end </b> | div",
            ],
        ),
        (
            "byte-order mark",
            "\u{FEFF}<p>x</p>",
            &["p <p> | <p>x</p> | end </p> | -"],
        ),
        (
            "CRLF inside tags",
            "<div\r\nclass=a\r\n>\r\n<br\r\n/>\r\n</div\r\n>",
            &[
                "div <div\r\nclass=a\r\n> | <div\r\nclass=a\r\n>\r\n<br\r\n/>\r\n</div\r\n> | end </div\r\n> | -",
                "br <br\r\n/> | <br\r\n/> | void | div",
            ],
        ),
        (
            "no head; title is escapable raw text",
            "<!doctype html><title>a <b> c</title><p>y",
            &[
                "title <title> | <title>a <b> c</title> | end </title> | -",
                "p <p> | <p> | unclosed | -",
            ],
        ),
        (
            "comments, including abrupt and --!> endings",
            "<!-- <div> --><p>a</p><!--> <i>b</i><!---> <u>c</u><!-- x --!><s>d</s><!-- <q> --->",
            &[
                "p <p> | <p>a</p> | end </p> | -",
                "i <i> | <i>b</i> | end </i> | -",
                "u <u> | <u>c</u> | end </u> | -",
                "s <s> | <s>d</s> | end </s> | -",
            ],
        ),
        (
            "doctype and processing instruction end at the first >",
            "<!DOCTYPE html PUBLIC \"a>b\"><?xml x?><p>z</p>",
            &["p <p> | <p>z</p> | end </p> | -"],
        ),
        (
            "void elements and a stray end tag",
            "<p>a<br>b<img src=x><input/></br></p>",
            &[
                "p <p> | <p>a<br>b<img src=x><input/></br></p> | end </p> | -",
                "br <br> | <br> | void | p",
                "img <img src=x> | <img src=x> | void | p",
                "input <input/> | <input/> | void | p",
            ],
        ),
        (
            "uppercase tags",
            "<DIV CLASS=\"x\"><P>y</p></Div>",
            &[
                "div <DIV CLASS=\"x\"> | <DIV CLASS=\"x\"><P>y</p></Div> | end </Div> | -",
                "p <P> | <P>y</p> | end </p> | div",
            ],
        ),
        (
            "unquoted attribute values keep a trailing slash",
            "<a href=/x/ class=b>t</a>",
            &["a <a href=/x/ class=b> | <a href=/x/ class=b>t</a> | end </a> | -"],
        ),
        (
            "escaped script text with a nested script",
            "<script><!-- document.write(\"<script></script>\") --></script><p>z</p>",
            &[
                "script <script> | <script><!-- document.write(\"<script></script>\") --></script> | end </script> | -",
                "p <p> | <p>z</p> | end </p> | -",
            ],
        ),
        (
            "raw text elements",
            "<style>p > a { content: \"</p>\" }</style><textarea><b>x</b></textarea><noscript><i></noscript>",
            &[
                "style <style> | <style>p > a { content: \"</p>\" }</style> | end </style> | -",
                "textarea <textarea> | <textarea><b>x</b></textarea> | end </textarea> | -",
                "noscript <noscript> | <noscript><i></noscript> | end </noscript> | -",
            ],
        ),
        (
            "the source ends inside a tag",
            "<div><p class=\"x",
            &["div <div> | <div> | unclosed | -"],
        ),
        (
            "foreign self-closing and an HTML breakout that leaves the svg",
            "<svg><circle/><div><script><b></script></div><title><i>t</i></title></svg>",
            &[
                "svg svg <svg> | <svg> | unclosed | -",
                "circle svg <circle/> | <circle/> | self-closing | -",
                "div <div> | <div><script><b></script></div> | end </div> | -",
                "script <script> | <script><b></script> | end </script> | div",
                "title <title> | <title><i>t</i></title> | end </title> | -",
            ],
        ),
        (
            "a breakout pops foreign elements, so a later script is raw text",
            "<svg><p></p><script>if(a<b>c){}</script></svg>",
            &[
                "svg svg <svg> | <svg> | unclosed | -",
                "p <p> | <p></p> | end </p> | -",
                "script <script> | <script>if(a<b>c){}</script> | end </script> | -",
            ],
        ),
        (
            "a breakout stops at an integration point",
            "<svg><foreignObject><svg><g><p>x</p></foreignObject></svg>",
            &[
                "svg svg <svg> | <svg><foreignObject><svg><g><p>x</p></foreignObject></svg> | end </svg> | -",
                "foreignobject svg <foreignObject> | <foreignObject><svg><g><p>x</p></foreignObject> | end </foreignObject> | svg",
                "svg svg <svg> | <svg> | unclosed | foreignobject",
                "g svg <g> | <g> | unclosed | foreignobject",
                "p <p> | <p>x</p> | end </p> | foreignobject",
            ],
        ),
        (
            "HTML ignores /> on non-void elements",
            "<div/><p>x</p>",
            &[
                "div <div/> | <div/> | unclosed | -",
                "p <p> | <p>x</p> | end </p> | -",
            ],
        ),
        (
            "plaintext swallows the rest",
            "<plaintext><b>x</b></plaintext>",
            &["plaintext <plaintext> | <plaintext> | unclosed | -"],
        ),
        (
            "MathML text integration point holds HTML raw text",
            "<math><mi><style>a<b</style></mi></math>",
            &[
                "math math <math> | <math><mi><style>a<b</style></mi></math> | end </math> | -",
                "mi math <mi> | <mi><style>a<b</style></mi> | end </mi> | math",
                "style <style> | <style>a<b</style> | end </style> | mi",
            ],
        ),
        (
            "text-only less-than signs and empty end tags",
            "a < b <3 </> </ 1><p>x</p></",
            &["p <p> | <p>x</p> | end </p> | -"],
        ),
    ];
    for (name, source, expected) in cases {
        let map = SourceMap::parse(source).expect("parse");
        assert_eq!(outline(&map), *expected, "{name}");
        let served = map.served_copy(Some(&probe()));
        assert_eq!(strip_served(&served), *source, "{name}: round trip");
        for element in map.elements() {
            assert!(
                served.contains(&format!(
                    "{SERVED_OFFSET_ATTRIBUTE}=\"{}\"",
                    element.offset()
                )),
                "{name}: {} carries its offset",
                element.tag()
            );
            let children = element.children();
            assert!(
                children.windows(2).all(|pair| pair[0] < pair[1]),
                "{name}: order"
            );
            for child in children.iter().filter_map(|child| map.element(*child)) {
                let (outer, inner) = (element.full_range(), child.full_range());
                assert!(
                    outer.start <= inner.start && inner.end <= outer.end,
                    "{name}: nesting"
                );
            }
        }
    }
}

#[test]
fn element_at_accepts_only_start_tag_offsets() {
    let source = "<div id=\"a\"><!-- <p> --><span>x</span></div>";
    let map = SourceMap::parse(source).expect("parse");
    let span = source.find("<span>").expect("span");
    assert_eq!(map.element_at(0).map(SourceElement::tag), Some("div"));
    assert_eq!(map.element_at(span).map(SourceElement::tag), Some("span"));
    let comment_tag = source.find("<p>").expect("p in comment");
    for refused in [
        1,
        5,
        comment_tag,
        span + 1,
        source.find("x<").expect("x"),
        source.len(),
    ] {
        assert!(map.element_at(refused).is_none(), "offset {refused}");
    }
}

#[test]
fn attributes_keep_source_values_and_the_first_duplicate() {
    let source = "<input ID=one class='a b' disabled data-x=\"1\" id=two value=>";
    let map = SourceMap::parse(source).expect("parse");
    let input = map.element_at(0).expect("input");
    assert_eq!(map.attribute_value(input, "id"), Some("one"));
    assert_eq!(map.attribute_value(input, "class"), Some("a b"));
    assert_eq!(map.attribute_value(input, "disabled"), Some(""));
    assert_eq!(map.attribute_value(input, "value"), Some(""));
    assert_eq!(map.attribute_value(input, "missing"), None);
    let names: Vec<_> = input
        .attributes()
        .iter()
        .map(SourceAttribute::name)
        .collect();
    assert_eq!(names, ["id", "class", "disabled", "data-x", "id", "value"]);
    let class = input.attribute("class").expect("class");
    assert_eq!(&source[class.name_range()], "class");
    let value = class.value().expect("value");
    assert_eq!(
        (&source[value.range()], value.quote()),
        ("a b", AttributeQuote::Single)
    );
    assert_eq!(
        input
            .attribute("data-x")
            .and_then(SourceAttribute::value)
            .map(AttributeValue::quote),
        Some(AttributeQuote::Double)
    );
    assert_eq!(
        input
            .attribute("id")
            .and_then(SourceAttribute::value)
            .map(AttributeValue::quote),
        Some(AttributeQuote::Unquoted)
    );
    assert!(
        input
            .attribute("disabled")
            .and_then(SourceAttribute::value)
            .is_none()
    );
}

#[test]
fn siblings_and_lines_follow_the_source() {
    let source = "<ul>\n  <li>a</li>\n  <li>\n    b\n  </li>\n</ul>\n<p>z</p>";
    let map = SourceMap::parse(source).expect("parse");
    let ul = map.element_at(0).expect("ul");
    let [first, second] = ul.children() else {
        panic!("two items: {:?}", ul.children());
    };
    let first = map.element(*first).expect("first");
    let second = map.element(*second).expect("second");
    assert_eq!(
        map.next_sibling(first).map(SourceElement::id),
        Some(second.id())
    );
    assert_eq!(
        map.previous_sibling(second).map(SourceElement::id),
        Some(first.id())
    );
    assert!(map.previous_sibling(first).is_none() && map.next_sibling(second).is_none());
    let p = map.next_sibling(ul).expect("root sibling");
    assert_eq!((p.tag(), map.roots().len()), ("p", 2));
    assert_eq!((map.lines(ul).first, map.lines(ul).last), (1, 6));
    assert_eq!((map.lines(second).first, map.lines(second).last), (3, 5));
    assert_eq!(first.id().index() + 1, second.id().index());
}

#[test]
fn served_copy_marks_every_start_tag_and_puts_the_probe_first_in_head() {
    let source = "<!doctype html>\n<html lang=en><head><meta charset=utf-8></head><body><p data-ps-at=\"9\">x</p></body></html>";
    let map = SourceMap::parse(source).expect("parse");
    let at = |tag: &str| source.find(tag).expect("tag");
    let expected = format!(
        "<!doctype html>\n<html data-ps-at=\"{}\" lang=en><head data-ps-at=\"{}\">{}<meta data-ps-at=\"{}\" charset=utf-8></head><body data-ps-at=\"{}\"><p data-ps-at=\"{}\" data-ps-at=\"9\">x</p></body></html>",
        at("<html"),
        at("<head"),
        format!("{}{FRAME_STYLE}", probe().markup()),
        at("<meta"),
        at("<body"),
        at("<p "),
    );
    assert_eq!(map.served_copy(Some(&probe())), expected);
    assert_eq!(map.probe_offset(), source.find("<meta").expect("meta"));
    // Without scripts (an untrusted project) no probe is inserted; the frame style still is, and
    // it is in the served copy only.
    let without_scripts = map.served_copy(None);
    assert!(!without_scripts.contains("<script"));
    assert!(without_scripts.contains(FRAME_STYLE));
    assert!(!source.contains("scrollbar"));
}

#[test]
fn declared_viewport_width_reads_a_plain_pixel_width() {
    let cases: &[(&str, &str, Option<u32>)] = &[
        (
            "pixels",
            r#"<meta name="viewport" content="width=393">"#,
            Some(393),
        ),
        (
            "with scale",
            r#"<meta name=viewport content="width=393, initial-scale=1">"#,
            Some(393),
        ),
        (
            "device width",
            r#"<meta name="viewport" content="width=device-width, initial-scale=1">"#,
            None,
        ),
        ("none", "<p>x</p>", None),
        (
            "other meta",
            r#"<meta name="description" content="width=393">"#,
            None,
        ),
        ("no content", r#"<meta name="viewport">"#, None),
        (
            "spaces and case",
            r#"<META NAME="Viewport" CONTENT=" Width = 600 ; initial-scale=1">"#,
            Some(600),
        ),
        (
            "malformed",
            r#"<meta name="viewport" content="width=39x3">"#,
            None,
        ),
        (
            "empty value",
            r#"<meta name="viewport" content="width=">"#,
            None,
        ),
        (
            "decimal",
            r#"<meta name="viewport" content="width=393.5">"#,
            None,
        ),
        (
            "too large",
            r#"<meta name="viewport" content="width=99999999999">"#,
            None,
        ),
        (
            "last meta wins",
            r#"<meta name="viewport" content="width=393"><meta name="viewport" content="width=600">"#,
            Some(600),
        ),
        (
            "last meta may be device width",
            r#"<meta name="viewport" content="width=393"><meta name="viewport" content="width=device-width">"#,
            None,
        ),
        (
            "last width wins",
            r#"<meta name="viewport" content="width=393, width=420">"#,
            Some(420),
        ),
    ];
    for (name, source, expected) in cases {
        let map = SourceMap::parse(source).expect("parse");
        assert_eq!(map.declared_viewport_width(), *expected, "{name}");
    }
}

#[test]
fn probe_goes_before_the_first_element_or_at_the_end() {
    let cases = [
        (
            "\u{FEFF}<!doctype html><p>x</p>",
            "\u{FEFF}<!doctype html>".len(),
        ),
        ("<html><body><head></head></body></html>", 0),
        ("<p>a</p><head></head>", 0),
        ("<html>\n<head>", "<html>\n<head>".len()),
        ("<!-- only text -->", "<!-- only text -->".len()),
        ("", 0),
    ];
    for (source, offset) in cases {
        let map = SourceMap::parse(source).expect("parse");
        assert_eq!(map.probe_offset(), offset, "{source:?}");
        let served = map.served_copy(Some(&probe()));
        assert_eq!(strip_served(&served), source);
        let at = served.find(probe().markup()).expect("probe inserted");
        assert_eq!(strip_served(&served[..at]), source[..offset], "{source:?}");
    }
}

#[test]
fn probe_sources_must_be_plain_paths() {
    assert_eq!(
        probe().markup(),
        format!("<script src=\"{PROBE_SRC}\"></script>")
    );
    for invalid in [
        "",
        "probe.js",
        "/a\"b",
        "/a b",
        "/a<b>",
        "//x?y=1",
        &format!("/{}", "a".repeat(512)),
    ] {
        assert_eq!(
            ProbeScript::new(invalid),
            Err(SourceMapError::InvalidProbeSource),
            "{invalid:?}"
        );
    }
}

#[test]
fn designs_over_the_text_limit_are_refused() {
    let large = "a".repeat(TEXT_LIMIT as usize + 1);
    assert_eq!(
        SourceMap::parse(&large).map(|map| map.elements().len()),
        Err(SourceMapError::TooLarge {
            bytes: large.len(),
            limit: TEXT_LIMIT
        })
    );
}

#[test]
fn served_copy_leaves_a_script_after_a_foreign_breakout_untouched() {
    let source = "<svg><p></p><script>if(a<b>c){}</script></svg>";
    let map = SourceMap::parse(source).expect("parses");
    assert!(map.elements().iter().all(|element| element.tag() != "b"));
    let served = map.served_copy(None);
    assert!(served.contains("<script data-ps-at=\"12\">if(a<b>c){}</script>"));
}

#[test]
fn deeply_nested_unclosed_elements_and_stray_end_tags_parse_in_linear_time() {
    let limit = TEXT_LIMIT as usize;
    let nested = "<b>".repeat(limit / 3);
    let started = std::time::Instant::now();
    let map = SourceMap::parse(&nested).expect("parses");
    assert_eq!(map.roots().len(), limit / 3);
    assert!(
        map.elements()
            .iter()
            .all(|element| element.parent().is_none())
    );

    let paragraphs = 350_000;
    let mixed = format!("{}{}", "<p>".repeat(paragraphs), "</x>".repeat(250_000));
    let map = SourceMap::parse(&mixed).expect("parses");
    assert_eq!(map.roots().len(), paragraphs);
    // Debug builds are slow; quadratic work would take minutes, not seconds.
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
}

/// The start tags `changed_elements` reports for `before` → `after`, per side.
fn changed_tags(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let before_map = SourceMap::parse(before).expect("parses");
    let after_map = SourceMap::parse(after).expect("parses");
    let changed = changed_elements(&before_map, &after_map);
    let tags = |map: &SourceMap<'_>, offsets: &[u32]| {
        offsets
            .iter()
            .map(|offset| {
                let element = map.element_at(*offset as usize).expect("a start tag");
                map.source()[element.start_tag()].to_owned()
            })
            .collect::<Vec<_>>()
    };
    (
        tags(&before_map, &changed.before),
        tags(&after_map, &changed.after),
    )
}

const LIST: &str = "<ul id=\"items\">\n  <li id=\"a\">A</li>\n  <li id=\"b\">B</li>\n</ul>\n";

#[test]
fn an_edit_inside_an_element_outlines_that_element_on_both_sides() {
    let (before, after) = changed_tags(LIST, &LIST.replace(">B<", ">Bee<"));
    assert_eq!(before, ["<li id=\"b\">"]);
    assert_eq!(after, ["<li id=\"b\">"]);
}

#[test]
fn an_attribute_change_outlines_its_element_and_not_its_children() {
    let (before, after) = changed_tags(
        LIST,
        &LIST.replace("id=\"items\"", "id=\"items\" class=\"x\""),
    );
    assert_eq!(before, ["<ul id=\"items\">"]);
    assert_eq!(after, ["<ul id=\"items\" class=\"x\">"]);
}

#[test]
fn an_inserted_sibling_is_outlined_after_and_nothing_before() {
    let inserted = LIST.replace(
        "  <li id=\"b\">B</li>\n",
        "  <li id=\"b\">B</li>\n  <li id=\"c\">\n    <b>C</b>\n  </li>\n",
    );
    let (before, after) = changed_tags(LIST, &inserted);
    assert!(before.is_empty(), "{before:?}");
    // The inserted subtree is outlined once, at its top.
    assert_eq!(after, ["<li id=\"c\">"]);
}

#[test]
fn a_removed_element_is_outlined_before_and_nothing_after() {
    let (before, after) = changed_tags(LIST, &LIST.replace("  <li id=\"a\">A</li>\n", ""));
    assert_eq!(before, ["<li id=\"a\">"]);
    assert!(after.is_empty(), "{after:?}");
}

#[test]
fn an_added_design_outlines_its_top_level_elements_and_equal_text_none() {
    let (before, after) = changed_tags("", LIST);
    assert!(before.is_empty());
    assert_eq!(after, ["<ul id=\"items\">"]);
    let (before, after) = changed_tags(LIST, LIST);
    assert!(before.is_empty() && after.is_empty());
}

#[test]
fn changed_elements_are_capped_per_side() {
    let before: String = (0..300).map(|index| format!("<p>{index}</p>\n")).collect();
    let after = before.replace("</p>", "!</p>");
    let before_map = SourceMap::parse(&before).expect("parses");
    let after_map = SourceMap::parse(&after).expect("parses");
    let changed = changed_elements(&before_map, &after_map);
    assert_eq!(changed.before.len(), MAXIMUM_CHANGED_ELEMENTS);
    assert_eq!(changed.after.len(), MAXIMUM_CHANGED_ELEMENTS);
    assert!(changed.after.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn changed_elements_follow_the_comparisons_line_endings() {
    // A lone `\r` ends a line for the comparison; the middle line changes.
    let lone_cr = SourceMap::parse("<p>a</p>\r<p id=b>b</p>\r<p>c</p>").expect("parses");
    let changed = SourceMap::parse("<p>a</p>\r<p id=b>bee</p>\r<p>c</p>").expect("parses");
    let offsets = changed_elements(&lone_cr, &changed);
    assert_eq!(offsets.before, [9]);
    assert_eq!(offsets.after, [9]);

    // Mixed endings: only the element on the changed line is outlined.
    let mixed = "<p id=a>a</p>\r\n<p id=b>b</p>\r<p id=c>c</p>\n<p id=d>d</p>";
    let (before, after) = changed_tags(mixed, &mixed.replace(">c<", ">see<"));
    assert_eq!(before, ["<p id=c>"]);
    assert_eq!(after, ["<p id=c>"]);

    // CRLF throughout.
    let crlf = LIST.replace('\n', "\r\n");
    let (before, after) = changed_tags(&crlf, &crlf.replace(">B<", ">Bee<"));
    assert_eq!(before, ["<li id=\"b\">"]);
    assert_eq!(after, ["<li id=\"b\">"]);
}

#[test]
fn many_changed_regions_outline_each_innermost_element() {
    let before: String = (0..50)
        .map(|index| format!("<section>\n<p>{index}</p>\n<p>keep</p>\n</section>\n"))
        .collect();
    let after = before.replace("<p>1", "<p>x1");
    let (before_tags, after_tags) = changed_tags(&before, &after);
    // `<p>1` and `<p>10` to `<p>19`: eleven paragraphs, never their sections.
    assert_eq!(before_tags.len(), 11);
    assert!(before_tags.iter().all(|tag| tag == "<p>"));
    assert_eq!(after_tags.len(), 11);
}

#[test]
fn served_copy_omitting_skips_ranges_across_insertions() {
    let source = "<div><p>a</p><p>b</p><p>c</p><p>d</p></div>";
    let map = SourceMap::parse(source).expect("parses");
    let second = source.find("<p>b").expect("b");
    let fourth = source.find("<p>d").expect("d");
    // One range inside the first paragraph's text and one holding two paragraphs.
    let omitted = [8..9, second..fourth];
    let served = map.served_copy_omitting(None, &omitted);
    assert_eq!(
        served,
        format!(
            "{FRAME_STYLE}<div data-ps-at=\"0\"><p data-ps-at=\"5\"></p><p data-ps-at=\"{fourth}\">d</p></div>"
        )
    );
}

#[test]
fn only_plain_text_content_holds_only_text() {
    let source = "<p id=a>Plain &amp; simple</p><p id=b>a<!-- note -->b</p><p id=c>a<?pi?>b</p>\
                  <p id=d>a<!x>b</p><p id=e>a</b>b</p><p id=f>a < b</p>";
    let map = SourceMap::parse(source).expect("parses");
    let text_only = |id: &str| {
        let element = map
            .elements()
            .iter()
            .find(|element| map.attribute_value(element, "id") == Some(id))
            .expect("element");
        map.holds_only_text(element)
    };
    assert!(text_only("a"));
    assert!(!text_only("b"), "a comment");
    assert!(!text_only("c"), "a processing instruction");
    assert!(!text_only("d"), "a bogus comment");
    assert!(!text_only("e"), "a stray end tag");
    assert!(text_only("f"));
}

#[test]
fn annotation_xml_with_an_html_encoding_is_an_integration_point() {
    let map = SourceMap::parse(
        "<math><annotation-xml encoding=\"Text/HTML\"><div>x</div></annotation-xml>\
         <annotation-xml encoding=\"application/xhtml+xml\"><p>y</p></annotation-xml>\
         <annotation-xml><mi>z</mi></annotation-xml></math>",
    )
    .expect("parses");
    assert_eq!(
        outline(&map),
        [
            "math math <math> | <math><annotation-xml encoding=\"Text/HTML\"><div>x</div></annotation-xml><annotation-xml encoding=\"application/xhtml+xml\"><p>y</p></annotation-xml><annotation-xml><mi>z</mi></annotation-xml></math> | end </math> | -",
            "annotation-xml math <annotation-xml encoding=\"Text/HTML\"> | <annotation-xml encoding=\"Text/HTML\"><div>x</div></annotation-xml> | end </annotation-xml> | math",
            "div <div> | <div>x</div> | end </div> | annotation-xml",
            "annotation-xml math <annotation-xml encoding=\"application/xhtml+xml\"> | <annotation-xml encoding=\"application/xhtml+xml\"><p>y</p></annotation-xml> | end </annotation-xml> | math",
            "p <p> | <p>y</p> | end </p> | annotation-xml",
            "annotation-xml math <annotation-xml> | <annotation-xml><mi>z</mi></annotation-xml> | end </annotation-xml> | math",
            "mi math <mi> | <mi>z</mi> | end </mi> | annotation-xml",
        ]
    );
}
