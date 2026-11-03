//! The CSS custom properties (tokens) a design declares (SPEC-024 D22, design §5 and §25).
//!
//! A design's tokens are the `--*` declarations in rules whose selector is exactly `:root` or
//! `html`, in its inline `<style>` elements and in the stylesheets it links with
//! `<link rel=stylesheet>`, in document order. Each token's value is the declaration that wins
//! the cascade (`:root` over `html`, then the later one). Where a token is declared decides
//! whether a person may change it (REQ-180.7): the design itself, a stylesheet inside its
//! specification and the design system's `tokens.css` can be written; a stylesheet elsewhere in
//! the project is read only ([`TokenSource::Outside`]). Linked stylesheets are read from the
//! project folder (D18), on a guest's replica and for a specification outside any project only
//! from the specification folder (D29), with the same verified reads the design protocol uses.
//! Remote, missing and unreadable stylesheets declare nothing here, as they style nothing in the
//! frame.
//!
//! The scanner reads only what tokens need: top-level rules (at-rules and their blocks are
//! skipped), strings, comments, escapes, nested rules (skipped) and `name: value` declarations.
//! Brackets nest as CSS blocks do: a closer matches only its own opener, and a stray one is an
//! ordinary character. Edits use its declaration ranges, so a change replaces exactly a value's
//! bytes. The cascade orders a token's declarations by importance, then `:root` over `html`, then
//! source order.
//!
//! Dependency direction: uses `source_map`, `files`, `local_history` (guest replicas) and the
//! catalog; used by `edit` and, through [`Workbench::design_custom_properties`], by the
//! properties panel and Tweaks.

use super::source_map::{ElementEnd, Namespace, SourceElement, SourceMap};
use super::system::TOKENS_FILE as DESIGN_SYSTEM_TOKENS;
use crate::spec_path::SpecPath;
use crate::{Cancellation, CoreState, Workbench, WorkbenchError, files, local_history, storage};
use serde::Serialize;
use std::fs::File;
use std::ops::Range;
use std::path::Path;

/// At most this many tokens are listed for a design (design §5).
pub(crate) const MAXIMUM_CUSTOM_PROPERTIES: usize = 64;

/// What a token's value is, which picks its editor and its group in the properties panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CustomPropertyKind {
    /// A hex colour, a colour function or a named colour.
    Colour,
    /// A number with a length or percentage unit, or `0`.
    Length,
    Other,
}

/// Where the declaration that decides a token's value is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum TokenSource {
    /// An inline `<style>` element of the design.
    Design,
    /// A stylesheet inside the design's specification.
    Specification { relative_path: String },
    /// The design system's `tokens.css`; a change is an own change of that specification.
    DesignSystem {
        specification_id: String,
        relative_path: String,
    },
    /// A stylesheet elsewhere in the project: listed read only, "Defined outside this
    /// specification" ([`crate::OwnChangeRefusal::TokenOutside`]).
    Outside { project_path: String },
}

/// One token of a design, as Tweaks and the properties panel list it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CustomProperty {
    /// With its leading `--`, as written.
    pub name: String,
    /// The declared value as written, without surrounding whitespace and `!important`.
    pub value: String,
    pub kind: CustomPropertyKind,
    pub source: TokenSource,
}

/// One `name: value` declaration of a declaration block, as byte ranges of its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Declaration {
    pub name: Range<usize>,
    /// Without surrounding whitespace and a trailing `!important`; an empty value is the empty
    /// range where it would start.
    pub value: Range<usize>,
    /// The value ends with `!important`.
    pub important: bool,
}

/// A custom property declared in a `:root` or `html` rule.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RootDeclaration {
    declaration: Declaration,
    /// `:root` (a pseudo-class) wins over `html` (a type selector) whatever their order.
    on_root: bool,
}

/// A linked stylesheet as read: its text and revision.
pub(crate) struct SheetFile {
    pub text: String,
    pub revision: String,
}

