//! The project's design system (SPEC-024 REQ-235.1, D42, D56, design §23).
//!
//! A project names at most one of its specifications as its design system (`projects.design_system`,
//! set by [`Workbench::set_design_system`] in `projects`). That specification's folder holds
//! [`TOKENS_FILE`] (custom properties on `:root`), [`COMPONENTS_FILE`] (custom elements registered
//! with `customElements.define`) and [`GALLERY_FILE`] (one state per component, fragment
//! `#‹component›`); screens of other specifications link them through relative project paths
//! (D18).
//!
//! This module reads the design system ([`read_design_system`], [`Workbench::design_system`]),
//! tells the token reader and direct edits which specification it is ([`chosen`]) and gives a
//! canvas its gallery screens and Components section ([`CanvasDesignSystem`]). It reads files only;
//! the setting is written by `projects`, and requests on the design system are discussions of its
//! specification like any other. Dependency direction: uses `files`, `source_map`,
//! `custom_properties`, `canvas` and the catalog; used by `canvas`, `custom_properties`, `edit` and
//! `projects`.

use super::canvas::{Canvas, ScreenResolution};
use super::custom_properties::{self, CustomProperty, LinkScope, TokenSource};
use super::source_map::{Namespace, SourceMap};
use crate::spec_path::SpecPath;
use crate::{
    Cancellation, CoreState, DocumentKind, Workbench, WorkbenchError, files, local_history,
};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::path::Path;

/// The design system's tokens stylesheet, at its specification's root.
pub(crate) const TOKENS_FILE: &str = "tokens.css";
/// The design system's components script, at its specification's root.
pub(crate) const COMPONENTS_FILE: &str = "components.js";
/// The design system's gallery design, at its specification's root.
pub(crate) const GALLERY_FILE: &str = "gallery.html";
/// Most components listed from one components script.
pub(crate) const MAXIMUM_COMPONENTS: usize = 200;
/// The call that registers a custom element, as the components scan finds it.
const DEFINE_CALL: &str = "customElements.define";
/// Names the HTML standard reserves although they are valid custom element names.
const RESERVED_NAMES: &[&str] = &[
    "annotation-xml",
    "color-profile",
    "font-face",
    "font-face-src",
    "font-face-uri",
    "font-face-format",
    "font-face-name",
    "missing-glyph",
];

/// The project's design system as read now: its specification, the revision of each of its
/// three files (`None` for one that is missing), its components and its tokens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignSystem {
    pub specification_id: String,
    pub title: String,
    pub tokens_revision: Option<String>,
    pub components_revision: Option<String>,
    /// Register a `Live` view of `gallery.html` in the design system's specification at this
    /// revision to show a component's gallery state.
    pub gallery_revision: Option<String>,
    /// In the order the components script registers them, at most 200.
    pub components: Vec<DesignComponent>,
    /// The custom properties of `tokens.css`, each from `TokenSource::DesignSystem`.
    pub tokens: Vec<CustomProperty>,
}

/// One shared component: a custom element the components script registers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignComponent {
    /// The custom element's name, which is also its gallery fragment.
    pub tag: String,
    /// The fragment (without `#`) of the gallery state showing the component; `None` when the
    /// gallery has no element with that `id`.
    pub gallery_fragment: Option<String>,
    /// The place (`data-ps-at`) of the gallery's element with that `id` in `gallery_revision`,
    /// which Edit component selects (REQ-235.3); `None` with no fragment.
    pub gallery_offset: Option<u32>,
}

/// The design system as a canvas shows it (REQ-235.2), present when the open canvas's screens
/// link its tokens stylesheet or components script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CanvasComponents {
    /// The Components section: one frame per component of `design_system` and a Tokens frame.
    Shown {
        design_system: DesignSystem,
        /// Per component, in the order of `design_system.components`.
        usage: Vec<ComponentUsage>,
    },
    /// The screens link a design system this device was not given: a guest's replica holds the
    /// shared specification's folder only (design §13, "Design system not shared").
    NotShared,
    /// The screens link the design system but it cannot be read now (its specification is not
    /// available, or a file of it could not be read).
    Unavailable { reason: String },
}

