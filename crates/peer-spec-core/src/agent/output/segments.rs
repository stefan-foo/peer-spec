//! The agent's text of one turn as the separate messages it wrote, in stream order (SPEC-034 D5).
//! Only the last message is the turn's answer; every earlier one becomes a commentary work step
//! once a later message has text, so the turn's last message is never recorded as commentary.
//! Providers decide where one message ends and the next begins and name each by a key; this owns
//! the order, the answer selection, the size bound and the commentary steps with their place
//! among the turn's other work steps.
use super::{FINAL_LIMIT, preview::text as preview_text};
use crate::WorkbenchError;
use crate::agent::work_steps::{
    FileEdits, PositionedStep, RunWorkStepKind, StepUpdate, observed_at,
};
use crate::agent::{ProviderKind, ProvisionalStep, unavailable};
use std::time::SystemTime;

/// One turn's text messages. A message that is only whitespace is neither an answer nor
/// commentary.
pub(in crate::agent) struct TextSegments {
    provider: ProviderKind,
    parts: Vec<Part>,
    length: usize,
}

struct Part {
    key: String,
    text: String,
    /// Where the message's commentary step goes in the turn's work steps: the number of steps
    /// recorded when the message began, plus the commentary steps of earlier messages inserted
    /// since. It settles only after the work that followed it was recorded.
    position: usize,
    started_at: SystemTime,
    /// The text changed since it was last recorded as commentary (or never was).
    unrecorded: bool,
    /// Its commentary step is among the work steps, so a change updates it where it is.
    inserted: bool,
}

impl TextSegments {
    pub(in crate::agent) fn new(provider: ProviderKind) -> Self {
        Self {
            provider,
            parts: Vec::new(),
            length: 0,
        }
    }

    /// Appends `delta` to the message `key`, a new last message when the key is new; `steps` is
    /// the number of work steps the turn has recorded, where a new message's commentary goes.
    /// Returns the commentary steps this settles with their positions for
    /// [`TurnWorkSteps::insert`](crate::agent::work_steps::TurnWorkSteps::insert): earlier
    /// messages once a later one has text.
    pub(in crate::agent) fn append(
        &mut self,
        key: &str,
        delta: &str,
        steps: usize,
    ) -> Result<Vec<PositionedStep>, WorkbenchError> {
        if delta.is_empty() {
            return Ok(Vec::new());
        }
        self.bound(delta.len())?;
        let part = self.part(key, steps);
        part.text.push_str(delta);
        part.unrecorded = true;
        self.length += delta.len();
        Ok(self.commentary())
    }

    /// Replaces the message `key` with its full text, which a provider reports when the message
    /// ends; an already recorded commentary step is updated to it. `steps` is as for
    /// [`Self::append`].
    pub(in crate::agent) fn replace(
        &mut self,
        key: &str,
        text: &str,
        steps: usize,
    ) -> Result<Vec<PositionedStep>, WorkbenchError> {
        let part = self.part(key, steps);
        let previous = part.text.len();
        if part.text != text {
            text.clone_into(&mut part.text);
            part.unrecorded = true;
        }
        self.length = self.length - previous + text.len();
        self.bound(0)?;
        Ok(self.commentary())
    }

    /// The text received so far, in bytes.
    pub(in crate::agent) fn length(&self) -> usize {
        self.length
    }

    /// The turn's answer: its last message with text, or empty when it wrote none.
    pub(in crate::agent) fn answer(&self) -> &str {
        self.last()
            .map_or("", |index| self.parts[index].text.as_str())
    }

    /// Where the answer so far stands among the work steps, and the step it becomes if a later
    /// message follows.
    pub(in crate::agent) fn answer_step(&self) -> Option<ProvisionalStep> {
        self.last().map(|index| ProvisionalStep {
            id: self.step_id(index),
            position: self.parts[index].position,
            started_at: observed_at(self.parts[index].started_at).ok(),
            html: None,
        })
    }

    fn step_id(&self, index: usize) -> String {
        format!("{}-text-{}", self.provider.id(), self.parts[index].key)
    }

    fn part(&mut self, key: &str, steps: usize) -> &mut Part {
        // Text nearly always continues the last message.
        let index = match self.parts.iter().rposition(|part| part.key == key) {
            Some(index) => index,
            None => {
                self.parts.push(Part {
                    key: key.to_owned(),
                    text: String::new(),
                    position: steps,
                    started_at: SystemTime::now(),
                    unrecorded: false,
                    inserted: false,
                });
                self.parts.len() - 1
            }
        };
        &mut self.parts[index]
    }

    fn bound(&self, more: usize) -> Result<(), WorkbenchError> {
        if self.length.saturating_add(more) > FINAL_LIMIT {
            return Err(unavailable(&format!(
                "{}'s answer exceeded 6 MiB.",
                self.provider.display_name()
            )));
        }
        Ok(())
    }

    fn last(&self) -> Option<usize> {
        self.parts
            .iter()
            .rposition(|part| !part.text.trim().is_empty())
    }

