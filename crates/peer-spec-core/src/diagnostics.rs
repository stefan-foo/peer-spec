//! The diagnostics bundle (SPEC-008 REQ-058.6, SCN-182, D8, DR-35).
//!
//! [`Workbench::export_diagnostics`] writes one UTF-8 JSON file,
//! `<data directory>/diagnostics/peer-spec-diagnostics-<UTC time>.json`, that a user can attach to
//! a report. It holds, in this order: the versions (application, interface and core, schema and
//! containment policy, operating system, web engine and its renderer sandbox state as the host
//! reports them), the settings (an explicit list of fields, no credentials and no prompt text),
//! the redacted application log ([`crate::diagnostics_log`]) and the redacted provider startup
//! traces that exist. Specification, discussion, draft, prompt and provider message text is not
//! read at all, so it cannot reach the bundle; the setting that is user text (the
//! agent instructions) appears only as "customised or not".
//!
//! Exporting reads the settings files and the log, writes one file and starts nothing: no agent,
//! provider process, network call or source scan. A setting or provider trace that cannot be read
//! is reported in its section by error code, not text, and never stops the export, so a corrupt
//! settings file is itself diagnosable; a run folder that vanishes during the export is skipped.
//! Exports are serialized and never replace an earlier bundle: a second export in the same second
//! gets a numbered file name. The home folder and credential-like text are redacted from every string of
//! the bundle once more before it is written. No zip library is a dependency, so the bundle is
//! one file; bundles are kept until the user removes them.
//!
//! Dependency direction: uses the settings accessors of [`Workbench`] and the log; used by the
//! desktop host.
use crate::diagnostics_log::{
    ApplicationLog, Redactor, read_bounded, utc_file_stamp, utc_timestamp,
};
use crate::execution::recover_lock;
use crate::platform::{self, AccessMode};
use crate::{Workbench, WorkbenchError};
use serde::Serialize;
use serde_json::{Value, json};
use std::fs::DirBuilder;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// The data-directory folder bundles are written to.
const DIRECTORY: &str = "diagnostics";
const FILE_PREFIX: &str = "peer-spec-diagnostics-";
const FILE_SUFFIX: &str = ".json";
/// Bumped when the bundle's layout changes incompatibly.
const FORMAT_VERSION: u32 = 1;
/// Provider startup traces included, newest first.
const TRACE_COUNT: usize = 3;
/// The most run folders examined for traces.
const TRACE_RUN_LIMIT: usize = 200;
/// The most bytes of one startup trace; the trace's own writer stops at the same size.
const TRACE_LIMIT: u64 = 512 * 1024;

/// Held while a bundle's file name is chosen and written, so two exports cannot pick one name.
static EXPORT: Mutex<()> = Mutex::new(());

/// What only the interface's host knows, passed to the export. Text for people: the core records
/// it as given (after redaction) and interprets none of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostDiagnosticFacts {
    /// The application version of the interface's package.
    pub application_version: String,
    /// The interface name recorded in the data-directory holder.
    pub interface: String,
    /// The web engine and its pinned version, such as `Chromium (CEF) 152.0.7977.83, CEF 152.0.6+…`.
    pub web_engine: String,
    /// The web engine's renderer sandbox state as the host knows it.
    pub renderer_sandbox: String,
}

/// A bundle that was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiagnosticsExport {
    /// The absolute path of the bundle, as the data directory was resolved.
    pub path: String,
    /// The bundle's file name.
    pub file_name: String,
    pub size_bytes: u64,
    /// UTC time of the export, `2026-10-06T10:08:03Z`.
    pub generated_at: String,
}

