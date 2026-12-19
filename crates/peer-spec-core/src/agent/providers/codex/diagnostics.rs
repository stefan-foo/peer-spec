//! Bounded local startup evidence. Protocol payloads, credentials and tool output are never copied.
use crate::WorkbenchError;
use crate::platform::{self, AccessMode, FileCreation};
use serde_json::{Value, json};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const LIMIT: usize = 512 * 1024;

/// One setup or turn's private diagnostic stream, owned by its transport worker.
/// Disabled streams never open a file. A reused process starts a new stream per run.
/// Reaching the byte budget writes a truncation marker and stops recording.
pub(in crate::agent) struct StartupTrace {
    file: Option<File>,
    started: Instant,
    bytes: usize,
}

impl StartupTrace {
    pub(super) fn disabled() -> Self {
        Self {
            file: None,
            started: Instant::now(),
            bytes: 0,
        }
    }

    pub fn new(scratch: &Path, enabled: bool) -> Result<Self, WorkbenchError> {
        if !enabled {
            return Ok(Self::disabled());
        }
        let path = scratch.join(format!("provider-startup-{}.jsonl", uuid::Uuid::new_v4()));
        let file = platform::create_file(&path, FileCreation::New, AccessMode::OWNER_READ_WRITE)?;
        let mut trace = Self {
            file: Some(file),
            started: Instant::now(),
            bytes: 0,
        };
        trace.record("trace_started", json!({"unix_ms": SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| std::io::Error::other("System clock precedes Unix epoch"))?.as_millis(), "version":1}))?;
        Ok(trace)
    }

    pub fn record(&mut self, event: &str, detail: Value) -> Result<(), WorkbenchError> {
        let Some(file) = self.file.as_mut() else {
            return Ok(());
        };
        if self.bytes >= LIMIT {
            return Ok(());
        }
        let mut bytes = serde_json::to_vec(
            &json!({"elapsed_ms":self.started.elapsed().as_millis(), "event":event, "detail":detail}),
        )?;
        if self.bytes + bytes.len() + 1 > LIMIT {
            bytes = b"{\"event\":\"trace_truncated\"}".to_vec();
            self.bytes = LIMIT;
        }
        bytes.push(b'\n');
        file.write_all(&bytes)?;
        self.bytes += bytes.len();
        Ok(())
    }
}

/// Closed JSON-RPC categories avoid exposing provider messages containing credentials or source.
pub(in crate::agent) fn rpc_error_category(code: Option<i64>) -> &'static str {
    match code {
        Some(-32700) => "invalid protocol JSON",
        Some(-32600) => "invalid request",
        Some(-32601) => "unsupported protocol method",
        Some(-32602) => "unsupported or invalid parameters",
        Some(-32603) => "provider internal failure",
        Some(-32099..=-32000) => "provider server failure",
        _ => "provider request failure",
    }
}