/// Which screens of the open specification's canvases use one component.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ComponentUsage {
    pub tag: String,
    /// Each screen once, by its design file and state, however many canvases place it: "used on
    /// ‹n› screens" is their count.
    pub screens: Vec<UsedScreen>,
}

/// A screen of a canvas: a design of the specification shown in a state.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UsedScreen {
    /// Relative to the specification folder, as the specification's inventory names it.
    pub file: String,
    pub state: Option<String>,
}

/// The design-system specification of `specification_id`'s project, when one is chosen; `None`
/// for a specification outside any project or on a guest's replica (whose project's setting is
/// the host's, not shared).
///
/// Errors: the catalog's when the specification is no longer registered; the read pool's.
pub(crate) fn chosen(
    core: &CoreState,
    specification_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    let catalog = core.catalog();
    let row = crate::specification(&catalog, specification_id)?;
    let Some(project_id) = row.project_id.as_deref() else {
        return Ok(None);
    };
    if local_history::is_guest_replica(&*core.reads()?, specification_id)? {
        return Ok(None);
    }
    Ok(crate::project(&catalog, project_id)?.design_system)
}

/// Refuses `specification_id` as a design system unless it holds at least one design (D67: "Use
/// as design system" appears only for a specification with designs) and is the project's own,
/// not a guest's replica.
///
/// Errors: `InvalidInput` without a design or for a replica; the specification's read errors.
pub(crate) fn require_holds_designs(
    core: &CoreState,
    specification_id: &str,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    if local_history::is_guest_replica(&*core.reads()?, specification_id)? {
        return Err(WorkbenchError::InvalidInput(
            "A shared specification cannot be this project's design system.".into(),
        ));
    }
    let root = core.specification_root(specification_id)?;
    let inventory = files::inventory_with_cancellation(&root, cancellation)?;
    if inventory
        .files
        .iter()
        .any(|file| matches!(files::kind(file.relative.as_str()), DocumentKind::Design))
    {
        Ok(())
    } else {
        Err(WorkbenchError::InvalidInput(
            "Only a specification with designs can be the design system.".into(),
        ))
    }
}

/// Reads the design system `specification_id`: its three files (a missing one is `None`), the
/// components its script registers with their gallery fragments, and its tokens.
///
/// Errors: the specification's errors (not registered, not available), `Cancelled`, and read
/// errors of its files other than a missing file.
pub(crate) fn read_design_system(
    core: &CoreState,
    specification_id: &str,
    cancellation: &Cancellation,
) -> Result<DesignSystem, WorkbenchError> {
    let title = crate::specification(&core.catalog(), specification_id)?.title;
    let root = core.specification_root(specification_id)?;
    let tokens = read_text(&root, TOKENS_FILE, cancellation)?;
    let script = read_text(&root, COMPONENTS_FILE, cancellation)?;
    let gallery = read_text(&root, GALLERY_FILE, cancellation)?;
    let ids = match &gallery {
        Some(gallery) => element_ids(&gallery.text)?,
        None => HashMap::new(),
    };
    let components = script
        .as_ref()
        .map(|script| registered_components(&script.text))
        .unwrap_or_default()
        .into_iter()
        .map(|tag| {
            let offset = ids.get(tag.as_str()).copied();
            DesignComponent {
                gallery_fragment: offset.map(|_| tag.clone()),
                gallery_offset: offset,
                tag,
            }
        })
        .collect();
    let token_source = TokenSource::DesignSystem {
        specification_id: specification_id.to_owned(),
        relative_path: TOKENS_FILE.to_owned(),
    };
    Ok(DesignSystem {
        specification_id: specification_id.to_owned(),
        title,
        tokens: tokens.as_ref().map_or_else(Vec::new, |tokens| {
            custom_properties::stylesheet_properties(&tokens.text, &token_source)
        }),
        tokens_revision: tokens.map(|file| file.revision),
        components_revision: script.map(|file| file.revision),
        gallery_revision: gallery.map(|file| file.revision),
        components,
    })
}

/// A text file of a specification and its revision.
struct TextFile {
    text: String,
    revision: String,
}