/// One stylesheet of a design: an inline `<style>` (`file` is `None` and the declarations are
/// ranges of the design's text) or a linked file.
struct Sheet {
    source: TokenSource,
    file: Option<SheetFile>,
    declarations: Vec<RootDeclaration>,
}

/// The declaration that decides one token's value.
struct Winner {
    name: String,
    sheet: usize,
    declaration: usize,
    important: bool,
    on_root: bool,
}

/// A token and where its deciding declaration is.
pub(crate) struct Token<'t> {
    pub source: &'t TokenSource,
    /// The linked file holding the declaration; `None` for the design's own `<style>`.
    pub file: Option<&'t SheetFile>,
    /// The value's bytes in `file`, or in the design's text when `file` is `None`.
    pub value: Range<usize>,
}

/// The tokens of one design revision: its stylesheets in document order and, in order of first
/// declaration, each token's deciding declaration. Owns the linked files' text; ranges of inline
/// sheets refer to the design text it was read from.
pub(crate) struct DesignTokens {
    sheets: Vec<Sheet>,
    /// At most [`MAXIMUM_CUSTOM_PROPERTIES`].
    winners: Vec<Winner>,
}

impl DesignTokens {
    /// Reads the tokens of `map`, the revision of the design `design` of `specification_id`;
    /// `design_system` is the project's design-system specification, when one is chosen.
    ///
    /// Errors: the catalog's and the project root's errors, cancellation, and read errors of a
    /// linked stylesheet other than a missing, oversized or non-text file.
    pub(crate) fn read(
        core: &CoreState,
        specification_id: &str,
        design: &SpecPath,
        map: &SourceMap<'_>,
        design_system: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<Self, WorkbenchError> {
        let scope = LinkScope::open(core, specification_id, design_system)?;
        let mut sheets = Vec::new();
        for element in map.elements() {
            if element.namespace() != Namespace::Html {
                continue;
            }
            match element.tag() {
                "style" => {
                    if let ElementEnd::EndTag(end_tag) = element.end() {
                        sheets.push(Sheet {
                            source: TokenSource::Design,
                            file: None,
                            declarations: root_declarations(
                                map.source(),
                                element.start_tag().end..end_tag.start,
                            ),
                        });
                    }
                }
                "link" if links_stylesheet(map, element) => {
                    if let Some(href) = map.attribute_value(element, "href")
                        && let Some(sheet) = scope.read_sheet(design, href, cancellation)?
                    {
                        sheets.push(sheet);
                    }
                }
                _ => {}
            }
        }
        Ok(Self::cascade(sheets, map.source()))
    }

    fn cascade(sheets: Vec<Sheet>, design_text: &str) -> Self {
        let mut winners: Vec<Winner> = Vec::new();
        for (sheet_index, sheet) in sheets.iter().enumerate() {
            let text = sheet
                .file
                .as_ref()
                .map_or(design_text, |file| file.text.as_str());
            for (index, declared) in sheet.declarations.iter().enumerate() {
                let name = &text[declared.declaration.name.clone()];
                let important = declared.declaration.important;
                if let Some(winner) = winners.iter_mut().find(|winner| winner.name == name) {
                    // A later declaration wins unless it is less important or less specific.
                    if (important, declared.on_root) >= (winner.important, winner.on_root) {
                        winner.sheet = sheet_index;
                        winner.declaration = index;
                        winner.important = important;
                        winner.on_root = declared.on_root;
                    }
                } else if winners.len() < MAXIMUM_CUSTOM_PROPERTIES {
                    winners.push(Winner {
                        name: name.to_owned(),
                        sheet: sheet_index,
                        declaration: index,
                        important,
                        on_root: declared.on_root,
                    });
                }
            }
        }
        Self { sheets, winners }
    }

    /// The token named `name` (with its `--`), if the design declares it.
    pub(crate) fn token(&self, name: &str) -> Option<Token<'_>> {
        let winner = self.winners.iter().find(|winner| winner.name == name)?;
        let sheet = &self.sheets[winner.sheet];
        Some(Token {
            source: &sheet.source,
            file: sheet.file.as_ref(),
            value: sheet.declarations[winner.declaration]
                .declaration
                .value
                .clone(),
        })
    }

