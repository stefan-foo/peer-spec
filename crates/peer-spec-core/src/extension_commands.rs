//! Extension slash-command identity, Markdown codec and read-only completion catalog.
//!
//! Commands are explicitly namespaced (`/extension-id:name`). Canonical links retain that identity
//! through drafts and messages; plain typed names have the same meaning. Code, quotes, images and
//! ordinary links never activate commands. This module reads registry claims, never a program.
use crate::{Workbench, WorkbenchError};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::ops::Range;

const SCHEME: &str = "peer-command:";

/// A selectable command of an enabled extension; `source` is its persisted Markdown identity.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ExtensionCommand {
    pub plugin_id: String,
    pub plugin_name: String,
    pub name: String,
    pub description: String,
    pub label: String,
    pub source: String,
}

/// A command's source range for presentation; locating never requires the extension to be installed.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LocatedExtensionCommand {
    pub plugin_id: String,
    pub name: String,
    pub label: String,
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub start_utf16: u64,
    pub end_utf16: u64,
}

/// An invocation outside inert Markdown, with the exact body bytes that contain it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Invocation {
    pub plugin_id: String,
    pub name: String,
    pub range: Range<usize>,
}

impl Workbench {
    /// Lists enabled command contributions without starting programs or discovering provider metadata.
    pub fn list_extension_commands(&self) -> Result<Vec<ExtensionCommand>, WorkbenchError> {
        let claims = self.core.plugin_claims()?;
        Ok(claims
            .commands()
            .iter()
            .map(|claim| {
                let command = &claim.command;
                let label = format!("/{}:{}", claim.plugin_id, command.name);
                ExtensionCommand {
                    plugin_id: claim.plugin_id.clone(),
                    plugin_name: claim.plugin_name.clone(),
                    name: command.name.clone(),
                    description: command.description.clone(),
                    source: format!("[{label}]({SCHEME}{}/{})", claim.plugin_id, command.name),
                    label,
                }
            })
            .collect())
    }
}

fn identity(id: &str, name: &str) -> Result<(), WorkbenchError> {
    crate::plugins::manifest::require_id(id)?;
    crate::plugins::manifest::require_id(name)
}

/// The visible identity of a syntactically valid canonical destination, for the shared reader.
pub(crate) fn canonical_label(destination: &str) -> Option<String> {
    let (id, name) = destination.strip_prefix(SCHEME)?.split_once('/')?;
    identity(id, name).ok()?;
    Some(format!("/{id}:{name}"))
}

/// Validates required command availability and pins typed invocations in the message body.
pub(crate) fn prepare(
    body: &str,
    claims: &crate::plugins::Claims,
) -> Result<String, WorkbenchError> {
    let mut result = String::with_capacity(body.len());
    let mut copied = 0;
    for item in decode(body)? {
        resolve(claims, &item)?;
        let label = format!("/{}:{}", item.plugin_id, item.name);
        result.push_str(&body[copied..item.range.start]);
        result.push_str(&format!(
            "[{label}]({SCHEME}{}/{})",
            item.plugin_id, item.name
        ));
        copied = item.range.end;
    }
    result.push_str(&body[copied..]);
    Ok(result)
}

/// Resolves one required workflow; disabled, missing and removed contributions never disappear silently.
pub(crate) fn resolve<'a>(
    claims: &'a crate::plugins::Claims,
    item: &Invocation,
) -> Result<&'a crate::plugins::CommandClaim, WorkbenchError> {
    claims.commands().iter()
        .find(|claim| claim.plugin_id == item.plugin_id && claim.command.name == item.name)
        .ok_or_else(|| WorkbenchError::Unavailable(format!(
            "Extension command /{}:{} is unavailable. Enable or reinstall the extension, or remove the command before sending.",
            item.plugin_id, item.name
        )))
}

fn invalid() -> WorkbenchError {
    WorkbenchError::InvalidInput(
        "An extension command selection is damaged. Choose the command again from the slash menu."
            .into(),
    )
}