/// The file `name` at the root of the specification `root`, or `None` when it does not exist.
///
/// Errors: `InvalidEncoding` for bytes that are not UTF-8 text without null bytes, `Limit` above
/// the text limit, and the other read errors.
fn read_text(
    root: &File,
    name: &str,
    cancellation: &Cancellation,
) -> Result<Option<TextFile>, WorkbenchError> {
    let path = SpecPath::name(name)?;
    let bytes = match files::read_verified_with_cancellation(
        root,
        &path,
        files::TEXT_LIMIT,
        cancellation,
    ) {
        Ok(bytes) => bytes,
        Err(WorkbenchError::NotFound(_)) => return Ok(None),
        Err(error) => return Err(error),
    };
    if bytes.contains(&0) {
        return Err(WorkbenchError::InvalidEncoding(format!(
            "The design system's {name} is not text."
        )));
    }
    let revision = files::digest(&bytes);
    let text = String::from_utf8(bytes).map_err(|_| {
        WorkbenchError::InvalidEncoding(format!("The design system's {name} is not UTF-8 text."))
    })?;
    Ok(Some(TextFile { text, revision }))
}

/// The `id` values of the HTML elements of `gallery`, each with the place of the first element
/// carrying it.
fn element_ids(gallery: &str) -> Result<HashMap<&str, u32>, WorkbenchError> {
    let map =
        SourceMap::parse(gallery).map_err(|error| WorkbenchError::Limit(error.to_string()))?;
    let mut ids = HashMap::new();
    for element in map
        .elements()
        .iter()
        .filter(|element| element.namespace() == Namespace::Html)
    {
        let Some(id) = map
            .attribute_value(element, "id")
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        // The gallery is a design below the text limit, so its offsets fit in `u32`.
        let offset = u32::try_from(element.offset()).map_err(|_| {
            WorkbenchError::Limit("The design system's gallery is too large.".into())
        })?;
        ids.entry(id).or_insert(offset);
    }
    Ok(ids)
}

/// The custom element names `script` registers, found by a bounded text scan for
/// `customElements.define(` followed by a string literal (design §23): in order of first
/// registration, once each, at most [`MAXIMUM_COMPONENTS`]. A call whose first argument is not a
/// literal valid custom element name is skipped; comments are not told apart from code.
pub(crate) fn registered_components(script: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut rest = script;
    while let Some(at) = rest.find(DEFINE_CALL) {
        rest = &rest[at + DEFINE_CALL.len()..];
        let Some(arguments) = rest.trim_start().strip_prefix('(') else {
            continue;
        };
        let arguments = arguments.trim_start();
        let Some(quote) = arguments
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\'' | '`'))
        else {
            continue;
        };
        let literal = &arguments[1..];
        let Some(end) = literal.find(quote) else {
            break;
        };
        let name = &literal[..end];
        if is_custom_element_name(name) && !found.iter().any(|known| known == name) {
            found.push(name.to_owned());
            if found.len() == MAXIMUM_COMPONENTS {
                break;
            }
        }
    }
    found
}

/// Whether `name` is a valid custom element name in its ASCII form: a lowercase letter first, a
/// hyphen somewhere, then lowercase letters, digits, `-`, `.` and `_`, and not a reserved name.
pub(crate) fn is_custom_element_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.contains('-')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.' | '_'))
        && !RESERVED_NAMES.contains(&name)
}

/// Where the project's design system lies for the specification a canvas belongs to.
enum SystemScope {
    /// The specification is outside any project, or its project has no design system.
    None,
    /// The specification is a guest's replica: only its own folder is here.
    Guest,
    /// The chosen design system and the folders links are resolved in, below the project root.
    Chosen {
        specification_id: String,
        /// The design system's folder.
        system_folder: SpecPath,
        /// The canvas's specification's folder.
        specification_folder: SpecPath,
    },
    /// The setting names a specification the catalog no longer has in this project.
    Missing { reason: String },
}

/// What one design of the specification says about the design system: the custom elements it
/// writes and the files it links, resolved below the project root (or, without one, the
/// specification root; `None` for a reference that leaves it).
struct ScreenFacts {
    tags: BTreeSet<String>,
    links: Vec<Link>,
}

/// One stylesheet or script reference of a design.
struct Link {
    /// The referenced path, when it resolves inside the root it is read from.
    path: Option<SpecPath>,
    /// The reference's last name.
    file_name: String,
}

