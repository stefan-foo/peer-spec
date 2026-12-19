//! Variations (SPEC-024 design §19, REQ-230, D36): three alternatives of a selection that one agent
//! turn writes into the screen, shown one at a time, of which Keep this keeps one.
//!
//! The agent writes the alternatives in place of the selected element inside one wrapper carrying
//! `data-ps-variants`, each alternative an element carrying `data-ps-variant="1"`, `"2"` or `"3"`
//! (the design guide says so). [`check`] decides whether a revision holds exactly that markup;
//! [`Variations::served_copy`] serves one alternative (the wrapper and the other alternatives are
//! left out, the alternative keeps its own offsets) and [`Variations::kept`] is the source with the
//! wrapper replaced by the chosen alternative, without the variation markers, which
//! [`Workbench::keep_design_variation`] writes into the agent's private copy before it accepts the
//! re-derived proposal.
//!
//! Depends on [`super::source_map`] for the markup, `review` and `agent::workspace` for the
//! proposal and the agent's copy, and [`super::results`] for the refusals a result's decisions
//! share; nothing depends on it but the views, the results and the
//! acceptance of `review`, which refuses accepting a variation result whole.
use super::source_map::{ElementEnd, ElementId, ProbeScript, SourceElement, SourceMap};
use crate::review::{Entry, ProposalOrigin, ProposalStatus, proposal_record};
use crate::spec_path::SpecPath;
use crate::{Cancellation, DocumentKind, Workbench, WorkbenchError, files};
use serde::Serialize;
use std::ops::Range;

/// The attribute of the one element that wraps the alternatives.
pub const VARIANTS_ATTRIBUTE: &str = "data-ps-variants";
/// The attribute of each alternative, holding its number.
pub const VARIANT_ATTRIBUTE: &str = "data-ps-variant";
/// How many alternatives a variation result holds (REQ-230.1).
pub const VARIANT_COUNT: u8 = 3;
/// What a result says when its request asked for variations and the markup is not there.
pub const NO_VARIATIONS_FOUND: &str = "No variations found";
/// Why a variation result cannot be accepted whole from the change card (REQ-230.4).
pub const CHOOSE_ONE_ALTERNATIVE: &str = "Choose one alternative with Keep this";

/// Whether a design revision holds variations (design §19).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VariationShape {
    Variations(Variations),
    /// Missing or malformed markup: the result is an ordinary one.
    NotVariations,
}

/// The variation markup of one revision: the wrapper and its alternatives by number.
///
/// Invariant: the ids name elements of the map [`check`] read; the wrapper has an end tag and
/// exactly these three element children, each closed (an end tag, a void or a self-closing
/// element), and no other element of the revision carries either attribute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Variations {
    wrapper: ElementId,
    /// Alternative `n` is `alternatives[n - 1]`.
    alternatives: [ElementId; VARIANT_COUNT as usize],
}

/// How a result shows its request's variations (REQ-230.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ResultVariation {
    /// Not a Variations request, or the version Keep this left.
    Ordinary,
    /// The after side holds three alternatives, shown one at a time.
    Variations,
    /// A Variations request whose after side has no valid variation markup: an ordinary result
    /// that says [`NO_VARIATIONS_FOUND`].
    NoVariationsFound,
}

