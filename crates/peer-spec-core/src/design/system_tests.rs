//! The design system (SPEC-024 T7.1): components found from `customElements.define`, gallery
//! fragments matched, usage counted per screen across the specification's canvases, no design
//! system → no section, the setting persisting and refusing a specification without designs, and
//! the design system's tokens listed and written as its own changes.
use super::*;
use crate::design::canvas::{CanvasContent, CanvasNodeKind};
use crate::design::custom_properties::CustomPropertyKind;
use crate::{CatalogSnapshot, DesignEdit, ProjectTrust};
use std::path::PathBuf;

#[test]
fn components_are_found_from_define_calls() {
    let script = r#"
        class Button extends HTMLElement {}
        customElements.define("ps-button", Button);
        window.customElements.define( 'ps-card' , class extends HTMLElement {});
        customElements.define(`ps-badge`, Badge);
        customElements.define("ps-button", Again);
        customElements.define(name, Dynamic);
        customElements.define("button", NoHyphen);
        customElements.define("Ps-Upper", Upper);
        customElements.define("font-face", Reserved);
        customElements.define("ps-a.b_c-1", Punctuated);
        customElements.get("ps-not-defined");
        customElements.define("ps-unterminated
    "#;
    assert_eq!(
        registered_components(script),
        ["ps-button", "ps-card", "ps-badge", "ps-a.b_c-1"]
    );
    assert!(registered_components("").is_empty());
    let many: String = (0..MAXIMUM_COMPONENTS + 5)
        .map(|index| format!("customElements.define(\"x-{index}\", C);\n"))
        .collect();
    assert_eq!(registered_components(&many).len(), MAXIMUM_COMPONENTS);
}

const SYSTEM_TOKENS: &str = ":root { --radius: 4px; --accent: #0a84ff; }\n";
const COMPONENTS: &str = "customElements.define('ps-button', B);\ncustomElements.define('ps-card', C);\ncustomElements.define('ps-badge', D);\n";
const GALLERY: &str = "<!doctype html><section id=\"ps-button\"><ps-button>Pay</ps-button></section>\n<section id=\"ps-card\"><ps-card></ps-card></section>\n";
/// Links the design system's tokens and components and uses two of its components.
const HOME: &str = "<!doctype html><link rel=\"stylesheet\" href=\"../../system/tokens.css\"><script src=\"../../system/components.js\"></script><ps-button>Go</ps-button><ps-card></ps-card><ps-button>Again</ps-button>";
/// Uses one component without linking the design system.
const OTHER: &str = "<!doctype html><ps-button>Other</ps-button><my-widget></my-widget>";
const APP_CANVAS: &str = r##"{"nodes":[
    {"id":"home","type":"file","file":"screens/home.html","x":0,"y":0,"width":393,"height":852},
    {"id":"empty","type":"file","file":"screens/home.html","subpath":"#empty","x":500,"y":0,"width":393,"height":852},
    {"id":"other","type":"file","file":"screens/other.html","x":1000,"y":0,"width":393,"height":852},
    {"id":"gallery","type":"file","file":"../system/gallery.html","subpath":"#ps-card","x":0,"y":1000,"width":393,"height":852}]}"##;
/// Places the same screens again and links nothing itself.
const FLOWS_CANVAS: &str = r##"{"nodes":[
    {"id":"a","type":"file","file":"screens/home.html","x":0,"y":0,"width":393,"height":852},
    {"id":"b","type":"file","file":"screens/other.html","x":500,"y":0,"width":393,"height":852}]}"##;

/// A project with `specs/checkout` (screens and canvases), `specs/system` (the design system's
/// files and a design) and `specs/notes` (no design).
struct Fixture {
    root: PathBuf,
    app: Workbench,
    project_id: String,
    checkout: String,
    system: String,
    notes: String,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-design-system-{}", uuid::Uuid::new_v4()));
        let project = root.join("project");
        for (path, contents) in [
            ("specs/checkout/README.md", "# Checkout\n"),
            ("specs/checkout/screens/home.html", HOME),
            ("specs/checkout/screens/other.html", OTHER),
            ("specs/checkout/app.canvas", APP_CANVAS),
            ("specs/checkout/flows.canvas", FLOWS_CANVAS),
            ("specs/checkout/broken.canvas", "{\"nodes\": ["),
            (
                "specs/checkout/plain.canvas",
                r#"{"nodes":[{"id":"o","type":"file","file":"screens/other.html","x":0,"y":0,"width":1,"height":1}]}"#,
            ),
            ("specs/system/README.md", "# System\n"),
            ("specs/system/tokens.css", SYSTEM_TOKENS),
            ("specs/system/components.js", COMPONENTS),
            ("specs/system/gallery.html", GALLERY),
            ("specs/notes/README.md", "# Notes\n"),
        ] {
            let path = project.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let added = app
            .add_project(project.to_str().unwrap(), "Shop", ProjectTrust::Trusted)
            .unwrap();
        let project_row = added
            .catalog
            .projects
            .iter()
            .find(|candidate| candidate.id == added.project_id)
            .unwrap();
        let id_of = |name: &str| {
            project_row
                .specifications
                .iter()
                .find(|specification| specification.path.ends_with(name))
                .unwrap()
                .id
                .clone()
        };
        Self {
            checkout: id_of("checkout"),
            system: id_of("system"),
            notes: id_of("notes"),
            project_id: added.project_id,
            app,
            root,
        }
    }