/// The design system as one canvas of a specification needs it: gallery screens (REQ-231.3) and
/// the Components section with usage (REQ-235.2). Built once per [`Workbench::open_canvas`];
/// holds no lock and reads files only.
pub(crate) struct CanvasDesignSystem {
    scope: SystemScope,
}

impl CanvasDesignSystem {
    /// The design system of `specification_id`'s project, as the canvas resolves links.
    ///
    /// Errors: the catalog's and the read pool's.
    pub(crate) fn open(core: &CoreState, specification_id: &str) -> Result<Self, WorkbenchError> {
        let catalog = core.catalog();
        let row = crate::specification(&catalog, specification_id)?;
        if local_history::is_guest_replica(&*core.reads()?, specification_id)? {
            return Ok(Self {
                scope: SystemScope::Guest,
            });
        }
        let Some(project_id) = row.project_id.as_deref() else {
            return Ok(Self {
                scope: SystemScope::None,
            });
        };
        let project = crate::project(&catalog, project_id)?;
        let Some(system_id) = project.design_system else {
            return Ok(Self {
                scope: SystemScope::None,
            });
        };
        let Some(system) = project
            .specifications
            .iter()
            .find(|candidate| candidate.id == system_id)
        else {
            return Ok(Self {
                scope: SystemScope::Missing {
                    reason: "The design system's specification is no longer in this project."
                        .into(),
                },
            });
        };
        let project_path = Path::new(&project.path);
        Ok(Self {
            scope: SystemScope::Chosen {
                system_folder: files::spec_path_below(project_path, Path::new(&system.path))?,
                specification_folder: files::spec_path_below(project_path, Path::new(&row.path))?,
                specification_id: system_id,
            },
        })
    }

    /// The design system's gallery when a canvas of another specification names it as a screen
    /// (`file` relative to the canvas's specification folder); `None` for any other file. `links`
    /// is the canvas's specification's link scope, rooted at the project folder like the gallery's
    /// view.
    ///
    /// Errors: `Cancelled`; an unreadable gallery is [`ScreenResolution::Unreadable`].
    pub(crate) fn gallery_screen(
        &self,
        core: &CoreState,
        links: &LinkScope,
        canvas_specification_id: &str,
        file: &str,
        cancellation: &Cancellation,
    ) -> Result<Option<ScreenResolution>, WorkbenchError> {
        let SystemScope::Chosen {
            specification_id,
            system_folder,
            specification_folder,
        } = &self.scope
        else {
            return Ok(None);
        };
        if specification_id == canvas_specification_id {
            return Ok(None);
        }
        let Ok(path) = SpecPath::resolve(Some(specification_folder), file) else {
            return Ok(None);
        };
        let gallery_path = system_folder.join(GALLERY_FILE)?;
        if path != gallery_path {
            return Ok(None);
        }
        let read = core
            .specification_root(specification_id)
            .and_then(|root| read_text(&root, GALLERY_FILE, cancellation));
        Ok(Some(match read {
            Ok(Some(gallery)) => ScreenResolution::DesignSystemGallery {
                specification_id: specification_id.clone(),
                relative_path: GALLERY_FILE.to_owned(),
                dependencies_revision: super::canvas::dependencies_revision(
                    links,
                    &gallery_path,
                    &gallery.revision,
                    &gallery.text,
                    &[],
                    cancellation,
                )?,
                revision: gallery.revision,
            },
            Ok(None) => ScreenResolution::NotFound,
            Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
            Err(error) => ScreenResolution::Unreadable {
                reason: error.to_string(),
            },
        }))
    }