/// Select only lifecycle fields; arbitrary error messages, hook output and nested config stay private.
pub(in crate::agent) fn frame_detail(frame: &super::transport::Frame) -> Value {
    let mut detail = json!({"id":frame.id, "method":frame.method, "has_result":frame.result.is_some(), "has_error":frame.error.is_some()});
    if let Some(error) = frame.error.as_ref() {
        let code = error["code"].as_i64();
        detail["error_code"] = json!(code);
        detail["error_category"] = json!(rpc_error_category(code));
    }
    if let Some(method) = frame.method.as_deref() {
        if method == "mcpServer/startupStatus/updated" {
            for key in ["name", "server", "status", "threadId"] {
                if let Some(value) = frame
                    .params
                    .get(key)
                    .filter(|v| v.as_str().is_some_and(|s| s.len() <= 256))
                {
                    detail[key] = value.clone();
                }
            }
        }
        if method.starts_with("codex/event/") {
            let message = &frame.params["msg"];
            for key in ["type", "server", "status"] {
                if let Some(value) = message
                    .get(key)
                    .filter(|v| v.as_str().is_some_and(|s| s.len() <= 256))
                {
                    detail[key] = value.clone();
                }
            }
        }
    }
    detail
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocol_rejections_retain_codes_without_private_messages() {
        let frame = super::super::transport::Frame {
            id: Some(json!(7)),
            method: None,
            params: Value::Null,
            result: None,
            error: Some(
                json!({"code":-32602,"message":"SECRET source or credential","data":{"token":"SECRET"}}),
            ),
        };
        let detail = frame_detail(&frame);
        assert_eq!(detail["error_code"], -32602);
        assert_eq!(
            detail["error_category"],
            "unsupported or invalid parameters"
        );
        assert!(!detail.to_string().contains("SECRET"));
        let error =
            super::super::transport::rpc_rejection("turn/steer", frame.error.as_ref().unwrap());
        assert!(error.to_string().contains("-32602"));
        assert!(!error.to_string().contains("SECRET"));
    }

    #[test]
    fn disabled_diagnostics_never_create_files_or_require_a_directory() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut trace = StartupTrace::new(&root, false).unwrap();
        trace
            .record("request_sent", json!({"method":"thread/start"}))
            .unwrap();
        assert!(!root.exists());
    }

    #[test]
    #[ignore = "Explicit installed-provider startup diagnostic; no model turn, retains private traces in .local"]
    fn real_provider_startup_probe() {
        use super::super::{policy, transport::Transport};
        use crate::agent::AgentConfiguration;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local")
            .join(format!("startup-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("capture")).unwrap();
        std::fs::create_dir(root.join("scratch")).unwrap();
        let root = crate::platform::canonicalize(&root).unwrap();
        let cwd = std::env::var_os("PEER_SPEC_PROBE_CWD")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                crate::platform::canonicalize(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
                    .unwrap()
            });
        let repository = std::env::var_os("PEER_SPEC_PROBE_REPOSITORY")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| cwd.clone());
        let executable = super::super::executable::default_executable().unwrap();
        let configuration = AgentConfiguration {
            executable_path: executable.to_str().unwrap().into(),
            model: crate::agent::ModelRef::codex("gpt-5.6-luna"),
            reasoning_effort: "max".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let cancel = crate::agent::stop::StopCheckpoint::from(&crate::Cancellation::new());
        let containment = crate::agent::policy::ContainmentPolicy::current(&root).unwrap();
        eprintln!("Startup diagnostic directory: {}", root.display());
        for attempt in 1..=2 {
            let started = Instant::now();
            policy::discover(
                &executable,
                &cwd,
                &root.join("scratch"),
                &crate::agent::SessionSwitches {
                    debug_diagnostics: true,
                    ..configuration.switches()
                },
                &cancel,
            )
            .unwrap();
            let overrides = policy::run_overrides(
                policy::Permissions::Sandboxed,
                policy::base_overrides(policy::Approvals::Never),
                &root.join("capture"),
                &repository,
                None,
                None,
                None,
                &root.join("scratch"),
                &configuration,
                &containment,
                false,
            )
            .unwrap();
            let mut transport = Transport::spawn(
                &executable,
                &cwd,
                &root.join("scratch"),
                &overrides,
                &cancel,
                true,
            )
            .unwrap();
            policy::verify_integrations(&mut transport, &cwd).unwrap();
            let runtime_workspace_roots = policy::runtime_workspace_roots(
                &repository,
                &root.join("capture"),
                None,
                &configuration,
            )
            .unwrap();
            let result = transport.request("thread/start",json!({"cwd":cwd,"model":configuration.model.model_id,"approvalPolicy":"never","permissions":"peer-ask","developerInstructions":crate::agent::continuity::DEVELOPER_INSTRUCTIONS,"runtimeWorkspaceRoots":runtime_workspace_roots,"allowProviderModelFallback":false,"ephemeral":false}));
            eprintln!(
                "Attempt {attempt}: {:.3}s, thread setup {}",
                started.elapsed().as_secs_f64(),
                if result.is_ok() {
                    "completed"
                } else {
                    "failed"
                }
            );
            assert!(result.is_ok(), "{:?}", result.err());
        }
    }
    #[test]
    fn startup_metadata_excludes_secrets_and_nested_payloads() {
        let frame = super::super::transport::Frame {
            id: None,
            method: Some("mcpServer/startupStatus/updated".into()),
            params: json!({"name":"example", "status":"failed", "error":"SECRET", "config":{"token":"SECRET"}}),
            result: Some(json!({"token":"SECRET"})),
            error: None,
        };
        let detail = frame_detail(&frame);
        assert_eq!(detail["name"], "example");
        assert_eq!(detail["status"], "failed");
        assert!(!detail.to_string().contains("SECRET"));
    }
    #[test]
    fn trace_is_private_bounded_and_marks_truncation() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&root).unwrap();
        let mut trace = StartupTrace::new(&root, true).unwrap();
        for _ in 0..1000 {
            trace
                .record("sample", json!({"value":"x".repeat(1024)}))
                .unwrap();
        }
        drop(trace);
        let path = std::fs::read_dir(&root)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            crate::platform::fixtures::access_mode(&path),
            AccessMode::OWNER_READ_WRITE
        );
        let bytes = std::fs::read_to_string(path).unwrap();
        assert!(bytes.len() < LIMIT + 100);
        assert_eq!(bytes.matches("trace_truncated").count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
