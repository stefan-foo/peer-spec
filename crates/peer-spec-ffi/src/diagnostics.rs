//! Native boundary for the core's diagnostics bundle and application log (SPEC-008 T5.6).
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{self as core, Lane};

/// What only the native interface knows, recorded in a diagnostics bundle.
#[derive(uniffi::Record)]
pub struct HostDiagnosticFacts {
    pub application_version: String,
    pub interface: String,
    pub web_engine: String,
    pub renderer_sandbox: String,
}

/// A diagnostics bundle the core wrote under the data directory.
#[derive(uniffi::Record)]
pub struct DiagnosticsExport {
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub generated_at: String,
}

/// How serious an application log entry is.
#[derive(uniffi::Enum)]
pub enum LogLevel {
    Warning,
    Error,
}

#[uniffi::export]
impl Workbench {
    /// Writes a redacted diagnostics bundle (versions, settings without secrets, application log)
    /// and returns where it is. Starts no agent, provider process or network call. Runs on the
    /// interactive lane, not the external one, so it does not wait behind Git.
    pub async fn export_diagnostics(
        &self,
        host: HostDiagnosticFacts,
    ) -> Result<DiagnosticsExport, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            let export = inner.export_diagnostics(&core::HostDiagnosticFacts {
                application_version: host.application_version,
                interface: host.interface,
                web_engine: host.web_engine,
                renderer_sandbox: host.renderer_sandbox,
            })?;
            Ok(DiagnosticsExport {
                path: export.path,
                file_name: export.file_name,
                size_bytes: export.size_bytes,
                generated_at: export.generated_at,
            })
        })
        .await
    }

    /// The path of a bundle the core wrote, for showing in the file manager; any other path is
    /// refused.
    pub async fn diagnostics_export_path(&self, path: String) -> Result<String, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            Ok(inner
                .diagnostics_export_path(&path)?
                .to_string_lossy()
                .into_owned())
        })
        .await
    }
}

/// Records one runtime warning or error of the native interface in the core's application log.
/// Pass codes, identifiers and error kinds, never specification, discussion or prompt text.
#[uniffi::export]
pub fn record_application_event(level: LogLevel, component: String, message: String) {
    core::record_application_event(
        match level {
            LogLevel::Warning => core::LogLevel::Warning,
            LogLevel::Error => core::LogLevel::Error,
        },
        &component,
        &message,
    );
}
