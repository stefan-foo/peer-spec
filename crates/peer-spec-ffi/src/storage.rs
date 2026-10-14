//! Native async boundary for Rust-owned storage measurement and explicit cleanup.
use crate::{Workbench, WorkbenchError};
use peer_spec_core::{Lane, storage_maintenance as core};

/// Identifies the fixed app-owned storage groups shown in settings.
#[derive(uniffi::Enum)]
pub enum StorageCategory {
    AgentRuns,
    AgentWorkspaces,
    TemporaryFiles,
    SavedHistory,
    Database,
    Worktrees,
    Other,
}

/// File lengths and removable/retained counts for one storage group.
#[derive(uniffi::Record)]
pub struct StorageUsageRow {
    pub category: StorageCategory,
    pub bytes: u64,
    pub reclaimable_bytes: u64,
    pub removable_items: u64,
    pub retained_items: u64,
}

/// Independent inventory of the selected workbench's data directory.
#[derive(uniffi::Record)]
pub struct StorageUsage {
    pub rows: Vec<StorageUsageRow>,
    pub total_bytes: u64,
    pub reclaimable_bytes: u64,
    pub temporary_files_busy: bool,
}

/// Confirmed cleanup result with the refreshed remaining storage usage.
#[derive(uniffi::Record)]
pub struct StorageCleanupResult {
    pub removed_bytes: u64,
    pub removed_items: u64,
    pub usage: StorageUsage,
}

impl From<core::StorageUsage> for StorageUsage {
    fn from(value: core::StorageUsage) -> Self {
        Self {
            total_bytes: value.total_bytes,
            reclaimable_bytes: value.reclaimable_bytes,
            temporary_files_busy: value.temporary_files_busy,
            rows: value
                .rows
                .into_iter()
                .map(|row| StorageUsageRow {
                    category: match row.category {
                        core::StorageCategory::AgentRuns => StorageCategory::AgentRuns,
                        core::StorageCategory::AgentWorkspaces => StorageCategory::AgentWorkspaces,
                        core::StorageCategory::TemporaryFiles => StorageCategory::TemporaryFiles,
                        core::StorageCategory::SavedHistory => StorageCategory::SavedHistory,
                        core::StorageCategory::Database => StorageCategory::Database,
                        core::StorageCategory::Worktrees => StorageCategory::Worktrees,
                        core::StorageCategory::Other => StorageCategory::Other,
                    },
                    bytes: row.bytes,
                    reclaimable_bytes: row.reclaimable_bytes,
                    removable_items: row.removable_items,
                    retained_items: row.retained_items,
                })
                .collect(),
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Reads bounded file sizes on the core worker; dropping the request cancels its scan.
    pub async fn storage_usage(
        &self,
        operation_id: String,
    ) -> Result<StorageUsage, WorkbenchError> {
        let inner = self.inner.clone();
        self.run_operation(Lane::External, operation_id, move |cancellation| {
            Ok(inner.storage_usage(&cancellation)?.into())
        })
        .await
    }

    /// Explicit cleanup preserves durable records and reports partial filesystem failures.
    pub async fn clear_temporary_storage(
        &self,
        operation_id: String,
    ) -> Result<StorageCleanupResult, WorkbenchError> {
        let inner = self.inner.clone();
        self.run_operation(Lane::External, operation_id, move |cancellation| {
            let result = inner.clear_temporary_storage(&cancellation)?;
            Ok(StorageCleanupResult {
                removed_bytes: result.removed_bytes,
                removed_items: result.removed_items,
                usage: result.usage.into(),
            })
        })
        .await
    }
}
