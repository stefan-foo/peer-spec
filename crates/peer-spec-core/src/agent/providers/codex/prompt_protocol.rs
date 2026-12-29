//! Checks the installed provider's context contract before submitting model-visible input.
use super::provider_cache::ProtocolContract;
use crate::WorkbenchError;
use crate::agent::{stop::StopCheckpoint, unavailable};
use crate::platform;
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Schema generation is local and does not start a model. Older servers may silently ignore
/// unknown JSON fields, so a turn acknowledgement alone cannot prove context delivery support.
///
/// `overrides` are the turn's integration switches: schema generation starts no session, but every
/// provider spawn gets the same settings (DR-07).
///
/// `contract` adds what the session needs on top of the separate prompt context: both explicit
/// skill activation routes before a selected skill reaches Codex, `localImage` input items,
/// and compaction before a captured context-maintenance request starts.
///
/// Returns whether the schema also lists `thread/fork` with its required `threadId` (SPEC-033
/// REQ-255.1). It is never required: a program without it gives side chats the transcript start.
pub(in crate::agent) fn verify(
    executable: &Path,
    scratch: &Path,
    overrides: &[(String, String)],
    stop: &StopCheckpoint,
    contract: ProtocolContract,
) -> Result<ForkSupport, WorkbenchError> {
    stop.check()?;
    let directory = scratch.join(format!("prompt-protocol-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory)?;
    let result = (|| {
        let mut command = Command::new(executable);
        command.args(["app-server", "generate-json-schema"]);
        for (key, value) in overrides {
            command.arg("-c").arg(format!("{key}={value}"));
        }
        command
            .args(["--experimental", "--out"])
            .arg(&directory)
            .current_dir(scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut tree = platform::ProcessTree::spawn(&mut command)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            match tree.child_mut().try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {}
                Err(error) => break Err(error.into()),
            }
            if let Err(error) = stop.check() {
                break Err(error);
            }
            if Instant::now() >= deadline {
                break Err(unavailable("Codex prompt protocol discovery timed out."));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if status.is_err() {
            // The owned child and any wrapper descendants are in the tree this spawn created.
            // No parent process is targeted.
            tree.kill();
            let _ = tree.child_mut().wait();
        }
        if !status?.success() {
            return Err(unavailable(
                "Codex could not advertise its prompt context protocol. Update or select a compatible Codex executable.",
            ));
        }
        let path = directory.join("v2/TurnStartParams.json");
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(2 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err(unavailable(
                "Codex prompt protocol schema exceeds its limit.",
            ));
        }
        let schema = serde_json::from_slice(&bytes)?;
        validate(&schema)?;
        if contract.images {
            validate_local_image_input(&schema)?;
        }
        if contract.skills {
            validate_skill_input(&schema)?;
        }
        if contract.skills || contract.steering_images {
            let mut bytes = Vec::new();
            std::fs::File::open(directory.join("v2/TurnSteerParams.json"))?
                .take(2 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 2 * 1024 * 1024 {
                return Err(unavailable(
                    "Codex skill protocol schema exceeds its limit.",
                ));
            }
            let schema = serde_json::from_slice(&bytes)?;
            if contract.skills {
                validate_skill_input(&schema)?;
            }
            if contract.steering_images {
                validate_local_image_input(&schema)?;
            }
        }
        if contract.compaction {
            let mut bytes = Vec::new();
            std::fs::File::open(directory.join("v2/ThreadCompactStartParams.json"))?
                .take(2 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 2 * 1024 * 1024 {
                return Err(unavailable("Compaction protocol schema exceeds its limit."));
            }
            let schema: Value = serde_json::from_slice(&bytes)?;
            if schema["properties"]["threadId"]["type"] != "string" {
                return Err(unavailable(
                    "The selected provider does not support verified worker compaction.",
                ));
            }
        }
        advertises_fork(&directory.join("v2/ThreadForkParams.json"))
    })();
    let cleanup = std::fs::remove_dir_all(directory);
    let forks = result?;
    cleanup?;
    Ok(forks)
}

/// What an installed Codex can fork.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::agent) struct ForkSupport {
    /// `thread/fork` copies a whole thread.
    pub session: bool,
    /// It also takes the last turn to copy. A program that does not know the parameter would
    /// ignore it and copy everything.
    pub at_turn: bool,
}

/// The [`ForkSupport`] of the generated `ThreadForkParams` schema at `path`; a missing file means
/// the program has no `thread/fork`.
fn advertises_fork(path: &Path) -> Result<ForkSupport, WorkbenchError> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ForkSupport::default());
        }
        Err(error) => return Err(error.into()),
    };
    let mut bytes = Vec::new();
    file.take(2 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(unavailable("Codex fork protocol schema exceeds its limit."));
    }
    Ok(fork_schema(&serde_json::from_slice(&bytes)?))
}

/// Whether `schema` (`ThreadForkParams`) takes the parent thread as a required string `threadId`,
/// and with it a `lastTurnId`.
fn fork_schema(schema: &Value) -> ForkSupport {
    let session = schema["properties"]["threadId"]["type"] == "string"
        && schema["required"]
            .as_array()
            .is_some_and(|required| required.contains(&Value::from("threadId")));
    ForkSupport {
        session,
        at_turn: session && schema["properties"]["lastTurnId"].is_object(),
    }
}