    /// The Components section of the canvas `canvas_path` (already parsed as `canvas`) of the
    /// specification rooted at `root`: `None` when no screen of this canvas links the design
    /// system's tokens stylesheet or components script (or there is no design system), else the
    /// section with each component's screens across all of the specification's canvases.
    /// Canvases that do not parse and screens that are not designs of the specification are
    /// skipped in the count.
    ///
    /// Errors: `Cancelled` and the specification's inventory errors; the design system's own read
    /// errors become [`CanvasComponents::Unavailable`].
    pub(crate) fn components(
        &self,
        core: &CoreState,
        root: &File,
        canvas_path: &SpecPath,
        canvas: &Canvas,
        cancellation: &Cancellation,
    ) -> Result<Option<CanvasComponents>, WorkbenchError> {
        if matches!(self.scope, SystemScope::None) {
            return Ok(None);
        }
        let mut facts = HashMap::new();
        let mut links_system = false;
        let mut links_unknown_system = false;
        for (file, _) in screens(canvas) {
            let Some(screen) = self.screen_facts(root, &mut facts, &file, cancellation)? else {
                continue;
            };
            for link in &screen.links {
                match &self.scope {
                    SystemScope::Chosen { system_folder, .. } => {
                        if let Some(path) = &link.path
                            && [TOKENS_FILE, COMPONENTS_FILE]
                                .iter()
                                .any(|name| system_folder.join(name).is_ok_and(|p| &p == path))
                        {
                            links_system = true;
                        }
                    }
                    SystemScope::Guest | SystemScope::Missing { .. } => {
                        if link.path.is_none()
                            && [TOKENS_FILE, COMPONENTS_FILE].contains(&link.file_name.as_str())
                        {
                            links_unknown_system = true;
                        }
                    }
                    SystemScope::None => {}
                }
            }
        }
        let specification_id = match &self.scope {
            SystemScope::Chosen {
                specification_id, ..
            } if links_system => specification_id,
            SystemScope::Guest if links_unknown_system => {
                return Ok(Some(CanvasComponents::NotShared));
            }
            SystemScope::Missing { reason } if links_unknown_system => {
                return Ok(Some(CanvasComponents::Unavailable {
                    reason: reason.clone(),
                }));
            }
            _ => return Ok(None),
        };
        let design_system = match read_design_system(core, specification_id, cancellation) {
            Ok(design_system) => design_system,
            Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
            Err(error) => {
                return Ok(Some(CanvasComponents::Unavailable {
                    reason: error.to_string(),
                }));
            }
        };
        let mut used: BTreeSet<(UsedScreen, String)> = BTreeSet::new();
        for (path, other) in specification_canvases(root, canvas_path, canvas, cancellation)? {
            let parsed;
            let canvas = match other {
                Some(canvas) => canvas,
                None => {
                    parsed = match read_canvas(root, &path, cancellation)? {
                        Some(canvas) => canvas,
                        None => continue,
                    };
                    &parsed
                }
            };
            for (file, state) in screens(canvas) {
                let Some(screen) = self.screen_facts(root, &mut facts, &file, cancellation)? else {
                    continue;
                };
                for tag in &screen.tags {
                    used.insert((
                        UsedScreen {
                            file: file.as_str().to_owned(),
                            state: state.clone(),
                        },
                        tag.clone(),
                    ));
                }
            }
        }
        let usage = design_system
            .components
            .iter()
            .map(|component| ComponentUsage {
                tag: component.tag.clone(),
                screens: used
                    .iter()
                    .filter(|(_, tag)| *tag == component.tag)
                    .map(|(screen, _)| screen.clone())
                    .collect(),
            })
            .collect();
        Ok(Some(CanvasComponents::Shown {
            design_system,
            usage,
        }))
    }