impl Workbench {
    /// Writes a diagnostics bundle and returns where it is. See the module documentation for
    /// what it contains. Starts no agent, provider process or network call.
    pub fn export_diagnostics(
        &self,
        host: &HostDiagnosticFacts,
    ) -> Result<DiagnosticsExport, WorkbenchError> {
        let now = SystemTime::now();
        let directory = self.core.directory();
        // Events still queued for the log's writer belong in the bundle.
        self.core.application_log().flush();
        let log = self.core.application_log().log();
        let mut bundle = json!({
            "format": "peer-spec-diagnostics",
            "format_version": FORMAT_VERSION,
            "generated_at": utc_timestamp(now),
            "versions": versions(host),
            "settings": self.settings_report(),
            "logs": logs(log, directory)?,
            "not_included": [
                "Specification, discussion, draft and message text",
                "Prompt template and refinement instruction text",
                "Credentials, tokens and provider authentication",
            ],
        });
        log.redactor().value(&mut bundle);
        let bytes = serde_json::to_vec_pretty(&bundle)?;

        let folder = directory.join(DIRECTORY);
        match platform::create_directory_with(
            &mut DirBuilder::new(),
            AccessMode::OWNER_ONLY_DIRECTORY,
        )
        .create(&folder)
        {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                return Err(error.into());
            }
            _ => {}
        }
        let _exporting = recover_lock(&EXPORT);
        let file_name = unused_file_name(&folder, &utc_file_stamp(now))?;
        crate::storage::write_personal_settings(&folder, &file_name, &bytes)?;
        Ok(DiagnosticsExport {
            path: folder.join(&file_name).to_string_lossy().into_owned(),
            file_name,
            size_bytes: bytes.len() as u64,
            generated_at: utc_timestamp(now),
        })
    }

    /// The path of a bundle that [`Workbench::export_diagnostics`] wrote, for the interface to
    /// show in the file manager. Refuses any other path, so an interface cannot use it to reveal
    /// an arbitrary file.
    pub fn diagnostics_export_path(&self, path: &str) -> Result<PathBuf, WorkbenchError> {
        let refuse = || {
            WorkbenchError::InvalidInput(
                "That file is not a diagnostics bundle written by Peer Spec.".into(),
            )
        };
        let requested = Path::new(path);
        let (Some(parent), Some(name)) = (requested.parent(), requested.file_name()) else {
            return Err(refuse());
        };
        let name = name.to_str().ok_or_else(refuse)?;
        if !(name.starts_with(FILE_PREFIX) && name.ends_with(FILE_SUFFIX)) {
            return Err(refuse());
        }
        let folder = platform::canonicalize(&self.core.directory().join(DIRECTORY))?;
        if platform::canonicalize(parent).ok().as_deref() != Some(folder.as_path()) {
            return Err(refuse());
        }
        let file = folder.join(name);
        if !file.is_file() {
            return Err(WorkbenchError::NotFound(
                "The diagnostics bundle no longer exists.".into(),
            ));
        }
        Ok(file)
    }

    /// The settings of the bundle, field by field. A section that cannot be read says so by code.
    fn settings_report(&self) -> Value {
        fn section<T>(read: Result<T, WorkbenchError>, report: impl FnOnce(T) -> Value) -> Value {
            match read {
                Ok(value) => report(value),
                Err(error) => json!({"unreadable": true, "error_code": error.code()}),
            }
        }
        let selection = |defaults: &Option<crate::preferences::InlineChatDefaults>| match defaults {
            Some(defaults) => json!({
                "provider": defaults.model.provider,
                "model": defaults.model.model_id,
                "reasoning_effort": defaults.reasoning_effort,
            }),
            None => Value::Null,
        };
        json!({
            "presentation": section(self.presentation_preferences(), |p| json!({
                "appearance": p.appearance,
                "inline_discussion_tab_layout": p.inline_discussion_tab_layout,
                "inline_chat_rail_docked": p.inline_chat_rail_docked,
                "inline_chat_rail_expanded": p.inline_chat_rail_expanded,
                "project_sort": p.project_sort,
                "specification_sort": p.specification_sort,
                "manual_project_order_length": p.manual_project_order.len(),
                "external_application_configured": !p.external_application_path.is_empty(),
                "navigator_pinned": p.navigator_pinned,
                "navigator_width": p.navigator_width,
                "discussions_panel_width": p.discussions_panel_width,
                "side_chat_width": p.side_chat_width,
                "side_chat_height": p.side_chat_height,
                "collapsed_projects_length": p.collapsed_projects.len(),
                "collapsed_model_providers": p.collapsed_model_providers,
                "discussion_list_hidden": p.discussion_list_hidden,
                "reader_font": p.reader_font,
                "reader_size": p.reader_size,
                "reader_measure": p.reader_measure,
                "discussion_measure": p.discussion_measure,
                "reader_line_spacing": p.reader_line_spacing,
                "discussion_tether": p.discussion_tether,
            })),
            "model_visibility": section(self.model_visibility(), |v| json!({
                "shown_models_length": v.shown_models.as_ref().map(Vec::len),
                "model_reasoning_length": v.model_reasoning.len(),
            })),
            "provider_switches": section(self.session_switches(), |s| json!({
                "mcp_servers_enabled": s.mcp_servers_enabled,
                "plugins_enabled": s.plugins_enabled,
                "skills_enabled": s.skills_enabled,
                "debug_diagnostics": s.debug_diagnostics,
            })),
            "default_agent": section(self.agent_configuration(), |configuration| {
                match configuration {
                    Some(c) => json!({
                        "provider": c.model.provider,
                        "model": c.model.model_id,
                        "reasoning_effort": c.reasoning_effort,
                        "executable_path": c.executable_path,
                    }),
                    None => Value::Null,
                }
            }),
            "inline_chat_defaults": section(self.inline_chat_defaults(), |d| selection(&d)),
            "diagram_repair_defaults": section(self.diagram_repair_defaults(), |d| match d {
                crate::preferences::ModelDefault::Inherit => json!({"kind": "inherit"}),
                crate::preferences::ModelDefault::Explicit { selection: value } => json!({"kind": "explicit", "selection": selection(&Some(value))}),
            }),
            "prompt_refinement": section(self.prompt_refinement_settings(), |s| json!({
                "model": s.model,
            })),
            "agent_instructions_customised": section(self.agent_instructions(), |instructions| {
                json!(!instructions.trim().is_empty())
            }),
            "default_specification_changes": section(self.default_specification_changes(), |changes| json!(changes)),
            "provider_modes": section(
                [
                    crate::agent::ProviderKind::Codex,
                    crate::agent::ProviderKind::ClaudeCode,
                    crate::agent::ProviderKind::OpenCode,
                ]
                .into_iter()
                .map(|provider| Ok((provider.id(), self.provider_mode(provider)?.mode)))
                .collect::<Result<std::collections::BTreeMap<_, _>, WorkbenchError>>(),
                |modes| json!(modes),
            ),
            "editing_defaults": section(self.editing_options(), |options| {
                json!({
                    "default_mode": options.default_mode,
                    "fresh_context": options.fresh_context,
                    "worker_model": options.worker_model,
                    "worker_reasoning": options.worker_reasoning,
                    "idle_context_minutes": options.idle_context_minutes,
                })
            }),
        })
    }
}