    fn choose(&self, specification_id: Option<&str>) -> Result<CatalogSnapshot, WorkbenchError> {
        self.app
            .set_design_system(&self.project_id, specification_id, &Cancellation::new())
    }

    fn canvas(&self, path: &str) -> crate::CanvasDocument {
        self.app
            .open_canvas(&self.checkout, path, &Cancellation::new())
            .unwrap()
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join("project").join(path)).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn screen(file: &str, state: Option<&str>) -> UsedScreen {
    UsedScreen {
        file: file.into(),
        state: state.map(str::to_owned),
    }
}

/// Without a design system no canvas has a Components section and the gallery is a path that
/// leaves the specification.
#[test]
fn no_design_system_shows_no_section() {
    let fixture = Fixture::new();
    let document = fixture.canvas("app.canvas");
    assert_eq!(document.components, None);
    assert_eq!(
        serde_json::to_value(&document).unwrap()["components"],
        serde_json::Value::Null
    );
    let CanvasContent::Arranged(layout) = document.content else {
        panic!("the canvas parses");
    };
    assert!(matches!(
        &layout.nodes[3].kind,
        CanvasNodeKind::Screen {
            resolution: ScreenResolution::NotFound,
            ..
        }
    ));
    assert_eq!(
        fixture
            .app
            .design_system(&fixture.project_id, &Cancellation::new())
            .unwrap(),
        None
    );
}

/// The setting persists across a restart, refuses a specification without designs and one of
/// no project, and is cleared by Stop using.
#[test]
fn the_setting_persists_and_refuses_a_specification_without_designs() {
    let mut fixture = Fixture::new();
    assert!(matches!(
        fixture.choose(Some(&fixture.notes)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        fixture.choose(Some("absent")),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let catalog = fixture.choose(Some(&fixture.system)).unwrap();
    let project = |catalog: &CatalogSnapshot| {
        catalog
            .projects
            .iter()
            .find(|project| project.id == fixture.project_id)
            .unwrap()
            .design_system
            .clone()
    };
    assert_eq!(project(&catalog), Some(fixture.system.clone()));
    fixture.app.close().unwrap();
    fixture.app = Workbench::new(fixture.root.join("state").to_str().unwrap()).unwrap();
    assert_eq!(
        project(&fixture.app.list_catalog().unwrap()),
        Some(fixture.system.clone())
    );
    assert_eq!(project(&fixture.choose(None).unwrap()), None);
}

/// The design system lists its components with their gallery fragments and its tokens.
#[test]
fn the_design_system_lists_components_gallery_fragments_and_tokens() {
    let fixture = Fixture::new();
    fixture.choose(Some(&fixture.system)).unwrap();
    let system = fixture
        .app
        .design_system(&fixture.project_id, &Cancellation::new())
        .unwrap()
        .unwrap();
    assert_eq!(system.specification_id, fixture.system);
    assert_eq!(system.title, "system");
    // The place of the gallery element holding `attribute`: its start tag's `<`.
    let offset_of = |attribute: &str| {
        let at = GALLERY.find(attribute).unwrap();
        u32::try_from(GALLERY[..at].rfind('<').unwrap()).unwrap()
    };
    assert_eq!(
        system.gallery_revision,
        Some(files::digest(GALLERY.as_bytes()))
    );
    assert_eq!(
        system.tokens_revision,
        Some(files::digest(SYSTEM_TOKENS.as_bytes()))
    );
    assert_eq!(
        system.components,
        [
            DesignComponent {
                tag: "ps-button".into(),
                gallery_fragment: Some("ps-button".into()),
                gallery_offset: Some(offset_of(&format!("id=\"ps-button\""))),
            },
            DesignComponent {
                tag: "ps-card".into(),
                gallery_fragment: Some("ps-card".into()),
                gallery_offset: Some(offset_of(&format!("id=\"ps-card\""))),
            },
            DesignComponent {
                tag: "ps-badge".into(),
                gallery_fragment: None,
                gallery_offset: None,
            },
        ]
    );
    let source = TokenSource::DesignSystem {
        specification_id: fixture.system.clone(),
        relative_path: "tokens.css".into(),
    };
    assert_eq!(
        system.tokens,
        [
            CustomProperty {
                name: "--radius".into(),
                value: "4px".into(),
                kind: CustomPropertyKind::Length,
                source: source.clone(),
            },
            CustomProperty {
                name: "--accent".into(),
                value: "#0a84ff".into(),
                kind: CustomPropertyKind::Colour,
                source,
            },
        ]
    );
}

/// A canvas whose screens link the design system shows the Components section, with each
/// component's screens counted once per design and state across the specification's canvases;
/// a canvas whose screens link nothing shows none; the gallery resolves as the design system's.
#[test]
fn usage_is_counted_per_screen_across_the_specifications_canvases() {
    let fixture = Fixture::new();
    fixture.choose(Some(&fixture.system)).unwrap();
    let document = fixture.canvas("app.canvas");
    let Some(CanvasComponents::Shown {
        design_system,
        usage,
    }) = document.components
    else {
        panic!(
            "the screens link the design system: {:?}",
            document.components
        );
    };
    assert_eq!(design_system.specification_id, fixture.system);
    assert_eq!(
        usage,
        [
            ComponentUsage {
                tag: "ps-button".into(),
                screens: vec![
                    screen("screens/home.html", None),
                    screen("screens/home.html", Some("empty")),
                    screen("screens/other.html", None),
                ],
            },
            ComponentUsage {
                tag: "ps-card".into(),
                screens: vec![
                    screen("screens/home.html", None),
                    screen("screens/home.html", Some("empty")),
                ],
            },
            ComponentUsage {
                tag: "ps-badge".into(),
                screens: vec![],
            },
        ]
    );
    let CanvasContent::Arranged(layout) = document.content else {
        panic!("the canvas parses");
    };
    let CanvasNodeKind::Screen {
        resolution, state, ..
    } = &layout.nodes[3].kind
    else {
        panic!("a screen");
    };
    assert_eq!(state.as_deref(), Some("ps-card"));
    let ScreenResolution::DesignSystemGallery {
        specification_id,
        relative_path,
        revision,
        dependencies_revision,
    } = resolution
    else {
        panic!("the gallery: {resolution:?}");
    };
    assert_eq!(
        (specification_id, relative_path.as_str(), revision),
        (
            &fixture.system,
            "gallery.html",
            &files::digest(GALLERY.as_bytes())
        )
    );
    assert_eq!(dependencies_revision.len(), 64);
    // Only other.html, which links nothing.
    assert_eq!(fixture.canvas("plain.canvas").components, None);
    // The flows canvas links the system through home.html.
    assert!(matches!(
        fixture.canvas("flows.canvas").components,
        Some(CanvasComponents::Shown { .. })
    ));
}

/// A design system whose specification is gone from disk is Unavailable on the canvas.
#[test]
fn an_unavailable_design_system_is_reported_on_the_canvas() {
    let fixture = Fixture::new();
    fixture.choose(Some(&fixture.system)).unwrap();
    std::fs::remove_file(fixture.root.join("project/specs/system/gallery.html")).unwrap();
    std::fs::write(
        fixture.root.join("project/specs/system/components.js"),
        b"\x00binary",
    )
    .unwrap();
    assert!(matches!(
        fixture.canvas("app.canvas").components,
        Some(CanvasComponents::Unavailable { .. })
    ));
}

/// The design system's tokens are listed as `DesignSystem` for a screen linking them and a Token
/// edit writes `tokens.css` as an own change of the design-system specification.
#[test]
fn design_system_tokens_are_listed_and_written_as_its_own_changes() {
    let fixture = Fixture::new();
    let revision = files::digest(HOME.as_bytes());
    let listed = |fixture: &Fixture| {
        fixture
            .app
            .design_custom_properties(&fixture.checkout, "screens/home.html", &revision)
            .unwrap()
    };
    assert!(matches!(
        listed(&fixture)[0].source,
        TokenSource::Outside { .. }
    ));
    fixture.choose(Some(&fixture.system)).unwrap();
    assert_eq!(
        listed(&fixture)[0].source,
        TokenSource::DesignSystem {
            specification_id: fixture.system.clone(),
            relative_path: "tokens.css".into(),
        }
    );
    fixture
        .app
        .apply_design_edit(
            &fixture.checkout,
            "screens/home.html",
            &revision,
            &DesignEdit::Token {
                name: "--radius".into(),
                value: "12px".into(),
            },
        )
        .unwrap();
    assert_eq!(
        fixture.read("specs/system/tokens.css"),
        ":root { --radius: 12px; --accent: #0a84ff; }\n"
    );
    let history = fixture
        .app
        .version_history(&fixture.system, "tokens.css")
        .unwrap();
    assert_eq!(history.entries.len(), 1);
    assert_eq!(fixture.read("specs/checkout/screens/home.html"), HOME);
}
