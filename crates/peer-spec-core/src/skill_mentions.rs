//! Skill mention codec and completion ranking (REQ-047.1; design §6).
//!
//! A selected skill is persisted in draft and message text as the Markdown link
//! `[$name](<percent-encoded-path#peer-skill=digest>)`, where the digest pins the complete package
//! bytes. These rules used to be split between `SkillCompletion.swift` (ranking), the
//! `SkillMentionProjection.swift` pattern and `agent/skills.rs` (parsing). One owner now serves
//! the interface and the submission checks:
//!
//! - [`encode`] builds the canonical mention for a validated skill identity and package digest.
//! - [`decode`] finds the active mentions of a body. Only real Markdown links outside block quotes
//!   activate; code spans, fenced code and quoted text stay ordinary text.
//! - [`typed_names`] finds `$name`s typed as plain text, which `agent::skills` pins when they name
//!   a skill of the provider's catalog.
//! - [`rank`] orders a discovered catalog for a completion query: project skills first, then the
//!   best match bucket, then the earliest or closest match, then the name in natural order.
//!
//! Dependency direction: this module reads the discovered [`AgentSkill`] data type and the shared
//! case/diacritic folding of the catalog; `agent::skills` reuses the codec for validation and
//! capture. Nothing here reads files, starts a provider or takes a lock.
use crate::WorkbenchError;
use crate::agent::skills::AgentSkill;
use crate::catalog::folded;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::cmp::Ordering;
use std::ops::Range;
use std::path::Path;
use unicode_normalization::char::is_combining_mark;

#[cfg(test)]
mod tests;

/// Separates a mention's percent-encoded path from its package digest.
pub const MARKER: &str = "#peer-skill=";

const MAX_NAME_BYTES: usize = 256;
const DIGEST_LENGTH: usize = 64;

/// One active mention in a body. The byte range covers the complete Markdown link in the body it
/// was decoded from; the path is already percent-decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillMention {
    pub range: Range<usize>,
    pub name: String,
    pub path: String,
    pub digest: String,
}

impl SkillMention {
    /// The mention's range in UTF-16 code units of `body`, which must be the text it was decoded from.
    pub fn utf16_range(&self, body: &str) -> Range<usize> {
        let start = body[..self.range.start].encode_utf16().count();
        start..start + body[self.range.clone()].encode_utf16().count()
    }
}

/// Builds the canonical mention of one skill pinned to its package digest. The identity must satisfy
/// the rules every discovered skill satisfies, so `decode` returns exactly what was encoded.
pub fn encode(name: &str, path: &str, digest: &str) -> Result<String, WorkbenchError> {
    validate_identity(name, path)?;
    validate_digest(digest)?;
    Ok(format!(
        "[${name}](<{}{MARKER}{digest}>)",
        encode_path(path)
    ))
}

/// Finds the active mentions of `body` in source order.
///
/// A link whose destination carries the marker must be labelled `$name` and carry a lowercase
/// 64-digit digest and a valid percent-encoded UTF-8 path; anything else is an error instead of
/// silently becoming plain text, so a damaged selection is never submitted unnoticed.
pub fn decode(body: &str) -> Result<Vec<SkillMention>, WorkbenchError> {
    let mut result = Vec::new();
    let mut quoted = 0usize;
    // The label is the source between the link's first and last inner events, not its text
    // events: a name such as `_draft_` parses as emphasis and would otherwise lose its underscores.
    let mut current: Option<(Range<usize>, String, Option<Range<usize>>)> = None;
    for (event, range) in Parser::new(body).into_offset_iter() {
        match event {
            Event::Start(Tag::BlockQuote(_)) => quoted += 1,
            Event::End(TagEnd::BlockQuote(_)) => quoted = quoted.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. })
                if quoted == 0 && dest_url.contains(MARKER) =>
            {
                current = Some((range, dest_url.to_string(), None));
            }
            Event::End(TagEnd::Link) => {
                if let Some((mut source, destination, label)) = current.take() {
                    source.end = range.end;
                    let label = label.map_or("", |label| &body[label]);
                    let Some(name) = label.strip_prefix('$') else {
                        return Err(WorkbenchError::InvalidInput(
                            "A skill selection must have a $skill-name label.".into(),
                        ));
                    };
                    let (path, digest) = destination.rsplit_once(MARKER).ok_or_else(|| {
                        WorkbenchError::InvalidInput("Invalid skill selection.".into())
                    })?;
                    validate_digest(digest)?;
                    result.push(SkillMention {
                        range: source,
                        name: name.into(),
                        path: decode_path(path)?,
                        digest: digest.into(),
                    });
                }
            }
            _ => {
                if let Some((_, _, label)) = &mut current {
                    let span = label.get_or_insert_with(|| range.clone());
                    span.start = span.start.min(range.start);
                    span.end = span.end.max(range.end);
                }
            }
        }
    }
    Ok(result)
}