    /// The tokens as listed, in order of first declaration; `design_text` is the text they
    /// were read from.
    pub(crate) fn properties(&self, design_text: &str) -> Vec<CustomProperty> {
        self.winners
            .iter()
            .filter_map(|winner| {
                let token = self.token(&winner.name)?;
                let text = token.file.map_or(design_text, |file| file.text.as_str());
                let value = &text[token.value.clone()];
                Some(CustomProperty {
                    name: winner.name.clone(),
                    value: value.to_owned(),
                    kind: kind_of(value),
                    source: token.source.clone(),
                })
            })
            .collect()
    }
}

/// The tokens the stylesheet `text` declares, as the design system lists them (design §23),
/// each with `source`; the same rules and cascade as a design's tokens.
pub(crate) fn stylesheet_properties(text: &str, source: &TokenSource) -> Vec<CustomProperty> {
    let sheet = Sheet {
        source: source.clone(),
        file: None,
        declarations: root_declarations(text, 0..text.len()),
    };
    DesignTokens::cascade(vec![sheet], text).properties(text)
}

/// Whether a `link` element loads a stylesheet: its `rel` holds the `stylesheet` keyword and not
/// `alternate`.
pub(super) fn links_stylesheet(map: &SourceMap<'_>, element: &SourceElement) -> bool {
    map.attribute_value(element, "rel").is_some_and(|rel| {
        let mut keywords = rel.split_ascii_whitespace();
        keywords
            .clone()
            .any(|keyword| keyword.eq_ignore_ascii_case("stylesheet"))
            && !keywords.any(|keyword| keyword.eq_ignore_ascii_case("alternate"))
    })
}

/// Where a design's linked files are read from (as its design view serves them) and how each
/// linked stylesheet is classified. Opened once per read; holds the root folder open.
pub(crate) struct LinkScope {
    /// The project folder, or the specification folder when the specification is outside any
    /// project or shared to this device as a guest.
    root: File,
    /// The specification's folder below `root`; `None` when `root` is the specification folder.
    specification_folder: Option<SpecPath>,
    /// The design system's specification and its folder below `root`.
    design_system: Option<(String, SpecPath)>,
}

impl LinkScope {
    /// The scope of `specification_id`'s designs; `design_system` is the project's
    /// design-system specification, which classifies its `tokens.css`.
    ///
    /// Errors: the catalog's and the project root's errors.
    pub(crate) fn open(
        core: &CoreState,
        specification_id: &str,
        design_system: Option<&str>,
    ) -> Result<Self, WorkbenchError> {
        let catalog = core.catalog();
        let row = crate::specification(&catalog, specification_id)?;
        let guest = local_history::is_guest_replica(&*core.reads()?, specification_id)?;
        let Some(project_id) = row.project_id.as_deref().filter(|_| !guest) else {
            return Ok(Self {
                root: core.specification_root(specification_id)?,
                specification_folder: None,
                design_system: None,
            });
        };
        let project = crate::project(&catalog, project_id)?;
        let project_path = Path::new(&project.path);
        let identity = storage::project_identity(&*core.reads()?, project_id)?;
        let root = files::open_root(project_path, Some(&identity))?;
        let specification_folder = files::spec_path_below(project_path, Path::new(&row.path))?;
        let design_system = match design_system.filter(|id| *id != specification_id) {
            Some(id) => {
                let system = crate::specification(&catalog, id)?;
                if system.project_id.as_deref() == Some(project_id) {
                    let folder = files::spec_path_below(project_path, Path::new(&system.path))?;
                    Some((id.to_owned(), folder))
                } else {
                    None
                }
            }
            None => None,
        };
        Ok(Self {
            root,
            specification_folder: Some(specification_folder),
            design_system,
        })
    }

