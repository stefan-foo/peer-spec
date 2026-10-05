//! Native skill discovery and draft validation run as cancellable core operations; a native owner
//! cancels them with `cancel_operation` when its composer closes or its request becomes stale.
use crate::{Workbench, WorkbenchError};
use peer_spec_core::{Lane, agent::skills as core};

/// One selectable skill preserves its origin, exact path and core-produced draft mention.
#[derive(uniffi::Record)]
pub struct AgentSkill {
    pub name: String,
    pub description: String,
    pub path: String,
    pub origin: String,
    pub is_project: bool,
    pub mention: String,
}

/// Available skills and individual discovery failures are presented together.
#[derive(uniffi::Record)]
pub struct SkillCatalog {
    pub skills: Vec<AgentSkill>,
    pub diagnostics: Vec<String>,
}

impl From<core::SkillCatalog> for SkillCatalog {
    fn from(value: core::SkillCatalog) -> Self {
        Self {
            skills: value
                .skills
                .into_iter()
                .map(|skill| AgentSkill {
                    name: skill.name,
                    description: skill.description,
                    path: skill.path,
                    origin: skill.origin,
                    is_project: skill.is_project,
                    mention: skill.mention,
                })
                .collect(),
            diagnostics: value.diagnostics,
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Discovers local provider metadata without starting a model turn; cancellation owns the child lifetime.
    pub async fn discover_skills(
        &self,
        operation_id: String,
        specification_id: String,
    ) -> Result<SkillCatalog, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |signal| {
                inner.discover_skills(&specification_id, &signal)
            })
            .await?
            .into())
    }

    /// Rejects changed or unavailable explicit selections before the native composer submits a message.
    pub async fn validate_skill_mentions(
        &self,
        operation_id: String,
        specification_id: String,
        body: String,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        self.run_operation(Lane::External, operation_id, move |signal| {
            inner.validate_skill_mentions(&specification_id, &body, &signal)
        })
        .await
    }
}
