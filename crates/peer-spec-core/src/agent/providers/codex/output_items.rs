//! Codex agent-message items and their phases (`commentary`, `final_answer`): the streamed
//! preview and the one completed final answer, which decodes into the neutral
//! [`FinalOutput`](crate::agent::output::FinalOutput): plain Markdown, or a reconciliation turn's
//! JSON (SPEC-026 D1).
use crate::WorkbenchError;
use crate::agent::output::{ANSWER_LIMIT, FINAL_LIMIT, FinalOutput, preview};
use crate::agent::unavailable;
use serde_json::Value;
use std::collections::HashMap;

/// Known commentary and final-answer phases expose provisional text while streaming. Unknown
/// phases stay private; only a completed final item and successful turn can publish a result.
#[derive(Default)]
pub(in crate::agent) struct OutputStream {
    items: HashMap<String, OutputItem>,
    order: Vec<String>,
    final_id: Option<String>,
}
/// Each message item's phase is supplied by the provider; missing phase never implies final output.
#[derive(Default)]
struct OutputItem {
    phase: Option<String>,
    text: String,
    completed: bool,
}
impl OutputStream {
    pub fn started(&mut self, item: &Value) -> Result<(), WorkbenchError> {
        self.item(item, false)
    }
    pub fn completed(&mut self, item: &Value) -> Result<(), WorkbenchError> {
        self.item(item, true)
    }
    fn item(&mut self, item: &Value, completed: bool) -> Result<(), WorkbenchError> {
        let id = item["id"]
            .as_str()
            .ok_or_else(|| unavailable("Agent message item identity is missing."))?;
        let phase = item["phase"].as_str();
        let text = item["text"]
            .as_str()
            .ok_or_else(|| unavailable("Agent message text is missing."))?;
        let entry = self.entry(id)?;
        if entry.completed && (entry.text != text || entry.phase.as_deref() != phase) {
            return Err(unavailable(
                "A completed provider item was replayed with different content.",
            ));
        }
        if let (Some(previous), Some(current)) = (entry.phase.as_deref(), phase)
            && previous != current
        {
            return Err(unavailable("An agent message changed its declared phase."));
        }
        entry.phase = phase.map(str::to_owned);
        entry.text = text.into();
        entry.completed = completed;
        if completed
            && phase == Some("final_answer")
            && self
                .final_id
                .as_deref()
                .is_some_and(|previous| previous != id)
        {
            return Err(unavailable(
                "The provider completed more than one final answer.",
            ));
        }
        if completed && phase == Some("final_answer") {
            self.final_id = Some(id.into());
        }
        self.check_size()
    }
    fn entry(&mut self, id: &str) -> Result<&mut OutputItem, WorkbenchError> {
        if id.is_empty() || id.len() > 1024 {
            return Err(unavailable("Invalid provider output item identity."));
        }
        if !self.items.contains_key(id) {
            if self.items.len() >= 2000 {
                return Err(unavailable("The provider exceeded 2,000 output items."));
            }
            self.order.push(id.into());
        }
        Ok(self.items.entry(id.into()).or_default())
    }
    pub fn delta(&mut self, id: &str, delta: &str) -> Result<(), WorkbenchError> {
        let entry = self.entry(id)?;
        if entry.completed {
            return Err(unavailable(
                "The provider appended to a completed output item.",
            ));
        }
        entry.text.push_str(delta);
        self.check_size()
    }
    fn check_size(&self) -> Result<(), WorkbenchError> {
        let total: usize = self.items.values().map(|item| item.text.len()).sum();
        if total > FINAL_LIMIT + ANSWER_LIMIT {
            return Err(unavailable(
                "Provider output exceeded its bounded result size.",
            ));
        }
        if self
            .items
            .values()
            .filter(|item| item.phase.as_deref() == Some("commentary"))
            .map(|item| item.text.len())
            .sum::<usize>()
            > ANSWER_LIMIT
        {
            return Err(unavailable("Provider commentary exceeded 256 KiB."));
        }
        Ok(())
    }
    pub fn provisional(&self) -> String {
        if let Some(answer) = self
            .order
            .iter()
            .filter_map(|id| self.items.get(id))
            .filter(|item| item.phase.as_deref() == Some("final_answer"))
            .map(|item| preview::without_trailer(&item.text))
            .find(|text| !text.is_empty())
        {
            return answer.to_owned();
        }

        let commentary = self
            .order
            .iter()
            .filter_map(|id| self.items.get(id))
            .filter(|item| item.phase.as_deref() == Some("commentary"))
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        if commentary.is_empty() {
            "Preparing response and suggested changes…".into()
        } else {
            commentary
        }
    }
    /// What a turn that ended without an answer keeps as its partial answer: the final answer
    /// it began, else its last unfinished commentary, without a trailer. Completed commentary is
    /// in the turn's work steps (SPEC-034 D5), so it is not repeated here; empty when nothing is
    /// left.
    pub fn partial(&self) -> String {
        let items = || self.order.iter().filter_map(|id| self.items.get(id));
        items()
            .filter(|item| item.phase.as_deref() == Some("final_answer"))
            .map(|item| preview::without_trailer(&item.text))
            .find(|text| !text.is_empty())
            .or_else(|| {
                items()
                    .filter(|item| item.phase.as_deref() == Some("commentary") && !item.completed)
                    .map(|item| preview::without_trailer(&item.text))
                    .rfind(|text| !text.is_empty())
            })
            .unwrap_or_default()
            .to_owned()
    }

    /// Call only for the matching successfully completed turn, after request/turn validation.
    pub fn finish_for(&self, reconciliation: bool) -> Result<FinalOutput, WorkbenchError> {
        let id=self.final_id.as_ref().ok_or_else(||unavailable("The provider completed without an explicit final_answer item. Unknown-phase content remains provisional."))?;
        let item = self
            .items
            .get(id)
            .ok_or_else(|| unavailable("The final provider item is unavailable."))?;
        FinalOutput::parse(&item.text, reconciliation)
    }

    #[cfg(test)]
    pub fn finish(&self) -> Result<FinalOutput, WorkbenchError> {
        self.finish_for(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// SPEC-034 D5: a turn ended without an answer keeps the final answer it began, else only its
    /// unfinished commentary; completed commentary is already a work step.
    #[test]
    fn the_partial_answer_leaves_completed_commentary_to_the_steps() {
        let mut stream = OutputStream::default();
        let item = |id: &str, phase: &str, text: &str| {
            json!({"id":id,"type":"agentMessage","phase":phase,"text":text})
        };
        stream.completed(&item("c1", "commentary", "Reading.")).unwrap();
        assert_eq!(stream.partial(), "");
        stream.started(&item("c2", "commentary", "")).unwrap();
        stream.delta("c2", "Now the room").unwrap();
        assert_eq!(stream.partial(), "Now the room");
        stream.started(&item("f", "final_answer", "")).unwrap();
        stream.delta("f", "Done\n<!-- peer").unwrap();
        assert_eq!(stream.partial(), "Done");
    }
}
