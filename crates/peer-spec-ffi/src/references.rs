//! Click-time file citation resolution; native clients own navigation and editor launching.
use crate::{Workbench, WorkbenchError, dispatch};
use peer_spec_core::{Cancellation, references::ReferenceTarget as CoreTarget};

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
    External {
        path: String,
        line: u32,
    },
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
        dispatch(Cancellation::new(), move |cancellation| {
            Ok(
                match inner.resolve_reference(&specification_id, &reference, &cancellation)? {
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
                    CoreTarget::External { path, line } => ReferenceTarget::External { path, line },
                },
            )
        })?
        .await
    }
}
