//! Native skill discovery and draft validation share explicit request cancellation with the core.
use crate::{Workbench, WorkbenchError, dispatch};
use peer_spec_core::{Cancellation, agent::skills as core};
use std::sync::Arc;

/// A native owner cancels discovery when its composer closes or its request becomes stale.
#[derive(uniffi::Object)]
pub struct OperationCancellation {
    pub(crate) inner: Cancellation,
}

#[uniffi::export]
impl OperationCancellation {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Cancellation::new(),
        })
    }

    /// Requests cancellation at the next transport or filesystem checkpoint.
    pub fn cancel(&self) {
        self.inner.cancel();
    }
}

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
        specification_id: String,
        cancellation: Arc<OperationCancellation>,
    ) -> Result<SkillCatalog, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(cancellation.inner.clone(), move |signal| {
            Ok(inner.discover_skills(&specification_id, &signal)?)
        })?
        .await?
        .into())
    }

    /// Rejects changed or unavailable explicit selections before the native composer submits a message.
    pub async fn validate_skill_mentions(
        &self,
        specification_id: String,
        body: String,
        cancellation: Arc<OperationCancellation>,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(cancellation.inner.clone(), move |signal| {
            Ok(inner.validate_skill_mentions(&specification_id, &body, &signal)?)
        })?
        .await
    }
}
