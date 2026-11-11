//! Immutable image observations and explicit receipts from Peer Spec's own visual tools.
//! The host supplies pixels; the core validates and retains the exact returned bytes. The
//! existing `agent_looks` table names a source path or app surface in its legacy `screen_path`.
use crate::design::look::LookedPicture;
use crate::{CoreState, WorkbenchError};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::collections::HashMap;

/// A checked image and its run-local immutable observation identity.
pub(crate) struct Observation {
    pub number: i64,
    pub picture: LookedPicture,
    /// Existing extension snapshots use their own immutable ID for legacy activity records.
    snapshot_id: Option<String>,
}

/// Marks a new visual call whose successful image receipt has not been reported. Unlike old
/// records without a detail, this must never use the historical screen-path join.
pub(crate) const PENDING: &str = "Peer Spec image requested";
const RECEIPT: &str = "Peer Spec observation: ";

/// A verified host visual tool reported by a provider.
#[derive(Clone, Copy)]
pub(crate) struct Tool(super::tools::VisualTool);

impl Tool {
    pub(crate) fn mcp(server: &str, name: &str) -> Option<Self> {
        (server == super::tools::SERVER_NAME)
            .then(|| super::tools::VisualTool::named(name))
            .flatten()
            .map(Self)
    }

    pub(crate) fn claude(name: &str) -> Option<Self> {
        let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
        Self::mcp(server, tool)
    }

    pub(crate) fn acp(name: &str) -> Option<Self> {
        let (server, tool) = name.split_once('_')?;
        Self::mcp(server, tool)
    }

    pub(crate) fn acp_name(self) -> String {
        format!("{}_{}", super::tools::SERVER_NAME, self.0.name())
    }

    pub(crate) fn label(self, arguments: &Value) -> &str {
        self.0.label(arguments)
    }

    pub(crate) fn receipt(self, value: &Value) -> Option<String> {
        receipt(value)
    }
}

/// Receipt details are internal evidence, not transcript text.
pub(crate) fn is_private_detail(detail: &str) -> bool {
    detail == PENDING || detail.starts_with(RECEIPT)
}

/// Retains checked image metadata after the caller's authority check in the same transaction.
/// The object must already be installed. Returns its unique number within this run.
pub(crate) fn record(
    core: &CoreState,
    run_id: &str,
    source: &str,
    width: u32,
    height: u32,
    candidate: &crate::attachments::Candidate,
    check: impl FnOnce(&Connection) -> Result<(), WorkbenchError>,
) -> Result<i64, WorkbenchError> {
    let state = core.writer()?;
    let transaction = state.store.connection.unchecked_transaction()?;
    check(&transaction)?;
    let number = transaction.query_row(
        "INSERT INTO agent_looks(run_id,number,screen_path,width,height,digest,media_type,bytes)
         VALUES(?1,(SELECT COALESCE(MAX(number),0)+1 FROM agent_looks WHERE run_id=?1),
                ?2,?3,?4,?5,?6,?7) RETURNING number",
        params![
            run_id,
            source,
            width,
            height,
            candidate.digest,
            candidate.media_type,
            candidate.bytes as i64
        ],
        |row| row.get(0),
    )?;
    transaction.commit()?;
    super::publish_run(&state, run_id)?;
    Ok(number)
}

/// A native MCP image result with a small typed receipt. Text is included because some
/// provider adapters forward content blocks but omit MCP structured content.
pub(crate) fn result(bytes: &[u8], media_type: &str, number: i64, caption: &str) -> Value {
    with_receipt(
        [
            json!({"type":"image","mimeType":media_type,
            "data":crate::base64::encode(bytes,crate::base64::STANDARD,true)}),
            json!({"type":"text","text":caption}),
        ],
        number,
    )
}

/// Adds an observation receipt while preserving the tool's existing content order.
pub(crate) fn with_receipt([first, second]: [Value; 2], number: i64) -> Value {
    let receipt = json!({"peerspec_observation":number});
    json!({"structuredContent":receipt,"content":[first,second,
        {"type":"text","text":receipt.to_string()}]})
}

/// Reads only the bounded typed receipt, never raw image data or general tool output. Call
/// this only for a provider item already identified as a Peer Spec visual tool.
pub(crate) fn receipt(value: &Value) -> Option<String> {
    fn number(value: &Value, depth: u8) -> Option<i64> {
        if depth > 5 {
            return None;
        }
        if let Some(number) = value["peerspec_observation"].as_i64().filter(|n| *n > 0) {
            return Some(number);
        }
        if let Some(text) = value.as_str().filter(|text| text.len() <= 4096) {
            // OpenCode 1's ACP adapter joins MCP text blocks with a blank line.
            let receipt = text.rsplit_once("\n\n").map_or(text, |(_, last)| last);
            let parsed: Value = serde_json::from_str(receipt).ok()?;
            return number(&parsed, depth + 1);
        }
        if let Some(parts) = value.as_array() {
            return parts
                .iter()
                .take(16)
                .find_map(|part| number(part, depth + 1));
        }
        for key in [
            "structuredContent",
            "content",
            "result",
            "output",
            "rawOutput",
        ] {
            if let Some(found) = value.get(key).and_then(|part| number(part, depth + 1)) {
                return Some(found);
            }
        }
        if value["type"] == "text" {
            return value.get("text").and_then(|part| number(part, depth + 1));
        }
        None
    }
    number(value, 0).map(|number| format!("{RECEIPT}{number}"))
}