    /// Commentary steps for the changed messages before the last one with text, with their
    /// positions. App metadata is supplied independently through a tool.
    fn commentary(&mut self) -> Vec<PositionedStep> {
        let Some(last) = self.last() else {
            return Vec::new();
        };
        let mut steps = Vec::new();
        for index in 0..last {
            let id = self.step_id(index);
            let part = &mut self.parts[index];
            if !part.unrecorded {
                continue;
            }
            part.unrecorded = false;
            let Some(update) = commentary_step(id, &part.text) else {
                continue;
            };
            steps.push(PositionedStep {
                position: part.position,
                started_at: part.started_at,
                update,
            });
            if !std::mem::replace(&mut part.inserted, true) {
                // The new step moves every later message's place by one.
                for later in &mut self.parts[index + 1..] {
                    later.position += 1;
                }
            }
        }
        steps
    }
}

/// The commentary step of an agent message that is not the turn's answer: begun and ended at
/// once, its ordinary text as the detail. A message that is only whitespace has
/// none.
pub(in crate::agent) fn commentary_step(id: String, text: &str) -> Option<StepUpdate> {
    let text = preview_text(text).trim();
    (!text.is_empty()).then(|| StepUpdate {
        id,
        kind: RunWorkStepKind::Commentary,
        label: "Agent message".into(),
        detail: Some(text.to_owned()),
        started: true,
        ended: true,
        append_detail: false,
        subagents: None,
        parent: None,
        edits: FileEdits::None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(steps: &[PositionedStep]) -> Vec<&str> {
        steps
            .iter()
            .map(|step| step.update.detail.as_deref().unwrap())
            .collect()
    }

    fn text() -> TextSegments {
        TextSegments::new(ProviderKind::OpenCode)
    }

    #[test]
    fn earlier_messages_become_commentary_once_a_later_one_has_text() {
        let mut text = text();
        assert!(text.append("1", "Now check", 0).unwrap().is_empty());
        assert!(text.append("1", " the variant.", 0).unwrap().is_empty());
        // A message that is only whitespace settles nothing and is never commentary.
        assert!(text.append("2", "\n ", 1).unwrap().is_empty());
        let steps = text.append("3", "I refined", 2).unwrap();
        assert_eq!(details(&steps), ["Now check the variant."]);
        assert_eq!(steps[0].update.id, "opencode-text-1");
        assert_eq!(steps[0].update.kind, RunWorkStepKind::Commentary);
        assert!(steps[0].update.started && steps[0].update.ended);
        assert!(text.append("3", " the room.", 2).unwrap().is_empty());
        // Earlier messages are retained as commentary; only the newest remains provisional.
        assert_eq!(text.answer(), "I refined the room.");
    }

    /// Commentary settles after the work that followed it, so it goes in where its message
    /// began, and each inserted step moves the later messages' places.
    #[test]
    fn commentary_goes_in_where_its_message_began() {
        let mut text = text();
        text.append("1", "Reading the plan.", 0).unwrap();
        // One step (a read) was recorded before the second message began: [read].
        let steps = text.append("2", "Then the room.", 1).unwrap();
        assert_eq!(steps[0].position, 0);
        // [first, read]; two more steps follow before the third message begins:
        // [first, read, x, y]. The second message goes in after the read, before x.
        let steps = text.append("3", "Done.", 4).unwrap();
        assert_eq!(details(&steps), ["Then the room."]);
        assert_eq!(steps[0].position, 2);
        assert_eq!(text.answer_step().unwrap().position, 5);
        // An update of an inserted step keeps its place: [first, read, second, x, y].
        let steps = text.replace("1", "Reading the plan first.", 5).unwrap();
        assert_eq!(details(&steps), ["Reading the plan first."]);
        assert_eq!(steps[0].position, 0);
        assert_eq!(text.append("4", "More.", 5).unwrap()[0].position, 5);
    }

    /// The current message is already shown where its commentary step goes in later.
    #[test]
    fn the_answer_stands_where_it_would_settle() {
        let mut text = text();
        assert_eq!(text.answer_step(), None);
        text.append("1", "Reading.", 1).unwrap();
        let shown = text.answer_step().unwrap();
        let settled = text.append("2", "Done.", 3).unwrap();
        assert_eq!(shown.id, settled[0].update.id);
        assert_eq!(shown.position, settled[0].position);
    }

    #[test]
    fn a_single_message_is_the_answer_and_never_commentary() {
        let mut text = text();
        assert!(text.append("1", "Done.", 0).unwrap().is_empty());
        assert!(text.replace("1", "Done!", 0).unwrap().is_empty());
        assert_eq!(text.answer(), "Done!");
        assert_eq!(self::text().answer(), "");
    }

    #[test]
    fn a_replaced_earlier_message_updates_its_commentary_and_preserves_comments() {
        let mut text = text();
        text.append("a", "Reading\n<!-- peer-spec\nreply: Yes\n-->", 0)
            .unwrap();
        let steps = text
            .append("b", "Answer\n<!-- peer-spec\nreply: Yes\n-->", 0)
            .unwrap();
        assert_eq!(
            details(&steps),
            ["Reading\n<!-- peer-spec\nreply: Yes\n-->"]
        );
        let steps = text.replace("a", "Reading it first.", 1).unwrap();
        assert_eq!(details(&steps), ["Reading it first."]);
        assert_eq!(steps[0].update.id, "opencode-text-a");
        assert!(text.answer().starts_with("Answer\n<!-- peer-spec"));
    }

    #[test]
    fn the_text_is_bounded() {
        let mut text = text();
        text.append("1", &"a".repeat(FINAL_LIMIT), 0).unwrap();
        let error = text.append("2", "b", 0).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("OpenCode's answer exceeded 6 MiB.")
        );
        assert_eq!(text.length(), FINAL_LIMIT);
    }
}