/// The variation markup of the revision `map` read: exactly one element with
/// [`VARIANTS_ATTRIBUTE`], closed by an end tag, whose element children are exactly three closed
/// elements with [`VARIANT_ATTRIBUTE`] 1, 2 and 3 in any order, and no other element carrying
/// either attribute. Anything else is [`VariationShape::NotVariations`].
pub(crate) fn check(map: &SourceMap<'_>) -> VariationShape {
    let mut wrappers = map
        .elements()
        .iter()
        .filter(|element| element.attribute(VARIANTS_ATTRIBUTE).is_some());
    let (Some(wrapper), None) = (wrappers.next(), wrappers.next()) else {
        return VariationShape::NotVariations;
    };
    let marked = map
        .elements()
        .iter()
        .filter(|element| element.attribute(VARIANT_ATTRIBUTE).is_some())
        .count();
    if !matches!(wrapper.end(), ElementEnd::EndTag(_))
        || wrapper.children().len() != usize::from(VARIANT_COUNT)
        || marked != usize::from(VARIANT_COUNT)
    {
        return VariationShape::NotVariations;
    }
    let mut alternatives: [Option<ElementId>; VARIANT_COUNT as usize] = [None; 3];
    for child in wrapper.children() {
        let Some(element) = map.element(*child) else {
            return VariationShape::NotVariations;
        };
        let number = map
            .attribute_value(element, VARIANT_ATTRIBUTE)
            .and_then(|value| value.trim().parse::<u8>().ok());
        let slot = match number {
            Some(number @ 1..=VARIANT_COUNT) => &mut alternatives[usize::from(number - 1)],
            _ => return VariationShape::NotVariations,
        };
        if slot.is_some() || matches!(element.end(), ElementEnd::Unclosed) {
            return VariationShape::NotVariations;
        }
        *slot = Some(*child);
    }
    match alternatives {
        [Some(first), Some(second), Some(third)] => VariationShape::Variations(Variations {
            wrapper: wrapper.id(),
            alternatives: [first, second, third],
        }),
        _ => VariationShape::NotVariations,
    }
}

/// Whether the design text `text` holds variations; text that does not parse holds none.
pub(crate) fn holds_variations(text: &str) -> bool {
    SourceMap::parse(text).is_ok_and(|map| matches!(check(&map), VariationShape::Variations(_)))
}

/// The index of alternative `variant` (1–3); any other number is refused as `InvalidInput`.
pub(crate) fn variant_index(variant: u8) -> Result<usize, WorkbenchError> {
    match variant {
        1..=VARIANT_COUNT => Ok(usize::from(variant - 1)),
        _ => Err(WorkbenchError::InvalidInput(
            "A variation is number 1, 2 or 3.".into(),
        )),
    }
}

impl Variations {
    fn element<'m>(map: &'m SourceMap<'_>, id: ElementId) -> &'m SourceElement {
        map.element(id)
            .expect("a variation's ids name elements of the map it was checked on")
    }

    /// The source ranges a view of alternative `index` leaves out: the wrapper's start and end
    /// tags, the other alternatives with the text between them, and the chosen alternative's
    /// [`VARIANT_ATTRIBUTE`], in source order.
    fn omitted(&self, map: &SourceMap<'_>, index: usize) -> Vec<Range<usize>> {
        let wrapper = Self::element(map, self.wrapper);
        let chosen = Self::element(map, self.alternatives[index]);
        let ElementEnd::EndTag(end_tag) = wrapper.end() else {
            unreachable!("a checked wrapper has an end tag");
        };
        let kept = chosen.full_range();
        std::iter::once(wrapper.start_tag().start..kept.start)
            .chain(marker_range(map, chosen))
            .chain(std::iter::once(kept.end..end_tag.end))
            .collect()
    }

    /// The served copy (ADR-001) showing only alternative `variant`'s index `index` (design §4):
    /// the wrapper is replaced by the alternative's element, which keeps its own offsets and loses
    /// its variation marker, so no variation markup reaches the frame.
    pub(crate) fn served_copy(
        &self,
        map: &SourceMap<'_>,
        index: usize,
        probe: Option<&ProbeScript>,
    ) -> String {
        map.served_copy_omitting(probe, &self.omitted(map, index))
    }

    /// The source with the wrapper replaced by alternative `index`'s element, without its
    /// [`VARIANT_ATTRIBUTE`] (REQ-230.4): what Keep this writes into the agent's copy.
    pub(crate) fn kept(&self, map: &SourceMap<'_>, index: usize) -> String {
        let source = map.source();
        let mut kept = String::with_capacity(source.len());
        let mut at = 0;
        for range in self.omitted(map, index) {
            kept.push_str(&source[at..range.start]);
            at = range.end;
        }
        kept.push_str(&source[at..]);
        kept
    }
}

/// The source range of `element`'s [`VARIANT_ATTRIBUTE`] with the whitespace before it.
fn marker_range(map: &SourceMap<'_>, element: &SourceElement) -> Option<Range<usize>> {
    let attribute = element.attribute(VARIANT_ATTRIBUTE)?.source_range();
    let bytes = map.source().as_bytes();
    let mut start = attribute.start;
    while start > element.name_end() && bytes[start - 1].is_ascii_whitespace() {
        start -= 1;
    }
    Some(start..attribute.end)
}

