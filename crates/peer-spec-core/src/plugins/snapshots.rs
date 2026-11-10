//! Private request-time viewer images. Context records retain immutable objects; the agent's
//! authenticated look tool can read only snapshots frozen in its own run's capture. Images are
//! never ordinary message attachments and never enter the prompt automatically.
use crate::{CaptureResult, CoreState, WorkbenchError};
use serde::{Deserialize, Serialize};

/// Largest saved viewer image; base64 stays within 4 MiB for native MCP delivery.
pub const MAXIMUM_VIEWER_SNAPSHOT_BYTES: usize = 3 * 1024 * 1024;

/// Explicit outcome of capturing the viewer when a person submits a request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum ViewerSnapshot {
    Captured {
        snapshot_id: String,
        digest: String,
        media_type: String,
        bytes: u64,
        width: u32,
        height: u32,
        recorded_at_ms: u64,
    },
    Unavailable {
        reason: String,
    },
}

/// Adds optional request snapshot provenance to existing viewed-image evidence. Existing rows
/// remain design looks. Older builds must refuse: their sweep would not retain viewer images.
pub(crate) fn upgrade_to_53(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch("ALTER TABLE agent_looks ADD COLUMN snapshot_id TEXT;")?;
    Ok(())
}

pub(crate) fn retain(
    core: &CoreState,
    result: CaptureResult,
) -> Result<ViewerSnapshot, WorkbenchError> {
    let bytes = match result {
        CaptureResult::Captured(bytes) => bytes,
        CaptureResult::Failed(reason) => {
            return Ok(ViewerSnapshot::Unavailable {
                reason: reason.chars().take(500).collect(),
            });
        }
    };
    let checked = crate::design::requests::inspect_picture(1, "viewer", &bytes);
    let candidate = match checked {
        Ok(candidate) if bytes.len() <= MAXIMUM_VIEWER_SNAPSHOT_BYTES => candidate,
        Ok(_) => {
            return Ok(ViewerSnapshot::Unavailable {
                reason: "The viewer image exceeds the 3 MiB inspection limit.".into(),
            });
        }
        Err(error) => {
            return Ok(ViewerSnapshot::Unavailable {
                reason: error.to_string(),
            });
        }
    };
    let Some((width, height)) = candidate.size else {
        return Err(WorkbenchError::InvalidInput(
            "The viewer capture is not an image.".into(),
        ));
    };
    core.objects().install(&candidate.digest, &bytes)?;
    let recorded_at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| {
            WorkbenchError::Unavailable("The system clock precedes the Unix epoch.".into())
        })?
        .as_millis() as u64;
    Ok(ViewerSnapshot::Captured {
        snapshot_id: uuid::Uuid::new_v4().to_string(),
        digest: candidate.digest,
        media_type: candidate.media_type.to_owned(),
        bytes: bytes.len() as u64,
        width,
        height,
        recorded_at_ms,
    })
}
