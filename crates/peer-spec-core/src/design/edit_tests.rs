//! Direct edits (SPEC-024 T3.2): each edit changes only its bytes, `style` attributes added and
//! merged in every quoting, text escaping, refusals (REQ-180.7) and tokens in the design, a
//! specification stylesheet, the design system and outside.
use super::*;
use crate::ProjectTrust;
use crate::design::custom_properties::{CustomProperty, CustomPropertyKind};
use crate::files;
use std::path::PathBuf;

const DESIGN_PATH: &str = "designs/checkout.html";
const DESIGN: &str = "<!doctype html>
<html>
<head>
  <title>Checkout</title>
  <link rel=\"stylesheet\" href=\"theme.css\">
  <link rel=\"stylesheet\" href=\"../../system/tokens.css\">
  <link rel=\"stylesheet\" href=\"../../../brand/brand.css\">
  <link rel=\"stylesheet\" href=\"https://fonts.googleapis.com/css2?family=Inter\">
  <style>
    :root { --accent: #0a84ff; --space: 8px; }
    html { --accent: red; }
  </style>
</head>
<body>
  <h1 class=\"title\">
    Pay &amp; go
  </h1>
  <p id=\"lead\" style='color: red'>Hello</p>
  <p id=\"note\" style=\"margin: 0;\">Note</p>
  <button style=color:blue>Pay €128.40</button>
  <ul>
    <li>One</li>
  </ul>
  <span>a</span><b>bold</b>
  <script>let x = 1;</script>
  <textarea>t</textarea>
  <div>Holds <em>markup</em></div>
  <section><p>Unclosed
  </section>
</body>
</html>
";
const THEME: &str = ":root {\n  --surface: white;\n}\n";
const SYSTEM_TOKENS: &str = ":root { --radius: 4px; }\n";
const BRAND: &str = ":root { --brand: tomato; }\n";

/// A project with the specifications `specs/checkout` (the design and `designs/theme.css`) and
/// `specs/system` (`tokens.css`), and the project stylesheet `brand/brand.css`.
struct Fixture {
    root: PathBuf,
    project: PathBuf,
    app: Workbench,
    project_id: String,
    specification_id: String,
    system_id: String,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-design-edit-{}", uuid::Uuid::new_v4()));
        let project = root.join("project");
        for (path, contents) in [
            ("specs/checkout/README.md", "# Checkout\n"),
            ("specs/checkout/designs/checkout.html", DESIGN),
            ("specs/checkout/designs/theme.css", THEME),
            ("specs/system/README.md", "# System\n"),
            ("specs/system/tokens.css", SYSTEM_TOKENS),
            ("brand/brand.css", BRAND),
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
        let id_of = |name: &str| {
            specifications
                .iter()
                .find(|specification| specification.path.ends_with(name))
                .unwrap()
                .id
                .clone()
        };
        let specification_id = id_of("checkout");
        let system_id = id_of("system");
        Self {
            root,
            project,
            app,
            project_id: added.project_id,
            specification_id,
            system_id,
        }
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.project.join(path)).unwrap()
    }

    fn design(&self) -> String {
        self.read("specs/checkout/designs/checkout.html")
    }

    fn edit(&self, edit: DesignEdit) -> Result<OwnChangeReceipt, WorkbenchError> {
        self.edit_with_system(edit, None)
    }

    fn edit_with_system(
        &self,
        edit: DesignEdit,
        design_system: Option<&str>,
    ) -> Result<OwnChangeReceipt, WorkbenchError> {
        apply_design_edit(
            &self.app.core,
            &self.specification_id,
            DESIGN_PATH,
            &files::digest(self.design().as_bytes()),
            &edit,
            design_system,
        )
    }

    fn summary(&self, specification_id: &str, path: &str) -> String {
        let history = self.app.version_history(specification_id, path).unwrap();
        history.entries.last().unwrap().summary.clone()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The element whose start tag begins with `start` in [`DESIGN`].
fn at(start: &str) -> DesignEditElement {
    element_in(DESIGN, start)
}

/// The element whose start tag begins with `start` in `text`.
fn element_in(text: &str, start: &str) -> DesignEditElement {
    DesignEditElement {
        offset: text.find(start).unwrap() as u64,
        stand_in: None,
    }
}

fn style(element: DesignEditElement, property: StyleProperty, value: &str) -> DesignEdit {
    DesignEdit::Style {
        elements: vec![element],
        property,
        value: value.into(),
    }
}

/// [`DESIGN`] with `old` (which occurs once) replaced by `new`: every other byte is the same.
fn replaced(old: &str, new: &str) -> String {
    assert_eq!(DESIGN.matches(old).count(), 1, "{old}");
    DESIGN.replacen(old, new, 1)
}

fn refusal(result: Result<OwnChangeReceipt, WorkbenchError>) -> OwnChangeRefusal {
    match result {
        Err(WorkbenchError::OwnChangeRefused { refusal, .. }) => refusal,
        other => panic!("not an own change refusal: {other:?}"),
    }
}

fn invalid(result: Result<OwnChangeReceipt, WorkbenchError>) {
    assert!(
        matches!(result, Err(WorkbenchError::InvalidInput(_))),
        "{result:?}"
    );
}

#[test]
fn text_is_escaped_and_written_between_the_kept_whitespace() {
    let fixture = Fixture::new();
    let receipt = fixture
        .edit(DesignEdit::Text {
            element: at("<h1"),
            text: "Fish & <chips>\u{a0}now".into(),
        })
        .unwrap();
    let expected = replaced("Pay &amp; go", "Fish &amp; &lt;chips&gt;&nbsp;now");
    assert_eq!(fixture.design(), expected);
    assert_eq!(receipt.revision, files::digest(expected.as_bytes()));
    assert_eq!(
        fixture.summary(&fixture.specification_id, DESIGN_PATH),
        "Text “Pay &amp; go” → “Fish & <chips> now”"
    );
}

#[test]
fn text_is_refused_where_the_element_holds_more_than_text() {
    let fixture = Fixture::new();
    for start in [
        "<title",
        "<style",
        "<script",
        "<textarea",
        "<div>",
        "<ul",
        "<link",
    ] {
        assert_eq!(
            refusal(fixture.edit(DesignEdit::Text {
                element: at(start),
                text: "x".into(),
            })),
            OwnChangeRefusal::HoldsMoreThanText,
            "{start}"
        );
    }
    assert_eq!(fixture.design(), DESIGN);
}

#[test]
fn a_style_attribute_is_added_when_missing() {
    let fixture = Fixture::new();
    fixture
        .edit(style(
            at("<h1"),
            StyleProperty::BackgroundColor,
            "var(--accent)",
        ))
        .unwrap();
    assert_eq!(
        fixture.design(),
        replaced(
            "<h1 class=\"title\">",
            "<h1 style=\"background-color: var(--accent)\" class=\"title\">"
        )
    );
    assert_eq!(
        fixture.summary(&fixture.specification_id, DESIGN_PATH),
        "background-color → --accent"
    );
}

#[test]
fn a_style_declaration_is_replaced_or_appended_in_every_quoting() {
    let fixture = Fixture::new();
    // Single-quoted: replaced; a family with spaces keeps the other quote.
    fixture
        .edit(style(at("<p id=\"lead\""), StyleProperty::Color, "blue"))
        .unwrap();
    let mut expected = replaced("style='color: red'", "style='color: blue'");
    assert_eq!(fixture.design(), expected);
    fixture
        .edit(style(
            element_in(&fixture.design(), "<p id=\"lead\""),
            StyleProperty::FontFamily,
            "'Inter Tight', sans-serif",
        ))
        .unwrap();
    expected = expected.replacen(
        "style='color: blue'",
        "style='color: blue; font-family: \"Inter Tight\", sans-serif'",
        1,
    );
    assert_eq!(fixture.design(), expected);
    // Double-quoted after a trailing `;`: appended, the family in single quotes.
    fixture
        .edit(style(
            element_in(&fixture.design(), "<p id=\"note\""),
            StyleProperty::FontFamily,
            "\"Inter Tight\"",
        ))
        .unwrap();
    expected = expected.replacen(
        "style=\"margin: 0;\"",
        "style=\"margin: 0; font-family: 'Inter Tight'\"",
        1,
    );
    assert_eq!(fixture.design(), expected);
    // Unquoted: rewritten double-quoted.
    fixture
        .edit(style(
            element_in(&fixture.design(), "<button"),
            StyleProperty::Padding,
            "4px 8px",
        ))
        .unwrap();
    expected = expected.replacen(
        "style=color:blue",
        "style=\"color:blue; padding: 4px 8px\"",
        1,
    );
    assert_eq!(fixture.design(), expected);
}

#[test]
fn one_style_edit_sets_every_selected_element() {
    let fixture = Fixture::new();
    fixture
        .edit(DesignEdit::Style {
            elements: vec![at("<span"), at("<b>")],
            property: StyleProperty::FontWeight,
            value: "600".into(),
        })
        .unwrap();
    assert_eq!(
        fixture.design(),
        replaced(
            "<span>a</span><b>bold</b>",
            "<span style=\"font-weight: 600\">a</span><b style=\"font-weight: 600\">bold</b>"
        )
    );
    assert_eq!(
        fixture.summary(&fixture.specification_id, DESIGN_PATH),
        "font-weight → 600 on 2 elements"
    );
    invalid(fixture.edit(DesignEdit::Style {
        elements: vec![at("<span"), at("<span")],
        property: StyleProperty::Gap,
        value: "1px".into(),
    }));
    invalid(fixture.edit(DesignEdit::Style {
        elements: Vec::new(),
        property: StyleProperty::Gap,
        value: "1px".into(),
    }));
}

#[test]
fn values_that_could_leave_their_declaration_are_refused() {
    let fixture = Fixture::new();
    let long = "a".repeat(MAXIMUM_VALUE_CHARS + 1);
    for value in [
        "red; color: blue",
        "red}",
        "{",
        "<b>",
        "a\\b",
        "/* x */ red",
        "\"Inter' Tight\"",
        "'Inter",
        "re\nd",
        "",
        "var(--missing)",
        "calc(var(--space) * 2)",
        long.as_str(),
    ] {
        invalid(fixture.edit(style(at("<h1"), StyleProperty::Color, value)));
    }
    invalid(fixture.edit(style(
        DesignEditElement {
            offset: DESIGN.find("<h1").unwrap() as u64 + 1,
            stand_in: None,
        },
        StyleProperty::Color,
        "red",
    )));
    assert_eq!(fixture.design(), DESIGN);
}

#[test]
fn remove_takes_a_line_of_its_own_or_only_its_range() {
    let fixture = Fixture::new();
    fixture
        .edit(DesignEdit::Remove {
            element: at("<li>"),
        })
        .unwrap();
    let mut expected = replaced("    <li>One</li>\n", "");
    assert_eq!(fixture.design(), expected);
    assert_eq!(
        fixture.summary(&fixture.specification_id, DESIGN_PATH),
        "Removed li “One”"
    );
    let span = expected.find("<span").unwrap() as u64;
    apply_design_edit(
        &fixture.app.core,
        &fixture.specification_id,
        DESIGN_PATH,
        &files::digest(expected.as_bytes()),
        &DesignEdit::Remove {
            element: DesignEditElement {
                offset: span,
                stand_in: None,
            },
        },
        None,
    )
    .unwrap();
    expected = expected.replacen("<span>a</span>", "", 1);
    assert_eq!(fixture.design(), expected);
}

#[test]
fn duplicate_copies_the_range_on_its_own_line_or_right_after_it() {
    let fixture = Fixture::new();
    fixture
        .edit(DesignEdit::Duplicate {
            element: at("<li>"),
        })
        .unwrap();
    let mut expected = replaced("<li>One</li>", "<li>One</li>\n    <li>One</li>");
    assert_eq!(fixture.design(), expected);
    assert_eq!(
        fixture.summary(&fixture.specification_id, DESIGN_PATH),
        "Duplicated li “One”"
    );
    let bold = expected.find("<b>").unwrap() as u64;
    apply_design_edit(
        &fixture.app.core,
        &fixture.specification_id,
        DESIGN_PATH,
        &files::digest(expected.as_bytes()),
        &DesignEdit::Duplicate {
            element: DesignEditElement {
                offset: bold,
                stand_in: None,
            },
        },
        None,
    )
    .unwrap();
    expected = expected.replacen("<b>bold</b>", "<b>bold</b><b>bold</b>", 1);
    assert_eq!(fixture.design(), expected);
    // An element without an end tag would leave its content behind.
    invalid(fixture.edit(DesignEdit::Duplicate {
        element: DesignEditElement {
            offset: fixture.design().find("<p>Unclosed").unwrap() as u64,
            stand_in: None,
        },
    }));
}

#[test]
fn line_edits_keep_crlf_line_breaks() {
    let source = "<ul>\r\n  <li>One</li>\r\n</ul>";
    let map = SourceMap::parse(source).unwrap();
    let item = map.element_at(source.find("<li").unwrap()).unwrap();
    assert_eq!(
        spliced(source, vec![duplicate_edit(&map, item).unwrap()]),
        "<ul>\r\n  <li>One</li>\r\n  <li>One</li>\r\n</ul>"
    );
    assert_eq!(
        spliced(source, vec![remove_edit(&map, item).unwrap()]),
        "<ul>\r\n</ul>"
    );
    let last = "<p>a</p>\r\n<p>b</p>";
    let map = SourceMap::parse(last).unwrap();
    let paragraph = map.element_at(last.find("<p>b").unwrap()).unwrap();
    assert_eq!(
        spliced(last, vec![remove_edit(&map, paragraph).unwrap()]),
        "<p>a</p>"
    );
}

#[test]
fn stand_ins_stale_revisions_and_guests_are_refused() {
    let fixture = Fixture::new();
    let stand_in = DesignEditElement {
        stand_in: Some(StandInReason::ScriptMade),
        ..at("<ul")
    };
    for edit in [
        DesignEdit::Text {
            element: stand_in.clone(),
            text: "x".into(),
        },
        style(stand_in.clone(), StyleProperty::Color, "red"),
        DesignEdit::Remove {
            element: stand_in.clone(),
        },
        DesignEdit::Duplicate { element: stand_in },
    ] {
        assert_eq!(refusal(fixture.edit(edit)), OwnChangeRefusal::StandIn);
    }
    assert_eq!(
        refusal(apply_design_edit(
            &fixture.app.core,
            &fixture.specification_id,
            DESIGN_PATH,
            &files::digest(b"an older revision"),
            &DesignEdit::Remove {
                element: at("<li>")
            },
            None,
        )),
        OwnChangeRefusal::DocumentChanged
    );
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
    assert_eq!(
        refusal(fixture.edit(DesignEdit::Remove {
            element: at("<li>")
        })),
        OwnChangeRefusal::NotForGuests
    );
    assert_eq!(fixture.design(), DESIGN);
}

#[test]
fn tokens_are_listed_with_their_kind_and_source() {
    let fixture = Fixture::new();
    let properties = fixture
        .app
        .design_custom_properties(
            &fixture.specification_id,
            DESIGN_PATH,
            &files::digest(DESIGN.as_bytes()),
        )
        .unwrap();
    let property = |name: &str, value: &str, kind, source| CustomProperty {
        name: name.into(),
        value: value.into(),
        kind,
        source,
    };
    assert_eq!(
        properties,
        [
            property(
                "--surface",
                "white",
                CustomPropertyKind::Colour,
                TokenSource::Specification {
                    relative_path: "designs/theme.css".into()
                }
            ),
            // Without a chosen design system its tokens are another specification's file.
            property(
                "--radius",
                "4px",
                CustomPropertyKind::Length,
                TokenSource::Outside {
                    project_path: "specs/system/tokens.css".into()
                }
            ),
            property(
                "--brand",
                "tomato",
                CustomPropertyKind::Colour,
                TokenSource::Outside {
                    project_path: "brand/brand.css".into()
                }
            ),
            // `:root` wins over the later `html` rule.
            property(
                "--accent",
                "#0a84ff",
                CustomPropertyKind::Colour,
                TokenSource::Design
            ),
            property(
                "--space",
                "8px",
                CustomPropertyKind::Length,
                TokenSource::Design
            ),
        ]
    );
    assert!(matches!(
        fixture.app.design_custom_properties(
            &fixture.specification_id,
            DESIGN_PATH,
            &files::digest(b"older")
        ),
        Err(WorkbenchError::Conflict(_))
    ));
}

#[test]
fn a_token_is_written_where_it_is_declared() {
    let fixture = Fixture::new();
    let token = |name: &str, value: &str| DesignEdit::Token {
        name: name.into(),
        value: value.into(),
    };
    // The design's inline style: the winning `:root` declaration.
    fixture.edit(token("--accent", "#ff2d55")).unwrap();
    let design = replaced("--accent: #0a84ff;", "--accent: #ff2d55;");
    assert_eq!(fixture.design(), design);
    assert_eq!(
        fixture.summary(&fixture.specification_id, DESIGN_PATH),
        "--accent → #ff2d55"
    );
    // A stylesheet inside the specification.
    fixture.edit(token("--surface", "var(--accent)")).unwrap();
    assert_eq!(
        fixture.read("specs/checkout/designs/theme.css"),
        ":root {\n  --surface: var(--accent);\n}\n"
    );
    assert_eq!(fixture.design(), design);
    // The design system's tokens: an own change of the design-system specification.
    fixture
        .edit_with_system(token("--radius", "12px"), Some(&fixture.system_id))
        .unwrap();
    assert_eq!(
        fixture.read("specs/system/tokens.css"),
        ":root { --radius: 12px; }\n"
    );
    assert_eq!(
        fixture.summary(&fixture.system_id, "tokens.css"),
        "--radius → 12px"
    );
    // Outside the specification and the design system.
    assert_eq!(
        refusal(fixture.edit(token("--radius", "2px"))),
        OwnChangeRefusal::TokenOutside
    );
    assert_eq!(
        refusal(fixture.edit_with_system(token("--brand", "red"), Some(&fixture.system_id))),
        OwnChangeRefusal::TokenOutside
    );
    assert_eq!(fixture.read("brand/brand.css"), BRAND);
    invalid(fixture.edit(token("--missing", "red")));
    invalid(fixture.edit(token("--accent", "red; color: blue")));
}