/// `body` with each active mention written as its `$name` label, as a reader sees it (a
/// discussion's provisional title). A damaged selection stays as written: a submitted body was
/// already checked by [`decode`], so this only presents text.
pub fn readable(body: &str) -> String {
    let Ok(mentions) = decode(body) else {
        return body.to_owned();
    };
    let mut text = String::with_capacity(body.len());
    let mut copied = 0;
    for mention in mentions {
        text.push_str(&body[copied..mention.range.start]);
        text.push('$');
        text.push_str(&mention.name);
        copied = mention.range.end;
    }
    text.push_str(&body[copied..]);
    text
}

/// A `$name` typed as plain text rather than chosen from the list: outside links, code and block
/// quotes, after a space, punctuation or the start of a line. `range` covers `$name` in the body
/// it was found in. Whether it names a skill is the provider catalog's answer
/// (`agent::skills`); here it is only text of the invocation name's form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedName {
    pub range: Range<usize>,
    pub name: String,
}

/// Finds the typed `$name`s of `body` in source order (see [`TypedName`]). Sentence punctuation
/// after a name (`$review.` or `$review:`) is not part of it; text whose source differs from what
/// Markdown shows (an escape such as `\$review`, an entity) is never a typed name.
pub fn typed_names(body: &str) -> Vec<TypedName> {
    let mut result = Vec::new();
    let mut quoted = 0usize;
    let mut linked = 0usize;
    let mut fenced = 0usize;
    // Adjacent text events (Markdown splits text at possible delimiters such as `_`) form one run
    // of plain source; a part whose source is not its text ends the run and is skipped.
    let mut run: Option<Range<usize>> = None;
    for (event, range) in Parser::new(body).into_offset_iter() {
        if let Event::Text(text) = &event
            && quoted == 0
            && linked == 0
            && fenced == 0
        {
            let exact = &body[range.clone()] == text.as_ref();
            let adjacent = run
                .as_ref()
                .is_some_and(|current| current.end == range.start);
            if exact && adjacent {
                if let Some(current) = run.as_mut() {
                    current.end = range.end;
                }
                continue;
            }
            if let Some(done) = run.take() {
                scan_typed(body, done, &mut result);
            }
            run = exact.then_some(range);
            continue;
        }
        if let Some(done) = run.take() {
            scan_typed(body, done, &mut result);
        }
        match event {
            Event::Start(Tag::BlockQuote(_)) => quoted += 1,
            Event::End(TagEnd::BlockQuote(_)) => quoted = quoted.saturating_sub(1),
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => linked += 1,
            Event::End(TagEnd::Link | TagEnd::Image) => linked = linked.saturating_sub(1),
            Event::Start(Tag::CodeBlock(_)) => fenced += 1,
            Event::End(TagEnd::CodeBlock) => fenced = fenced.saturating_sub(1),
            _ => {}
        }
    }
    if let Some(done) = run {
        scan_typed(body, done, &mut result);
    }
    result
}

