//! Test-only `Workbench` shortcuts for state the interfaces reach through other commands.
use crate::agent::{AgentActionIntent, AgentRun};
use crate::{Workbench, WorkbenchError};

impl Workbench {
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
}
