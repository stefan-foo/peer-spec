//! Test-only `Workbench` shortcuts for state the interfaces reach through other commands.
use crate::agent::run_summaries::WORKER_RUN;
use crate::agent::{
    Access, AgentActionIntent, AgentMode, AgentRun, ProviderKind, RunContainment,
    SpecificationChanges,
};
use crate::preferences::InlineChatDefaults;
use crate::{Workbench, WorkbenchError};
use rusqlite::OptionalExtension;

/// A run of a conversation with whether a specification's Single worker executes it.
pub(crate) struct AgentRunSummary {
    pub run: AgentRun,
    pub is_worker_run: bool,
    /// Creation evidence committed with a project RequestEdit answer.
    pub creation_proposal_id: Option<String>,
}

/// SPEC-035's three levels as pairs, which tests name.
impl Access {
    /// Ask, reviewing specification changes.
    pub(crate) const REVIEW: Self = Self::new(AgentMode::Ask, SpecificationChanges::Review);
    /// Ask, applying specification changes directly.
    pub(crate) const APPLY_DIRECTLY: Self =
        Self::new(AgentMode::Ask, SpecificationChanges::ApplyDirectly);
    /// Full access, which applies specification changes directly.
    pub(crate) const FULL: Self =
        Self::new(AgentMode::FullAccess, SpecificationChanges::ApplyDirectly);
}

impl Workbench {
    /// `access` as the defaults: the mode of every provider that offers it (the test provider
    /// always asks) and the specification changes.
    pub(crate) fn save_default_access(&self, access: Access) -> Result<(), WorkbenchError> {
        for provider in ProviderKind::all() {
            if *provider != ProviderKind::Fake && provider.mode_unavailable(access.mode()).is_none()
            {
                self.save_provider_mode(*provider, access.mode())?;
            }
        }
        self.save_default_specification_changes(access.specification_changes())
    }

    /// The specification's editing queue revision (`EditingActivity::revision`), read without
    /// reconstructing the activity.
    pub(crate) fn editing_queue_revision(&self, id: &str) -> Result<i64, WorkbenchError> {
        Ok(self.writer()?.store.connection.query_row(
            "SELECT revision FROM editing_specs WHERE specification_id=?1",
            [id],
            |row| row.get(0),
        )?)
    }

    /// Queues a Request edit with the discussion's saved model choice, as a submission does.
    pub(crate) fn enqueue_editing_action(
        &self,
        conversation_id: &str,
        run_id: &str,
        message_version: i64,
        trigger_id: &str,
        refinement: Option<&str>,
        requires: Option<&str>,
    ) -> Result<AgentRun, WorkbenchError> {
        self.enqueue_editing_action_with_choice(
            conversation_id,
            run_id,
            message_version,
            trigger_id,
            refinement,
            requires,
            None,
            AgentActionIntent::RequestEdit,
        )
    }

    /// The conversation's runs, newest first and at most 100, each with whether the Single worker
    /// executes it.
    pub(crate) fn list_agent_run_summaries(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<AgentRunSummary>, WorkbenchError> {
        let reads = self.core.reads()?;
        crate::conversations::required_conversation(&reads, conversation_id)?;
        let mut query = reads.prepare(&format!(
            "SELECT r.snapshot,{WORKER_RUN},a.creation_proposal_id FROM agent_runs r LEFT JOIN agent_result_receipts a ON a.run_id=r.id WHERE r.conversation_id=?1
             ORDER BY r.ordinal DESC LIMIT 100"
        ))?;
        query
            .query_map([conversation_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?
            .map(|item| {
                let (snapshot, is_worker_run, creation_proposal_id) = item?;
                Ok(AgentRunSummary {
                    run: serde_json::from_str(&snapshot)?,
                    is_worker_run,
                    creation_proposal_id,
                })
            })
            .collect()
    }

    /// The containment record of `run_id`, `None` until its provider session opened.
    pub(crate) fn agent_run_containment(
        &self,
        run_id: &str,
    ) -> Result<Option<RunContainment>, WorkbenchError> {
        let value: Option<Option<String>> = self
            .core
            .reads()?
            .query_row(
                "SELECT containment FROM agent_runs WHERE id=?1",
                [run_id],
                |row| row.get(0),
            )
            .optional()?;
        value
            .ok_or_else(|| WorkbenchError::NotFound("Agent run is unavailable.".into()))?
            .map(|text| serde_json::from_str(&text).map_err(Into::into))
            .transpose()
    }

    /// The effective model choice of the next prompt refinement.
    pub(crate) fn effective_prompt_refinement_model(
        &self,
    ) -> Result<InlineChatDefaults, WorkbenchError> {
        let state = self.writer()?;
        crate::agent::refinement::read_settings(&state)?
            .model
            .resolve_at(&state.store)
    }
}
