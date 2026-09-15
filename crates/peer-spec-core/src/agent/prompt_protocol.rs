//! Checks the installed provider's context contract before submitting model-visible input.
use super::transport::unavailable;
use crate::{Cancellation, WorkbenchError};
use serde_json::Value;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Schema generation is local and does not start a model. Older servers may silently ignore
/// unknown JSON fields, so a turn acknowledgement alone cannot prove context delivery support.
pub(super) fn verify(
    executable: &Path,
    scratch: &Path,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    cancellation.check()?;
    let directory = scratch.join(format!("prompt-protocol-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory)?;
    let result = (|| {
        let mut child = Command::new(executable)
            .args([
                "app-server",
                "generate-json-schema",
                "--experimental",
                "--out",
            ])
            .arg(&directory)
            .current_dir(scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {}
                Err(error) => break Err(error.into()),
            }
            if let Err(error) = cancellation.check() {
                break Err(error);
            }
            if Instant::now() >= deadline {
                break Err(unavailable("Codex prompt protocol discovery timed out."));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if status.is_err() {
            // SAFETY: process_group(0) places this owned child and any wrapper descendants
            // in a separate group whose ID is the live child's PID. No parent process is targeted.
            unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
            let _ = child.wait();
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
        validate(&serde_json::from_slice(&bytes)?)
    })();
    let cleanup = std::fs::remove_dir_all(directory);
    result?;
    cleanup?;
    Ok(())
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
    fn installed_codex_advertises_separate_context() {
        let root = std::env::temp_dir().join(format!("peer-protocol-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        verify(
            Path::new("/opt/homebrew/bin/codex"),
            &root,
            &Cancellation::new(),
        )
        .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