/// The typed names in the plain source `range` of `body`.
fn scan_typed(body: &str, range: Range<usize>, result: &mut Vec<TypedName>) {
    let name_character = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.');
    let text = &body[range.clone()];
    for (offset, _) in text.match_indices('$') {
        let start = range.start + offset;
        if body[..start]
            .chars()
            .next_back()
            .is_some_and(|before| name_character(before) || before == '$' || before == '\\')
        {
            continue;
        }
        let rest = &text[offset + 1..];
        let length = rest
            .find(|c: char| !name_character(c))
            .unwrap_or(rest.len());
        let name = rest[..length].trim_end_matches(['.', ':']);
        if name.is_empty() || name.len() > MAX_NAME_BYTES {
            continue;
        }
        result.push(TypedName {
            range: start..start + 1 + name.len(),
            name: name.to_owned(),
        });
    }
}

/// One active mention of a body as an interface receives it. The `utf8` offsets index the body's
/// bytes and the `utf16` offsets its UTF-16 code units (JavaScript string and TextKit indices),
/// so the interface never converts between them. Both cover the complete Markdown link.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LocatedSkillMention {
    pub name: String,
    pub path: String,
    pub digest: String,
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub start_utf16: u64,
    pub end_utf16: u64,
}

/// [`decode`] with each mention located in both byte and UTF-16 offsets of `body`.
pub fn locate(body: &str) -> Result<Vec<LocatedSkillMention>, WorkbenchError> {
    Ok(decode(body)?
        .into_iter()
        .map(|mention| {
            let utf16 = mention.utf16_range(body);
            LocatedSkillMention {
                start_utf8: mention.range.start as u64,
                end_utf8: mention.range.end as u64,
                start_utf16: utf16.start as u64,
                end_utf16: utf16.end as u64,
                name: mention.name,
                path: mention.path,
                digest: mention.digest,
            }
        })
        .collect())
}

/// Orders `skills` for the completion `query`, dropping those that do not match.
///
/// Folding ignores case and diacritics. An empty query keeps every skill. Matches fall into
/// buckets, best first: the whole name (0), a name prefix (1), the query's word prefixes in
/// order within the name's words (2), the query inside the name (3), and the query or all of its
/// words inside the description and origin (4). Project skills precede the others; inside a
/// bucket the smaller detail (leftover name length, skipped words, offset) wins, then the name in
/// natural order (digit runs compare by value), then the path.
pub fn rank<'a>(skills: &'a [AgentSkill], query: &str) -> Vec<&'a AgentSkill> {
    struct Match<'a> {
        skill: &'a AgentSkill,
        name: String,
        bucket: u8,
        detail: usize,
    }
    let query = folded(query);
    let query_tokens = tokens(&query);
    let mut matches: Vec<Match<'_>> = skills
        .iter()
        .filter_map(|skill| {
            let name = folded(&skill.name);
            let (bucket, detail) = if query.is_empty() || name == query {
                (0, 0)
            } else if name.starts_with(&query) {
                (1, name.chars().count() - query.chars().count())
            } else if let Some(detail) = token_match(&query_tokens, &tokens(&name)) {
                (2, detail)
            } else if let Some(offset) = name.find(&query) {
                (3, name[..offset].chars().count())
            } else {
                let metadata = folded(&format!("{} {}", skill.description, skill.origin));
                let found = metadata.contains(&query)
                    || (!query_tokens.is_empty()
                        && query_tokens.iter().all(|token| metadata.contains(token)));
                if !found {
                    return None;
                }
                (4, 0)
            };
            Some(Match {
                skill,
                name,
                bucket,
                detail,
            })
        })
        .collect();
    matches.sort_by(|left, right| {
        right
            .skill
            .is_project
            .cmp(&left.skill.is_project)
            .then(left.bucket.cmp(&right.bucket))
            .then(left.detail.cmp(&right.detail))
            .then_with(|| natural_order(&left.name, &right.name))
            .then_with(|| left.skill.path.cmp(&right.skill.path))
    });
    matches.into_iter().map(|found| found.skill).collect()
}

