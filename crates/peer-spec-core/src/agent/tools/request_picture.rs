//! Optional read of the exact image stored with a design request, using only the live turn's
//! verified immutable admission as authority. No new capture or caller-selected filesystem path.
use super::{LiveTurn, require_live_turn};
use crate::agent::{observations, persistence};
use crate::design::requests::inspect_picture;
use crate::{CoreState, WorkbenchError};
use serde_json::Value;
use std::io::Read;

pub(super) fn call(core: &CoreState, turn: &LiveTurn, arguments: &Value) -> Result<Value, String> {
    read(core, turn, arguments).map_err(|error| error.to_string())
}

fn read(core: &CoreState, turn: &LiveTurn, arguments: &Value) -> Result<Value, WorkbenchError> {
    let id = arguments
        .as_object()
        .filter(|object| object.len() == 1)
        .and_then(|object| object.get("attachment_id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= 128)
        .ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "Use the attachment_id from this design request's images.".into(),
            )
        })?;
    let (picture, attachment) = {
        let specification_id = turn.specification_id.as_deref().ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "A saved design picture requires a specification discussion.".into(),
            )
        })?;
        let reads = core.reads()?;
        require_live_turn(&reads, turn)?;
        persistence::admission(&reads, &turn.run_id)?.request_picture(specification_id, id)?
    };
    let path = crate::storage::object_path(core.directory(), &attachment.digest)?;
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            WorkbenchError::Unavailable(
                "The saved design request picture is not available on this device.".into(),
            )
        } else {
            error.into()
        }
    })?;
    file.take(crate::attachments::MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    let candidate = inspect_picture(1, &picture.screen, &bytes)?;
    let (width, height) = candidate.size.ok_or_else(|| {
        WorkbenchError::InvalidInput("The saved request picture has no image dimensions.".into())
    })?;
    if candidate.digest != attachment.digest
        || candidate.bytes != attachment.bytes
        || candidate.media_type != attachment.media_type
        || Some(width) != attachment.width
        || Some(height) != attachment.height
    {
        return Err(WorkbenchError::RecoveryRequired(
            "The saved request picture does not match its immutable attachment.".into(),
        ));
    }
    let place = picture
        .place
        .map(|place| format!(", close-up of place {place}"))
        .unwrap_or_default();
    let source = format!("Saved request picture of {}{place}", picture.screen);
    let number = observations::record(
        core,
        &turn.run_id,
        &source,
        width,
        height,
        &candidate,
        |connection| require_live_turn(connection, turn),
    )?;
    Ok(observations::result(
        &bytes,
        candidate.media_type,
        number,
        &format!("{source} at {width} × {height}"),
    ))
}
