//! Codex agent-message items and their phases (`commentary`, `final_answer`): the streamed
//! preview and the one completed final answer, which decodes into the neutral
//! [`CompletedOutput`].
use crate::WorkbenchError;
#[cfg(test)]
use crate::agent::output::CompletedOutput;
use crate::agent::output::{ANSWER_LIMIT, FINAL_LIMIT, preview};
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
            .find_map(|item| preview::answer(&item.text).filter(|text| !text.is_empty()))
        {
            return answer;
        }

        let commentary = self
            .order
            .iter()
            .filter_map(|id| self.items.get(id))
            .filter(|item| item.phase.as_deref() == Some("commentary"))
            .filter_map(|item| {
                // The provider may apply the final-output schema to commentary too.
                if item.text.trim_start().starts_with('{') {
                    preview::answer(&item.text)
                } else {
                    Some(item.text.clone())
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        if commentary.is_empty() {
            "Preparing response and suggested changes…".into()
        } else {
            commentary
        }
    }
    /// Call only for the matching successfully completed turn, after request/turn validation.
    pub fn finish_for(
        &self,
        creation: bool,
    ) -> Result<crate::agent::output::FinalOutput, WorkbenchError> {
        let id=self.final_id.as_ref().ok_or_else(||unavailable("The provider completed without an explicit final_answer item. Unknown-phase content remains provisional."))?;
        let item = self
            .items
            .get(id)
            .ok_or_else(|| unavailable("The final provider item is unavailable."))?;
        crate::agent::output::FinalOutput::parse(&item.text, creation)
    }

    #[cfg(test)]
    pub fn finish(&self) -> Result<CompletedOutput, WorkbenchError> {
        match self.finish_for(false)? {
            crate::agent::output::FinalOutput::Edits(output) => Ok(output),
            crate::agent::output::FinalOutput::Creation(_) => unreachable!(),
        }
    }
}