/// The after side's text of a proposal's `entry` when it is a design holding variation markup
/// (design §19); `None` for an entry without after bytes, one that is not a design, or one whose
/// after side holds no variations. Every caller asking which screens of a proposal hold
/// variations reads them through this one check.
pub(crate) fn variation_text(
    core: &crate::CoreState,
    entry: &Entry,
) -> Result<Option<String>, WorkbenchError> {
    let (Some(digest), DocumentKind::Design) =
        (&entry.after_digest, files::kind(&entry.relative_path))
    else {
        return Ok(None);
    };
    let (text, _) =
        super::views::design_text(crate::review::read_object(core.directory(), digest)?)?;
    Ok(holds_variations(&text).then_some(text))
}

/// Refuses accepting proposal `proposal_id` with `entries` as it stands while it holds
/// alternatives of a Variations request (REQ-230.4): accepted from the change card, all three
/// would land in the design, so only Keep this decides. The version Keep this re-derives holds no
/// markup and is accepted as any result. Reads the proposal's first design request through the
/// read pool, then the after objects of its design entries with nothing held.
///
/// Errors: `Conflict` with [`CHOOSE_ONE_ALTERNATIVE`]; `RecoveryRequired` for a retained object
/// that fails verification.
pub(crate) fn require_one_alternative(
    core: &crate::CoreState,
    proposal_id: &str,
    entries: &[Entry],
) -> Result<(), WorkbenchError> {
    use rusqlite::OptionalExtension;
    let action: Option<String> = core
        .reads()?
        .query_row(
            &format!(
                "SELECT dr.action FROM proposals p
                 JOIN design_requests dr ON dr.message_id={}
                 WHERE p.id=?1",
                super::results::FIRST_REQUEST
            ),
            [proposal_id],
            |row| row.get(0),
        )
        .optional()?;
    let asked = action
        .map(|action| super::requests::DesignAction::from_stored(&action))
        .transpose()?
        == Some(super::requests::DesignAction::Variations);
    if !asked {
        return Ok(());
    }
    for entry in entries {
        if variation_text(core, entry)?.is_some() {
            return Err(WorkbenchError::Conflict(format!(
                "{CHOOSE_ONE_ALTERNATIVE}."
            )));
        }
    }
    Ok(())
}

/// How a result shows variations: whether its request asked for them and its after side for
/// `entry` holds them. A proposal that revises one whose same screen held variations while it
/// holds none is the version Keep this left, an ordinary result.
pub(crate) fn result_variation(
    core: &crate::CoreState,
    connection: &rusqlite::Connection,
    asked: bool,
    predecessor_id: Option<&str>,
    entry: &Entry,
) -> Result<ResultVariation, WorkbenchError> {
    if !asked {
        return Ok(ResultVariation::Ordinary);
    }
    let holds = |entry: &Entry| Ok::<_, WorkbenchError>(variation_text(core, entry)?.is_some());
    if holds(entry)? {
        return Ok(ResultVariation::Variations);
    }
    if let Some(predecessor) = predecessor_id {
        let (_, entries) = proposal_record(connection, predecessor)?;
        if let Some(earlier) = entries
            .iter()
            .find(|earlier| earlier.relative_path == entry.relative_path)
            && holds(earlier)?
        {
            return Ok(ResultVariation::Ordinary);
        }
    }
    Ok(ResultVariation::NoVariationsFound)
}

/// What Keep this left (REQ-230.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum KeptVariation {
    /// The re-derived proposal `proposal_id` was accepted, as Keep accepts a result.
    Kept { proposal_id: String },
    /// The re-derived proposal also changes other files, or a file changed since it was made, so
    /// it waits for the change card's review, as Keep does then (design §18, D35, D54).
    Review { proposal_id: String },
}