/// Decodes canonical selections and typed `/id:name`s. Damaged canonical selections are errors.
pub(crate) fn decode(body: &str) -> Result<Vec<Invocation>, WorkbenchError> {
    let mut found = Vec::new();
    let mut quoted = 0usize;
    let mut inert = 0usize;
    let mut link: Option<(Range<usize>, String)> = None;
    let mut plain: Option<Range<usize>> = None;
    for (event, range) in Parser::new(body).into_offset_iter() {
        if let Event::Text(text) = &event
            && quoted == 0
            && inert == 0
            && link.is_none()
            && &body[range.clone()] == text.as_ref()
        {
            if let Some(run) = plain.as_mut()
                && run.end == range.start
            {
                run.end = range.end;
            } else {
                if let Some(run) = plain.take() {
                    scan(body, run, &mut found);
                }
                plain = Some(range);
            }
            continue;
        }
        if let Some(run) = plain.take() {
            scan(body, run, &mut found);
        }
        match event {
            Event::Start(Tag::BlockQuote(_)) => quoted += 1,
            Event::End(TagEnd::BlockQuote(_)) => quoted = quoted.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => {
                if quoted == 0 && inert == 0 && dest_url.starts_with(SCHEME) {
                    link = Some((range, dest_url.into_string()));
                }
                inert += 1;
            }
            Event::End(TagEnd::Link) => {
                if let Some((mut span, destination)) = link.take() {
                    span.end = range.end;
                    let (id, name) = destination
                        .strip_prefix(SCHEME)
                        .and_then(|s| s.split_once('/'))
                        .ok_or_else(invalid)?;
                    identity(id, name).map_err(|_| invalid())?;
                    let label = format!("/{id}:{name}");
                    // Canonical selections deliberately use a simple label with no Markdown formatting.
                    if !body[span.clone()].starts_with(&format!("[{label}](")) {
                        return Err(invalid());
                    }
                    found.push(Invocation {
                        plugin_id: id.into(),
                        name: name.into(),
                        range: span,
                    });
                }
                inert = inert.saturating_sub(1);
            }
            Event::Start(Tag::Image { .. } | Tag::CodeBlock(_)) => inert += 1,
            Event::End(TagEnd::Image | TagEnd::CodeBlock) => inert = inert.saturating_sub(1),
            _ => {}
        }
    }
    if let Some(run) = plain {
        scan(body, run, &mut found);
    }
    found.sort_by_key(|invocation| invocation.range.start);
    Ok(found)
}

fn scan(body: &str, range: Range<usize>, found: &mut Vec<Invocation>) {
    let text = &body[range.clone()];
    for (offset, _) in text.match_indices('/') {
        let start = range.start + offset;
        if body[..start]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace() && !matches!(c, '(' | '[' | '{'))
        {
            continue;
        }
        let rest = &text[offset + 1..];
        let length = rest
            .find(|c: char| {
                !c.is_ascii_lowercase() && !c.is_ascii_digit() && !matches!(c, '-' | ':')
            })
            .unwrap_or(rest.len());
        if rest[length..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '/'))
        {
            continue;
        }
        let Some((id, name)) = rest[..length].split_once(':') else {
            continue;
        };
        if identity(id, name).is_ok() {
            found.push(Invocation {
                plugin_id: id.into(),
                name: name.into(),
                range: start..start + 1 + length,
            });
        }
    }
}

/// Compact labels for provisional discussion titles; damaged historical text stays unchanged.
pub(crate) fn readable(body: &str) -> String {
    let Ok(invocations) = decode(body) else {
        return body.to_owned();
    };
    let mut text = String::with_capacity(body.len());
    let mut copied = 0;
    for item in invocations {
        text.push_str(&body[copied..item.range.start]);
        text.push_str(&format!("/{}:{}", item.plugin_id, item.name));
        copied = item.range.end;
    }
    text.push_str(&body[copied..]);
    text
}

/// Locates commands in UTF-8 and UTF-16 for draft and transcript presentation.
pub fn locate(body: &str) -> Result<Vec<LocatedExtensionCommand>, WorkbenchError> {
    Ok(decode(body)?
        .into_iter()
        .map(|item| {
            let start_utf16 = body[..item.range.start].encode_utf16().count() as u64;
            LocatedExtensionCommand {
                label: format!("/{}:{}", item.plugin_id, item.name),
                plugin_id: item.plugin_id,
                name: item.name,
                start_utf8: item.range.start as u64,
                end_utf8: item.range.end as u64,
                start_utf16,
                end_utf16: start_utf16 + body[item.range].encode_utf16().count() as u64,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extension_commands_are_explicit_and_markdown_aware() {
        let source = "😀 [/flow:design](peer-command:flow/design) then /other:design.\n\n> /quoted:design\n\n`/code:design`\n\n```text\n/fenced:design\n```\n\n[ordinary /link:design](https://example.com)\n\n![alt /image:design](image.png)\n\n/ask /design";
        let commands = locate(source).unwrap();
        assert_eq!(
            commands
                .iter()
                .map(|c| c.plugin_id.as_str())
                .collect::<Vec<_>>(),
            ["flow", "other"]
        );
        assert_eq!(commands[0].start_utf8, 5);
        assert_eq!(commands[0].start_utf16, 3);
        assert!(
            decode("![alt [nested](https://example.com) /image:design](image.png)")
                .unwrap()
                .is_empty()
        );
        assert!(
            decode("/flow:design_extra /flow:designXYZ /flow:design/path")
                .unwrap()
                .is_empty()
        );
        assert!(decode("[/flow:other](peer-command:flow/design)").is_err());
        assert!(decode("[/flow:design](peer-command:flow/invalid/name)").is_err());
    }
}
