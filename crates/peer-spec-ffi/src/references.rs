//! Click-time file citation resolution; native clients own navigation and editor launching.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{
    Lane, conversations::DiscussionOwner, references::ReferenceTarget as CoreTarget,
};

/// A current, checked text location for internal reveal or an explicit external editor launch.
#[derive(uniffi::Enum)]
pub enum ReferenceTarget {
    Specification {
        specification_id: String,
        relative_path: String,
        revision: String,
        start_utf8: u64,
        end_utf8: u64,
    },
    /// A repository text file to open in the user's editor at `line`.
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
            Ok(
                match inner.resolve_reference(
                    &DiscussionOwner::specification(specification_id),
                    &reference,
                    &cancellation,
                )? {
                    CoreTarget::Specification {
                        specification_id,
                        relative_path,
                        revision,
                        start_utf8,
                        end_utf8,
                    } => ReferenceTarget::Specification {
                        specification_id,
                        relative_path,
                        revision,
                        start_utf8,
                        end_utf8,
                    },
                    CoreTarget::OpenInEditor { path, line } => {
                        ReferenceTarget::OpenInEditor { path, line }
                    }
                    CoreTarget::RevealOnly { path } => ReferenceTarget::RevealOnly { path },
                },
            )
        })
        .await
    }
}