    /// The root folder linked files are read from.
    pub(crate) const fn root(&self) -> &File {
        &self.root
    }

    /// `path`, relative to the specification folder, as a path below the root.
    pub(crate) fn in_root(&self, path: &SpecPath) -> SpecPath {
        match &self.specification_folder {
            Some(folder) => folder.join_path(path),
            None => path.clone(),
        }
    }

    /// `path` below the root, relative to the specification folder when it lies inside it.
    pub(crate) fn in_specification(&self, path: &SpecPath) -> Option<SpecPath> {
        match &self.specification_folder {
            Some(folder) => below(path, folder),
            None => Some(path.clone()),
        }
    }

    /// The file below the root that `href`, written in the design at `design` (a path below the
    /// root), names; `None` when it is remote, malformed, leaves the root or names a skipped
    /// folder.
    pub(crate) fn linked_path(design: &SpecPath, href: &str) -> Option<SpecPath> {
        let reference = local_reference(href)?;
        let path = SpecPath::resolve(design.parent().as_ref(), &reference).ok()?;
        (!path.names().any(files::skipped_ignoring_case)).then_some(path)
    }

    /// The stylesheet `href` of `design` links, or `None` when it is remote, leaves the root,
    /// names a skipped folder, or is missing, too large or not text.
    fn read_sheet(
        &self,
        design: &SpecPath,
        href: &str,
        cancellation: &Cancellation,
    ) -> Result<Option<Sheet>, WorkbenchError> {
        let Some((path, text)) = self.stylesheet_text(design, href, cancellation)? else {
            return Ok(None);
        };
        let revision = files::digest(text.as_bytes());
        let declarations = root_declarations(&text, 0..text.len());
        Ok(Some(Sheet {
            source: self.classify(path),
            file: Some(SheetFile { text, revision }),
            declarations,
        }))
    }

    /// The path below the root and the text of the stylesheet `href` of `design` (relative to the
    /// specification) links, read as the design protocol serves it; `None` when it is remote,
    /// leaves the root, names a skipped folder, or is missing, too large or not text, as such a
    /// sheet styles nothing in the frame.
    pub(super) fn stylesheet_text(
        &self,
        design: &SpecPath,
        href: &str,
        cancellation: &Cancellation,
    ) -> Result<Option<(SpecPath, String)>, WorkbenchError> {
        let Some(path) = Self::linked_path(&self.in_root(design), href) else {
            return Ok(None);
        };
        let verified = match files::read_verified_file_with_cancellation(
            &self.root,
            &path,
            files::TEXT_LIMIT,
            cancellation,
        ) {
            Ok(verified) => verified,
            Err(
                WorkbenchError::NotFound(_)
                | WorkbenchError::Unavailable(_)
                | WorkbenchError::InvalidInput(_)
                | WorkbenchError::Limit(_),
            ) => return Ok(None),
            Err(error) => return Err(error),
        };
        if verified.bytes.contains(&0) {
            return Ok(None);
        }
        Ok(String::from_utf8(verified.bytes)
            .ok()
            .map(|text| (path, text)))
    }

    /// Where a stylesheet at `path` below the root is declared, for writing (REQ-180.7).
    fn classify(&self, path: SpecPath) -> TokenSource {
        let Some(folder) = &self.specification_folder else {
            return TokenSource::Specification {
                relative_path: path.into_string(),
            };
        };
        if let Some(relative) = below(&path, folder) {
            return TokenSource::Specification {
                relative_path: relative.into_string(),
            };
        }
        if let Some((specification_id, system)) = &self.design_system
            && below(&path, system)
                .is_some_and(|relative| relative.as_str() == DESIGN_SYSTEM_TOKENS)
        {
            return TokenSource::DesignSystem {
                specification_id: specification_id.clone(),
                relative_path: DESIGN_SYSTEM_TOKENS.to_owned(),
            };
        }
        TokenSource::Outside {
            project_path: path.into_string(),
        }
    }
}