/// Images retained for each run, with identities independent of invocation/completion order.
pub(crate) fn run_pictures(
    connection: &Connection,
    run_ids: &[&str],
) -> Result<HashMap<String, Vec<Observation>>, WorkbenchError> {
    let mut pictures = HashMap::new();
    let mut query = connection.prepare_cached(
        "SELECT number,screen_path,width,height,digest,media_type,bytes,snapshot_id FROM agent_looks
         WHERE run_id=?1 ORDER BY number",
    )?;
    for run_id in run_ids {
        let rows = query
            .query_map([run_id], |row| {
                Ok(Observation {
                    number: row.get(0)?,
                    snapshot_id: row.get(7)?,
                    picture: LookedPicture {
                        screen_path: row.get(1)?,
                        width: row.get(2)?,
                        height: row.get(3)?,
                        digest: row.get(4)?,
                        media_type: row.get(5)?,
                        bytes: row.get::<_, i64>(6)? as u64,
                    },
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if !rows.is_empty() {
            pictures.insert((*run_id).to_owned(), rows);
        }
    }
    Ok(pictures)
}

/// New calls join only by their explicit returned receipt. Old persisted records without a
/// detail retain their path or extension snapshot match across upgrades.
pub(crate) fn attach_pictures(steps: &mut [super::RunWorkStep], mut pictures: Vec<Observation>) {
    for step in steps
        .iter_mut()
        .filter(|step| step.kind == super::RunWorkStepKind::ViewedImage)
    {
        let index = match step.detail.as_deref() {
            Some(detail) => detail
                .strip_prefix(RECEIPT)
                .and_then(|number| number.parse::<i64>().ok())
                .and_then(|number| pictures.iter().position(|item| item.number == number)),
            None => {
                let label = step.label.trim().replace('\\', "/");
                let label = label.strip_prefix("./").unwrap_or(&label);
                pictures.iter().position(|item| {
                    item.snapshot_id
                        .as_deref()
                        .unwrap_or(&item.picture.screen_path)
                        == label
                })
            }
        };
        if let Some(index) = index {
            let observation = pictures.remove(index);
            if observation.snapshot_id.is_some() {
                step.label = "Viewed request snapshot".into();
            }
            step.picture = Some(observation.picture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receipt_is_explicit_bounded_and_survives_content_only_transport() {
        let result = result(&[1, 2], "image/png", 7, "A picture");
        assert_eq!(
            receipt(&result).as_deref(),
            Some("Peer Spec observation: 7")
        );
        assert_eq!(
            receipt(&result["content"]).as_deref(),
            Some("Peer Spec observation: 7")
        );
        assert_eq!(
            receipt(&json!({"output": "A picture\n\n{\"peerspec_observation\":7}"})).as_deref(),
            Some("Peer Spec observation: 7")
        );
        assert_eq!(receipt(&json!({"peerspec_observation":-1})), None);
        assert_eq!(receipt(&json!("Peer Spec observation: 7")), None);
    }

    #[test]
    fn same_screen_images_follow_their_receipts_when_calls_complete_out_of_order() {
        let step = |detail: &str| super::super::RunWorkStep {
            id: None,
            kind: super::super::RunWorkStepKind::ViewedImage,
            label: "home.html".into(),
            detail: Some(detail.into()),
            started_at: None,
            ended_at: None,
            html: None,
            picture: None,
            subagents: None,
        };
        let picture = |number, digest: &str| Observation {
            number,
            snapshot_id: None,
            picture: LookedPicture {
                digest: digest.into(),
                media_type: "image/png".into(),
                bytes: 1,
                screen_path: "home.html".into(),
                width: 600,
                height: 400,
            },
        };
        let mut steps = [
            step(PENDING),
            step("Peer Spec observation: 2"),
            step("Peer Spec observation: 1"),
        ];
        attach_pictures(
            &mut steps,
            vec![picture(1, "returned-first"), picture(2, "returned-second")],
        );
        assert!(steps[0].picture.is_none());
        assert_eq!(steps[1].picture.as_ref().unwrap().digest, "returned-second");
        assert_eq!(steps[2].picture.as_ref().unwrap().digest, "returned-first");
    }
}