impl Workbench {
    /// Keep this on a variation result (REQ-230.4, D36): rewrites the agent's private copy of the
    /// screen to alternative `variant` (1–3) with the wrapper and the variation markers removed,
    /// publishes the re-derived proposal (the same entries with that file's new after bytes, a
    /// new version that names `proposal_id` as its predecessor) and, when it changes only that
    /// screen and no file changed since, accepts it with the existing acceptance. Starts no agent
    /// turn. `group_digest` binds the decision to the version the person saw.
    ///
    /// Errors: `InvalidInput` for a variant other than 1–3 or a proposal without exactly one
    /// screen holding variations; `NotFound` for an unknown proposal; `Conflict` while a turn of
    /// the discussion runs or waits ("still cooking"), for a
    /// proposal that is no longer the current pending one, is not this device's agent's or
    /// whose copy no longer holds it, and every refusal of the acceptance (the re-derived
    /// proposal then stays pending).
    pub fn keep_design_variation(
        &self,
        proposal_id: &str,
        group_digest: &str,
        variant: u8,
    ) -> Result<KeptVariation, WorkbenchError> {
        let index = variant_index(variant)?;
        let (summary, entries) = proposal_record(&*self.core.reads()?, proposal_id)?;
        if summary.group_digest != group_digest || summary.status != ProposalStatus::Pending {
            return Err(WorkbenchError::Conflict(
                "This result changed. Look at it again.".into(),
            ));
        }
        let ProposalOrigin::LocalRun { run_id } = &summary.origin else {
            return Err(WorkbenchError::Conflict(
                "Only your agent’s variations can be kept here.".into(),
            ));
        };
        super::results::require_settled(&*self.core.reads()?, &summary.conversation_id)?;
        let (entry, text) = self.variation_entry(&entries)?;
        let map = SourceMap::parse(&text)
            .map_err(|error| WorkbenchError::InvalidInput(error.to_string()))?;
        let VariationShape::Variations(variations) = check(&map) else {
            unreachable!("the entry was chosen for its variations");
        };
        let kept = variations.kept(&map, index);
        let after_digest = files::digest(kept.as_bytes());
        let context_id = self.agent_run(run_id)?.context_id;
        let path = SpecPath::parse(&entry.relative_path)?;
        let Some(expected) = &entry.after_digest else {
            unreachable!("an entry holding variations has after bytes");
        };
        self.core
            .objects()
            .install(&after_digest, kept.as_bytes())?;
        // The copy changes in this one file, so deriving it again gives these entries.
        let revised: Vec<Entry> = entries
            .iter()
            .map(|other| {
                let mut other = other.clone();
                if other.relative_path == entry.relative_path {
                    other.after_digest = Some(after_digest.clone());
                }
                other
            })
            .collect();
        let revision = crate::review::publish_kept_variation(
            &self.core,
            proposal_id,
            &context_id,
            crate::review::KeptCopyFile {
                path,
                expected: expected.clone(),
                bytes: kept.as_bytes(),
            },
            revised,
        )?;
        let root = self.core.specification_root(&summary.specification_id)?;
        let mut changed_since = false;
        for other in &entries {
            let path = SpecPath::parse(&other.relative_path)?;
            if super::results::current_digest(&root, &path, &Cancellation::new())?
                != other.before_digest
            {
                changed_since = true;
                break;
            }
        }
        if entries.len() > 1 || changed_since {
            return Ok(KeptVariation::Review {
                proposal_id: revision.proposal_id,
            });
        }
        self.accept_proposal(
            &revision.proposal_id,
            &revision.group_digest,
            &revision.base_revision,
        )?;
        Ok(KeptVariation::Kept {
            proposal_id: revision.proposal_id,
        })
    }

    /// The one design entry of a proposal whose after side holds variations, with that text.
    fn variation_entry<'e>(
        &self,
        entries: &'e [Entry],
    ) -> Result<(&'e Entry, String), WorkbenchError> {
        let mut found = None;
        for entry in entries {
            if let Some(text) = variation_text(&self.core, entry)? {
                if found.is_some() {
                    return Err(WorkbenchError::InvalidInput(
                        "This result holds variations on more than one screen.".into(),
                    ));
                }
                found = Some((entry, text));
            }
        }
        found.ok_or_else(|| WorkbenchError::InvalidInput(format!("{NO_VARIATIONS_FOUND}.")))
    }
}

#[cfg(test)]
#[path = "variations_tests.rs"]
mod tests;