/// `path` relative to `folder`, when it lies inside it.
fn below(path: &SpecPath, folder: &SpecPath) -> Option<SpecPath> {
    let rest = path
        .as_str()
        .strip_prefix(folder.as_str())?
        .strip_prefix('/')?;
    SpecPath::parse(rest).ok()
}

/// The path part of a relative `href` (no scheme, no leading `/`, no backslash), without its
/// query and fragment and with each name percent-decoded, as the design protocol decodes the
/// request; `None` for an invalid escape, a name that is not UTF-8 once decoded, or a decoded
/// name holding `/` or `\`, which the protocol refuses too.
pub(crate) fn local_reference(href: &str) -> Option<String> {
    let href = href.trim_matches(|character: char| character.is_ascii_whitespace());
    let path = href.split(['?', '#']).next().unwrap_or_default();
    let scheme = path
        .split('/')
        .next()
        .is_some_and(|first| first.contains(':'));
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || scheme {
        return None;
    }
    let names = path
        .split('/')
        .map(|name| match crate::skill_mentions::percent_decode(name) {
            Some(Ok(decoded)) if !decoded.contains(['/', '\\']) => Some(decoded),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some(names.join("/"))
}

/// The custom properties declared in top-level `:root` and `html` rules of the stylesheet text
/// `range` of `text`, in source order.
fn root_declarations(text: &str, range: Range<usize>) -> Vec<RootDeclaration> {
    let bytes = text.as_bytes();
    let end = range.end;
    let mut found = Vec::new();
    let mut at = range.start;
    if text[range.clone()].starts_with('\u{feff}') {
        at += '\u{feff}'.len_utf8();
    }
    loop {
        at = skip_space_and_comments(bytes, at, end);
        let Some(&byte) = bytes.get(at).filter(|_| at < end) else {
            break;
        };
        match byte {
            b'@' => at = skip_at_rule(bytes, at, end),
            b'}' | b';' => at += 1,
            _ => {
                let Some(open) = find_top_level(bytes, at, end, b"{") else {
                    break;
                };
                let close = matching_close(bytes, open, end);
                let selector = text[at..open].trim_matches(is_css_space);
                let on_root = selector == ":root";
                if on_root || selector.eq_ignore_ascii_case("html") {
                    found.extend(
                        declarations(text, open + 1..close)
                            .into_iter()
                            .filter(|declaration| text[declaration.name.clone()].starts_with("--"))
                            .map(|declaration| RootDeclaration {
                                declaration,
                                on_root,
                            }),
                    );
                }
                at = close + 1;
            }
        }
    }
    found
}

/// The declarations of the block `range` of `text` (a rule's body or a `style` attribute's
/// value), in source order; pieces without a name and a `:` are skipped. A piece that is not a
/// custom property and opens a block before its `;` is a nested rule: it ends with its block
/// and declares nothing. A custom property's value may hold blocks and ends at its `;`.
pub(crate) fn declarations(text: &str, range: Range<usize>) -> Vec<Declaration> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut piece = range.start;
    while piece < range.end {
        let name_start = skip_space_and_comments(bytes, piece, range.end);
        let custom = bytes[name_start..range.end].starts_with(b"--");
        let stops: &[u8] = if custom { b";" } else { b";{" };
        let piece_end = match find_top_level(bytes, name_start, range.end, stops) {
            Some(open) if bytes[open] == b'{' => {
                piece = matching_close(bytes, open, range.end) + 1;
                continue;
            }
            Some(semicolon) => semicolon,
            None => range.end,
        };
        if let Some(colon) = find_top_level(bytes, name_start, piece_end, b":") {
            let name = trimmed(text, name_start..colon);
            if !name.is_empty() {
                let (value, important) = value_range(text, colon + 1..piece_end);
                found.push(Declaration {
                    name,
                    value,
                    important,
                });
            }
        }
        piece = piece_end + 1;
    }
    found
}

/// `range` without surrounding ASCII whitespace.
fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let slice = &text[range.clone()];
    let start = range.start + (slice.len() - slice.trim_start_matches(is_css_space).len());
    let end = range.end - (slice.len() - slice.trim_end_matches(is_css_space).len());
    start..end.max(start)
}