/// `peer-spec-diagnostics-<stamp>.json`, or with `-2`, `-3`, ... after the stamp when that file
/// exists, so a bundle is never replaced.
fn unused_file_name(folder: &Path, stamp: &str) -> Result<String, WorkbenchError> {
    for number in 1_u32.. {
        let file_name = match number {
            1 => format!("{FILE_PREFIX}{stamp}{FILE_SUFFIX}"),
            number => format!("{FILE_PREFIX}{stamp}-{number}{FILE_SUFFIX}"),
        };
        if !folder.join(&file_name).try_exists()? {
            return Ok(file_name);
        }
    }
    unreachable!("a counter that reaches u32::MAX takes longer than the process lives")
}

fn versions(host: &HostDiagnosticFacts) -> Value {
    json!({
        "application": host.application_version,
        "interface": host.interface,
        "core": env!("CARGO_PKG_VERSION"),
        "schema_version": crate::storage::SCHEMA_VERSION,
        "containment_policy_version": crate::agent::CONTAINMENT_POLICY_VERSION,
        "probe_version": peer_spec_probe::PROBE_VERSION,
        // Nothing records Codex's version without running it, and exporting starts no provider.
        "codex": {
            "version": null,
            "reason": "Not recorded; exporting diagnostics starts no provider process.",
        },
        "operating_system": {
            "family": std::env::consts::OS,
            "architecture": std::env::consts::ARCH,
            "release": platform::operating_system_release().ok(),
        },
        "web_engine": host.web_engine,
        "renderer_sandbox": host.renderer_sandbox,
    })
}