fn validate_skill_input(schema: &Value) -> Result<(), WorkbenchError> {
    if schema["definitions"]["UserInput"]["oneOf"]
        .as_array()
        .is_some_and(|variants| {
            variants.iter().any(|variant| {
                variant["properties"]["type"]["enum"] == serde_json::json!(["skill"])
                    && variant["properties"]["name"]["type"] == "string"
                    && variant["properties"]["path"]["type"] == "string"
            })
        })
    {
        return Ok(());
    }
    Err(unavailable(
        "Installed Codex does not advertise explicit skill activation. No skill input was submitted.",
    ))
}

/// Requires a `localImage` user input (`{"type":"localImage","path":…}`) in the supplied prompt schema.
fn validate_local_image_input(schema: &Value) -> Result<(), WorkbenchError> {
    if schema["definitions"]["UserInput"]["oneOf"]
        .as_array()
        .is_some_and(|variants| {
            variants.iter().any(|variant| {
                variant["properties"]["type"]["enum"] == serde_json::json!(["localImage"])
                    && variant["properties"]["path"]["type"] == "string"
            })
        })
    {
        return Ok(());
    }
    Err(unavailable(
        "Installed Codex does not advertise local image input. No image was submitted.",
    ))
}

fn validate(schema: &Value) -> Result<(), WorkbenchError> {
    let context = &schema["properties"]["additionalContext"];
    let entry = &schema["definitions"]["AdditionalContextEntry"];
    let kinds = &schema["definitions"]["AdditionalContextKind"]["enum"];
    if context["additionalProperties"]["$ref"] != "#/definitions/AdditionalContextEntry"
        || entry["properties"]["value"]["type"] != "string"
        || entry["properties"]["kind"]["$ref"] != "#/definitions/AdditionalContextKind"
        || !kinds.as_array().is_some_and(|values| {
            values.contains(&Value::from("untrusted"))
                && values.contains(&Value::from("application"))
        })
    {
        return Err(unavailable(
            "Installed Codex does not support the required separate prompt context. No agent turn was submitted.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn explicit_skill_contract_requires_name_and_path() {
        let mut schema = json!({"definitions":{"UserInput":{"oneOf":[{"properties":{
            "type":{"enum":["skill"]},"name":{"type":"string"},"path":{"type":"string"}
        }}]}}});
        validate_skill_input(&schema).unwrap();
        schema["definitions"]["UserInput"]["oneOf"][0]["properties"]["path"] = json!({});
        assert!(validate_skill_input(&schema).is_err());
        assert!(validate_skill_input(&json!({})).is_err());
    }

    #[test]
    fn local_image_contract_requires_a_string_path() {
        let mut schema = json!({"definitions":{"UserInput":{"oneOf":[
            {"properties":{"type":{"enum":["text"]},"text":{"type":"string"}}},
            {"properties":{"type":{"enum":["localImage"]},"path":{"type":"string"}}}
        ]}}});
        validate_local_image_input(&schema).unwrap();
        schema["definitions"]["UserInput"]["oneOf"][1]["properties"]["path"] = json!({});
        assert!(validate_local_image_input(&schema).is_err());
        assert!(validate_local_image_input(&json!({})).is_err());
    }

    /// SPEC-033: a schema that takes the parent thread as a required string `threadId` lists
    /// `thread/fork`; anything else does not.
    #[test]
    fn side_chat_start_fork_schema_requires_the_parent_thread() {
        let mut schema = json!({"properties":{"threadId":{"type":"string"},"cwd":{"type":"string"}},
            "required":["threadId"]});
        let whole = ForkSupport {
            session: true,
            at_turn: false,
        };
        assert_eq!(fork_schema(&schema), whole);
        // A discussion's fork also needs the last turn to copy.
        schema["properties"]["lastTurnId"] = json!({"type":["string","null"]});
        assert!(fork_schema(&schema).at_turn);
        schema["required"] = json!([]);
        assert_eq!(fork_schema(&schema), ForkSupport::default());
        assert_eq!(fork_schema(&json!({})), ForkSupport::default());
        let missing = std::env::temp_dir().join(format!("no-fork-{}.json", uuid::Uuid::new_v4()));
        assert_eq!(advertises_fork(&missing).unwrap(), ForkSupport::default());
    }

    #[test]
    fn missing_or_incompatible_context_contract_is_rejected() {
        let mut schema = json!({
            "properties":{"additionalContext":{"additionalProperties":{"$ref":"#/definitions/AdditionalContextEntry"}}},
            "definitions":{
                "AdditionalContextEntry":{"properties":{"value":{"type":"string"},"kind":{"$ref":"#/definitions/AdditionalContextKind"}}},
                "AdditionalContextKind":{"enum":["untrusted","application"]}
            }
        });
        validate(&schema).unwrap();
        schema["definitions"]["AdditionalContextKind"]["enum"] = json!(["application"]);
        assert!(validate(&schema).is_err());
        assert!(validate(&json!({})).is_err());
    }

    #[test]
    #[ignore = "Requires an installed Codex schema generator; never starts a model"]
    fn installed_codex_advertises_context_and_skills() {
        let root = std::env::temp_dir().join(format!("peer-protocol-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        verify(
            &super::super::executable::default_executable().unwrap(),
            &root,
            &[],
            &(&crate::Cancellation::new()).into(),
            ProtocolContract {
                skills: true,
                ..ProtocolContract::default()
            },
        )
        .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