/// A declaration's value without surrounding whitespace and a trailing `!important`, and
/// whether it had one.
fn value_range(text: &str, range: Range<usize>) -> (Range<usize>, bool) {
    let value = trimmed(text, range);
    let slice = &text[value.clone()];
    let important = "important";
    let lower = slice.to_ascii_lowercase();
    if let Some(head) = lower.strip_suffix(important)
        && let Some(bang) = head.trim_end_matches(is_css_space).strip_suffix('!')
    {
        return (trimmed(text, value.start..value.start + bang.len()), true);
    }
    if slice.is_empty() {
        return (value.start..value.start, false);
    }
    (value, false)
}

const fn is_css_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\x0C')
}

/// After the string or comment starting at `at`, or `None` when none starts there. An
/// unterminated string ends at its line break, an unterminated comment at `end`.
fn skip_string_or_comment(bytes: &[u8], at: usize, end: usize) -> Option<usize> {
    match bytes[at] {
        quote @ (b'"' | b'\'') => {
            let mut index = at + 1;
            while index < end {
                match bytes[index] {
                    b'\\' => index += 2,
                    b'\n' => return Some(index),
                    byte if byte == quote => return Some(index + 1),
                    _ => index += 1,
                }
            }
            Some(end)
        }
        b'/' if at + 1 < end && bytes[at + 1] == b'*' => Some(
            bytes[at + 2..end]
                .windows(2)
                .position(|pair| pair == b"*/")
                .map_or(end, |position| at + 2 + position + 2),
        ),
        _ => None,
    }
}

fn skip_space_and_comments(bytes: &[u8], mut at: usize, end: usize) -> usize {
    while at < end {
        if is_css_space(char::from(bytes[at])) {
            at += 1;
        } else if bytes[at] == b'/'
            && let Some(after) = skip_string_or_comment(bytes, at, end)
        {
            at = after;
        } else {
            break;
        }
    }
    at
}