/// The shared identity rules of a discoverable skill: a bounded invocation name and an absolute
/// `SKILL.md` path without control characters.
pub(crate) fn validate_identity(name: &str, path: &str) -> Result<(), WorkbenchError> {
    if name.is_empty()
        || name.len() > MAX_NAME_BYTES
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
    {
        return Err(WorkbenchError::InvalidInput(
            "The skill has an unsupported invocation name.".into(),
        ));
    }
    let path_value = Path::new(path);
    if !path_value.is_absolute()
        || path_value.file_name().is_none_or(|name| name != "SKILL.md")
        || path.chars().any(char::is_control)
    {
        return Err(WorkbenchError::InvalidInput(
            "The skill must identify an absolute SKILL.md path.".into(),
        ));
    }
    Ok(())
}

fn validate_digest(digest: &str) -> Result<(), WorkbenchError> {
    if digest.len() != DIGEST_LENGTH
        || !digest
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(WorkbenchError::InvalidInput(
            "The selected skill has an invalid package digest. Select it again.".into(),
        ));
    }
    Ok(())
}

pub(crate) fn encode_path(path: &str) -> String {
    let mut result = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            result.push(char::from(byte));
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}

fn decode_path(path: &str) -> Result<String, WorkbenchError> {
    match percent_decode(path) {
        Some(Ok(path)) => Ok(path),
        Some(Err(())) => Err(WorkbenchError::InvalidEncoding(
            "The selected skill path is not UTF-8.".into(),
        )),
        None => Err(WorkbenchError::InvalidInput(
            "The selected skill path has invalid escaping.".into(),
        )),
    }
}

/// Reverses [`encode_path`]: `None` when an escape is invalid, `Some(Err(()))` when the bytes are
/// not UTF-8. Specification references (`spec_references`) share it.
pub(crate) fn percent_decode(path: &str) -> Option<Result<String, ()>> {
    let mut bytes = Vec::new();
    let mut remaining = path.as_bytes();
    while let Some((&first, rest)) = remaining.split_first() {
        if first == b'%' {
            let value = rest
                .get(..2)
                // `from_str_radix` alone would also accept a sign, as in `%+f`.
                .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())?;
            bytes.push(value);
            remaining = &rest[2..];
        } else {
            bytes.push(first);
            remaining = rest;
        }
    }
    Some(String::from_utf8(bytes).map_err(|_| ()))
}

/// Splits folded text into runs of letters, digits and combining marks.
pub(crate) fn tokens(value: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut token = String::new();
    for character in value.chars() {
        if character.is_alphanumeric() || is_combining_mark(character) {
            token.push(character);
        } else if !token.is_empty() {
            result.push(std::mem::take(&mut token));
        }
    }
    if !token.is_empty() {
        result.push(token);
    }
    result
}

/// Every query word must prefix a later name word than the previous one. Skipped name words weigh
/// ten and partial words one, so earlier and exact words rank higher.
pub(crate) fn token_match(query_tokens: &[String], name_tokens: &[String]) -> Option<usize> {
    if query_tokens.is_empty() {
        return None;
    }
    let mut next = 0;
    let mut skipped = 0;
    let mut partial = 0;
    for query_token in query_tokens {
        let index = name_tokens
            .iter()
            .enumerate()
            .skip(next)
            .find(|(_, name_token)| name_token.starts_with(query_token.as_str()))?
            .0;
        skipped += index - next;
        if name_tokens[index] != *query_token {
            partial += 1;
        }
        next = index + 1;
    }
    Some(skipped * 10 + partial)
}

/// Compares folded names the way a person sorts them: runs of ASCII digits by numeric value.
pub(crate) fn natural_order(left: &str, right: &str) -> Ordering {
    let (mut left, mut right) = (left.chars().peekable(), right.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                let run = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                        digits.push(digit);
                    }
                    digits
                };
                let (a, b) = (run(&mut left), run(&mut right));
                let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
                let order = a.len().cmp(&b.len()).then_with(|| a.cmp(b));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(a), Some(b)) => {
                if a != b {
                    return a.cmp(&b);
                }
                left.next();
                right.next();
            }
        }
    }
}