    /// The facts of the design `file` of the specification (read once per file into `facts`), or
    /// `None` when it is not a readable design of its inventory.
    fn screen_facts<'f>(
        &self,
        root: &File,
        facts: &'f mut HashMap<SpecPath, Option<ScreenFacts>>,
        file: &SpecPath,
        cancellation: &Cancellation,
    ) -> Result<Option<&'f ScreenFacts>, WorkbenchError> {
        if !facts.contains_key(file) {
            let read = self.read_screen(root, file, cancellation)?;
            facts.insert(file.clone(), read);
        }
        Ok(facts.get(file).and_then(Option::as_ref))
    }

    fn read_screen(
        &self,
        root: &File,
        file: &SpecPath,
        cancellation: &Cancellation,
    ) -> Result<Option<ScreenFacts>, WorkbenchError> {
        if !matches!(files::kind(file.as_str()), DocumentKind::Design)
            || files::inventory_entry(root, file, cancellation)?.is_none()
        {
            return Ok(None);
        }
        let bytes = match files::read_verified_with_cancellation(
            root,
            file,
            files::TEXT_LIMIT,
            cancellation,
        ) {
            Ok(bytes) => bytes,
            Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
            Err(_) => return Ok(None),
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return Ok(None);
        };
        let Ok(map) = SourceMap::parse(&text) else {
            return Ok(None);
        };
        // Links resolve from the design's place below the project root, or below the
        // specification root on a guest's replica and without a chosen system.
        let design = match &self.scope {
            SystemScope::Chosen {
                specification_folder,
                ..
            } => specification_folder.join_path(file),
            _ => file.clone(),
        };
        let links = map
            .elements()
            .iter()
            .filter(|element| element.namespace() == Namespace::Html)
            .filter_map(|element| match element.tag() {
                "link" => map.attribute_value(element, "href"),
                "script" => map.attribute_value(element, "src"),
                _ => None,
            })
            .filter_map(custom_properties::local_reference)
            .map(|reference| Link {
                path: SpecPath::resolve(design.parent().as_ref(), &reference).ok(),
                file_name: reference
                    .rsplit('/')
                    .next()
                    .unwrap_or(&reference)
                    .to_owned(),
            })
            .collect();
        let tags = map
            .custom_element_tags()
            .into_iter()
            .map(str::to_owned)
            .collect();
        Ok(Some(ScreenFacts { tags, links }))
    }
}

/// The screens of `canvas`: each file node's design, parsed as a path of the specification, with
/// its state; nodes naming a path that leaves the specification are skipped.
fn screens(canvas: &Canvas) -> impl Iterator<Item = (SpecPath, Option<String>)> + '_ {
    canvas.nodes.iter().filter_map(|node| {
        let file = node.file.as_deref().filter(|_| node.is_screen())?;
        let path = SpecPath::parse(file).ok()?;
        Some((path, node.state().map(str::to_owned)))
    })
}

/// The canvases of the specification rooted at `root`, in inventory order: the open one
/// (`canvas_path`) with its parsed `canvas`, every other with `None` (read on demand).
fn specification_canvases<'c>(
    root: &File,
    canvas_path: &SpecPath,
    canvas: &'c Canvas,
    cancellation: &Cancellation,
) -> Result<Vec<(SpecPath, Option<&'c Canvas>)>, WorkbenchError> {
    let inventory = files::inventory_with_cancellation(root, cancellation)?;
    let mut canvases: Vec<(SpecPath, Option<&Canvas>)> = inventory
        .files
        .into_iter()
        .filter(|file| matches!(files::kind(file.relative.as_str()), DocumentKind::Canvas))
        .filter(|file| file.relative != *canvas_path)
        .map(|file| (file.relative, None))
        .collect();
    canvases.insert(0, (canvas_path.clone(), Some(canvas)));
    Ok(canvases)
}

/// The canvas at `path`, or `None` when it cannot be read as text or does not parse.
fn read_canvas(
    root: &File,
    path: &SpecPath,
    cancellation: &Cancellation,
) -> Result<Option<Canvas>, WorkbenchError> {
    let bytes =
        match files::read_verified_with_cancellation(root, path, files::TEXT_LIMIT, cancellation) {
            Ok(bytes) => bytes,
            Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
            Err(_) => return Ok(None),
        };
    Ok(String::from_utf8(bytes)
        .ok()
        .and_then(|text| Canvas::parse(&text).ok()))
}

impl Workbench {
    /// The design system of the project `project_id` (design §23): its specification, files'
    /// revisions, components with their gallery fragments and tokens; `None` when the project
    /// has none. Reads files and writes nothing.
    ///
    /// Errors: `Unavailable` when the project is not opened or the design system's specification
    /// is not available; `Cancelled`; read errors of its files other than a missing one.
    pub fn design_system(
        &self,
        project_id: &str,
        cancellation: &Cancellation,
    ) -> Result<Option<DesignSystem>, WorkbenchError> {
        let project = crate::project(&self.core.catalog(), project_id)?;
        project
            .design_system
            .map(|specification_id| read_design_system(&self.core, &specification_id, cancellation))
            .transpose()
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