/// The first of `targets` outside every block from `at`, outside strings, comments and escapes
/// (`\` and the character after it). Blocks nest as CSS's do: an opener waits for its own closer,
/// and a closer that matches no open block is an ordinary character.
fn find_top_level(bytes: &[u8], mut at: usize, end: usize, targets: &[u8]) -> Option<usize> {
    let mut open: Vec<u8> = Vec::new();
    while at < end {
        if let Some(after) = skip_string_or_comment(bytes, at, end) {
            at = after;
            continue;
        }
        let byte = bytes[at];
        if byte == b'\\' {
            at += 2;
            continue;
        }
        if open.is_empty() && targets.contains(&byte) {
            return Some(at);
        }
        match byte {
            b'(' => open.push(b')'),
            b'[' => open.push(b']'),
            b'{' => open.push(b'}'),
            b')' | b']' | b'}' if open.last() == Some(&byte) => {
                open.pop();
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// The `}` that closes the block opened at `open`, or `end` when the block is unclosed.
fn matching_close(bytes: &[u8], open: usize, end: usize) -> usize {
    find_top_level(bytes, open + 1, end, b"}").unwrap_or(end)
}

/// After the at-rule starting at `at`: its `;`, or its block.
fn skip_at_rule(bytes: &[u8], at: usize, end: usize) -> usize {
    match find_top_level(bytes, at, end, b";{") {
        Some(stop) if bytes[stop] == b'{' => matching_close(bytes, stop, end) + 1,
        Some(stop) => stop + 1,
        None => end,
    }
}

/// The kind of a declared value: colours and lengths get their own editors (REQ-180.5).
pub(crate) fn kind_of(value: &str) -> CustomPropertyKind {
    let value = value.trim().to_ascii_lowercase();
    if is_colour(&value) {
        CustomPropertyKind::Colour
    } else if is_length(&value) {
        CustomPropertyKind::Length
    } else {
        CustomPropertyKind::Other
    }
}

fn is_colour(value: &str) -> bool {
    const FUNCTIONS: &[&str] = &[
        "rgb(",
        "rgba(",
        "hsl(",
        "hsla(",
        "hwb(",
        "lab(",
        "lch(",
        "oklab(",
        "oklch(",
        "color(",
        "color-mix(",
        "light-dark(",
    ];
    if let Some(hex) = value.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8)
            && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    }
    (FUNCTIONS.iter().any(|function| value.starts_with(function)) && value.ends_with(')'))
        || NAMED_COLOURS.binary_search(&value).is_ok()
}

fn is_length(value: &str) -> bool {
    const UNITS: &[&str] = &[
        "%", "px", "rem", "em", "ex", "ch", "lh", "rlh", "vw", "vh", "vmin", "vmax", "svw", "svh",
        "lvw", "lvh", "dvw", "dvh", "cqw", "cqh", "cqi", "cqb", "pt", "pc", "cm", "mm", "q", "in",
    ];
    let unit_start = value
        .find(|character: char| {
            !(character.is_ascii_digit() || matches!(character, '.' | '-' | '+'))
        })
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(unit_start);
    let Ok(number) = number.parse::<f64>() else {
        return false;
    };
    UNITS.contains(&unit) || (unit.is_empty() && number == 0.0)
}

/// CSS named colours with `transparent` and `currentcolor`, sorted for binary search.
const NAMED_COLOURS: &[&str] = &[
    "aliceblue",
    "antiquewhite",
    "aqua",
    "aquamarine",
    "azure",
    "beige",
    "bisque",
    "black",
    "blanchedalmond",
    "blue",
    "blueviolet",
    "brown",
    "burlywood",
    "cadetblue",
    "chartreuse",
    "chocolate",
    "coral",
    "cornflowerblue",
    "cornsilk",
    "crimson",
    "currentcolor",
    "cyan",
    "darkblue",
    "darkcyan",
    "darkgoldenrod",
    "darkgray",
    "darkgreen",
    "darkgrey",
    "darkkhaki",
    "darkmagenta",
    "darkolivegreen",
    "darkorange",
    "darkorchid",
    "darkred",
    "darksalmon",
    "darkseagreen",
    "darkslateblue",
    "darkslategray",
    "darkslategrey",
    "darkturquoise",
    "darkviolet",
    "deeppink",
    "deepskyblue",
    "dimgray",
    "dimgrey",
    "dodgerblue",
    "firebrick",
    "floralwhite",
    "forestgreen",
    "fuchsia",
    "gainsboro",
    "ghostwhite",
    "gold",
    "goldenrod",
    "gray",
    "green",
    "greenyellow",
    "grey",
    "honeydew",
    "hotpink",
    "indianred",
    "indigo",
    "ivory",
    "khaki",
    "lavender",
    "lavenderblush",
    "lawngreen",
    "lemonchiffon",
    "lightblue",
    "lightcoral",
    "lightcyan",
    "lightgoldenrodyellow",
    "lightgray",
    "lightgreen",
    "lightgrey",
    "lightpink",
    "lightsalmon",
    "lightseagreen",
    "lightskyblue",
    "lightslategray",
    "lightslategrey",
    "lightsteelblue",
    "lightyellow",
    "lime",
    "limegreen",
    "linen",
    "magenta",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumorchid",
    "mediumpurple",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "midnightblue",
    "mintcream",
    "mistyrose",
    "moccasin",
    "navajowhite",
    "navy",
    "oldlace",
    "olive",
    "olivedrab",
    "orange",
    "orangered",
    "orchid",
    "palegoldenrod",
    "palegreen",
    "paleturquoise",
    "palevioletred",
    "papayawhip",
    "peachpuff",
    "peru",
    "pink",
    "plum",
    "powderblue",
    "purple",
    "rebeccapurple",
    "red",
    "rosybrown",
    "royalblue",
    "saddlebrown",
    "salmon",
    "sandybrown",
    "seagreen",
    "seashell",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "slategray",
    "slategrey",
    "snow",
    "springgreen",
    "steelblue",
    "tan",
    "teal",
    "thistle",
    "tomato",
    "transparent",
    "turquoise",
    "violet",
    "wheat",
    "white",
    "whitesmoke",
    "yellow",
    "yellowgreen",
];

/// A design of a specification as read for an edit or the tokens: its canonical path, text and
/// revision.
pub(crate) struct ReadDesign {
    pub path: SpecPath,
    pub text: String,
    pub revision: String,
}

/// Reads the design `relative_path` of `specification_id`: an HTML design of the specification's
/// inventory, as UTF-8 text without null bytes.
///
/// Errors: `InvalidInput` for a path that is not an HTML design, `Unavailable` for one outside the
/// inventory, `InvalidEncoding`, and read errors.
pub(crate) fn read_design(
    core: &CoreState,
    specification_id: &str,
    relative_path: &str,
    cancellation: &Cancellation,
) -> Result<ReadDesign, WorkbenchError> {
    let path = SpecPath::parse(relative_path)?;
    if !matches!(files::kind(path.as_str()), crate::DocumentKind::Design) {
        return Err(WorkbenchError::InvalidInput(
            "Direct edits and tokens belong to an HTML design.".into(),
        ));
    }
    let root = core.specification_root(specification_id)?;
    if files::inventory_entry(&root, &path, cancellation)?.is_none() {
        return Err(WorkbenchError::Unavailable(
            "The design is outside this specification inventory.".into(),
        ));
    }
    let verified =
        files::read_verified_file_with_cancellation(&root, &path, files::TEXT_LIMIT, cancellation)?;
    if verified.bytes.contains(&0) {
        return Err(WorkbenchError::InvalidEncoding(
            "Binary null bytes cannot be shown as a design.".into(),
        ));
    }
    let revision = files::digest(&verified.bytes);
    let text = String::from_utf8(verified.bytes)
        .map_err(|_| WorkbenchError::InvalidEncoding("The design is not UTF-8 text.".into()))?;
    Ok(ReadDesign {
        path,
        text,
        revision,
    })
}

impl Workbench {
    /// The tokens of the design `relative_path` at `expected_revision`, for Tweaks and the
    /// properties panel (REQ-180.2, REQ-180.5): at most 64, in order of first declaration, each
    /// with its value, kind and where it is declared (a token declared outside the specification
    /// and the design system is read only). Reads files and writes nothing.
    ///
    /// A token of the project's design system's `tokens.css` is [`TokenSource::DesignSystem`]
    /// (design §23); one in any other specification is [`TokenSource::Outside`].
    ///
    /// Errors: `Conflict` when the design is no longer at `expected_revision` (reload it); those
    /// of reading the design and its stylesheets.
    pub fn design_custom_properties(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: &str,
    ) -> Result<Vec<CustomProperty>, WorkbenchError> {
        let cancellation = Cancellation::new();
        let design = read_design(&self.core, specification_id, relative_path, &cancellation)?;
        if design.revision != expected_revision {
            return Err(WorkbenchError::Conflict(
                "The design changed after it was shown. Reload it.".into(),
            ));
        }
        let map = SourceMap::parse(&design.text)
            .map_err(|error| WorkbenchError::Limit(error.to_string()))?;
        let design_system = super::system::chosen(&self.core, specification_id)?;
        let tokens = DesignTokens::read(
            &self.core,
            specification_id,
            &design.path,
            &map,
            design_system.as_deref(),
            &cancellation,
        )?;
        Ok(tokens.properties(&design.text))
    }
}

#[cfg(test)]
#[path = "custom_properties_tests.rs"]
mod tests;
