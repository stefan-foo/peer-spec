//! Click-time file citation resolution; native clients own navigation and editor launching.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{
    Lane, conversations::DiscussionOwner, references::ReferenceTarget as CoreTarget,
};

/// A checked file destination for internal reveal, an external open or Finder-only disclosure.
#[derive(uniffi::Enum)]
pub enum ReferenceTarget {
    Specification {
        specification_id: String,
        relative_path: String,
        revision: String,
        start_utf8: u64,
        end_utf8: u64,
    },
    /// A repository text citation or inventory document to open externally at `line`.
    OpenInEditor { path: String, line: u32 },
    /// An executable or launcher file; reveal it in the file manager, never open it.
    RevealOnly { path: String },
}

#[uniffi::export]
impl Workbench {
    /// Resolves only after a user click, with bounded work and cancellation on request disposal.
    pub async fn resolve_reference(
        &self,
        specification_id: String,
        reference: String,
    ) -> Result<ReferenceTarget, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |cancellation| {
            Ok(inner
                .resolve_reference(
                    &DiscussionOwner::specification(specification_id),
                    &reference,
                    &cancellation,
                )?
                .into())
        })
        .await
    }

    /// Checks a selected inventory document at click time using the shared opening policy.
    /// A reveal-only launcher must never be opened, regardless of the selected application.
    pub async fn resolve_document_reference(
        &self,
        specification_id: String,
        relative_path: String,
    ) -> Result<ReferenceTarget, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |cancellation| {
            Ok(inner
                .resolve_document_reference(&specification_id, &relative_path, &cancellation)?
                .into())
        })
        .await
    }
}

impl From<CoreTarget> for ReferenceTarget {
    fn from(target: CoreTarget) -> Self {
        match target {
            CoreTarget::Specification {
                specification_id,
                relative_path,
                revision,
                start_utf8,
                end_utf8,
            } => Self::Specification {
                specification_id,
                relative_path,
                revision,
                start_utf8,
                end_utf8,
            },
            CoreTarget::OpenInEditor { path, line } => Self::OpenInEditor { path, line },
            CoreTarget::RevealOnly { path } => Self::RevealOnly { path },
        }
    }
}