/// The application log's files and the provider startup traces that exist, as lines.
fn logs(log: &ApplicationLog, directory: &Path) -> Result<Value, WorkbenchError> {
    let application: Vec<Value> = log
        .files()?
        .into_iter()
        .map(|file| json!({"file": file.file_name, "lines": lines(&file.text)}))
        .collect();
    Ok(json!({
        "application": application,
        "provider_startup_traces": startup_traces(directory, log.redactor()),
    }))
}

fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

/// A trace, or the trace folder (`file` is `None`), that could not be listed or read, by error
/// code. A file that vanished meanwhile is no problem: it is simply not there.
fn unreadable_trace(file: Option<&str>, error: std::io::Error) -> Option<Value> {
    if error.kind() == std::io::ErrorKind::NotFound {
        return None;
    }
    Some(json!({
        "file": file,
        "unreadable": true,
        "error_code": WorkbenchError::from(error).code(),
    }))
}

/// The newest opt-in provider startup traces of run folders (`agent-runs/<id>/scratch`), which
/// hold only lifecycle fields (see the Codex provider's `StartupTrace`), redacted. Of the
/// [`TRACE_RUN_LIMIT`] newest run folders, the [`TRACE_COUNT`] newest traces that are regular
/// files are read; an absent folder means none. Never fails: what cannot be read is reported by
/// error code (at most [`TRACE_COUNT`] such reports).
fn startup_traces(directory: &Path, redactor: &Redactor) -> Vec<Value> {
    let mut problems = Vec::new();
    let mut problem = |file: Option<&str>, error: std::io::Error| {
        if problems.len() < TRACE_COUNT
            && let Some(report) = unreadable_trace(file, error)
        {
            problems.push(report);
        }
    };
    let runs = match std::fs::read_dir(directory.join("agent-runs")) {
        Ok(runs) => runs,
        Err(error) => {
            problem(None, error);
            return problems;
        }
    };
    // Listing a run folder is one `stat`; the newest ones are searched, not an arbitrary 200.
    let mut run_folders = Vec::new();
    for run in runs {
        match run.and_then(|run| Ok((run.metadata()?.modified()?, run.path()))) {
            Ok(folder) => run_folders.push(folder),
            Err(error) => problem(None, error),
        }
    }
    run_folders.sort_by(|a, b| b.0.cmp(&a.0));
    let mut found = Vec::new();
    for (_, run) in run_folders.into_iter().take(TRACE_RUN_LIMIT) {
        let entries = match std::fs::read_dir(run.join("scratch")) {
            Ok(entries) => entries,
            // A run without a scratch folder has no trace.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                problem(None, error);
                continue;
            }
        };
        for entry in entries {
            let candidate = entry.and_then(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("provider-startup-")
                    && name.ends_with(".jsonl")
                    && entry.file_type()?.is_file()
                {
                    return Ok(Some((entry.metadata()?.modified()?, entry.path(), name)));
                }
                Ok(None)
            });
            match candidate {
                Ok(Some(trace)) => found.push(trace),
                Ok(None) => {}
                Err(error) => problem(None, error),
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let mut traces = Vec::new();
    for (_, path, name) in found.into_iter().take(TRACE_COUNT) {
        match read_bounded(&path, TRACE_LIMIT) {
            Ok(Some(bytes)) => traces.push(json!({
                "file": name,
                "lines": lines(&redactor.text(&String::from_utf8_lossy(&bytes))),
            })),
            Ok(None) => {}
            Err(error) => problem(Some(&name), error),
        }
    }
    traces.extend(problems);
    traces
}

#[cfg(test)]
#[path = "diagnostics_tests.rs"]
mod tests;
