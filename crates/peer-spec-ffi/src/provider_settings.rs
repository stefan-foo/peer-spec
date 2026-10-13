//! Additive native access to the core's independent optional-provider settings.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, agent as core};

/// Codex's switch and optional absolute executable path; absence requests core detection.
#[derive(uniffi::Record)]
pub struct CodexSettings {
    pub enabled: bool,
    pub executable_path: Option<String>,
}
impl From<core::CodexSettings> for CodexSettings {
    fn from(value: core::CodexSettings) -> Self {
        Self {
            enabled: value.enabled,
            executable_path: value.executable_path,
        }
    }
}
impl From<CodexSettings> for core::CodexSettings {
    fn from(value: CodexSettings) -> Self {
        Self {
            enabled: value.enabled,
            executable_path: value.executable_path,
        }
    }
}

/// Claude Code's switch and optional absolute executable path; absence requests core detection.
#[derive(uniffi::Record)]
pub struct ClaudeCodeSettings {
    pub enabled: bool,
    pub executable_path: Option<String>,
}
impl From<core::ClaudeCodeSettings> for ClaudeCodeSettings {
    fn from(value: core::ClaudeCodeSettings) -> Self {
        Self {
            enabled: value.enabled,
            executable_path: value.executable_path,
        }
    }
}
impl From<ClaudeCodeSettings> for core::ClaudeCodeSettings {
    fn from(value: ClaudeCodeSettings) -> Self {
        Self {
            enabled: value.enabled,
            executable_path: value.executable_path,
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Reads saved choices only, without provider discovery or a process.
    pub async fn codex_settings(&self) -> Result<CodexSettings, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| inner.codex_settings())
            .await?
            .into())
    }

    /// Saves one provider section; the core validates paths and announces the settings change.
    pub async fn save_codex_settings(&self, settings: CodexSettings) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_codex_settings(settings.into())
        })
        .await
    }

    /// Reads saved choices only, without provider discovery or a process.
    pub async fn claude_code_settings(&self) -> Result<ClaudeCodeSettings, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            run(Lane::Interactive, move |_| inner.claude_code_settings())
                .await?
                .into(),
        )
    }

    /// Saves one provider section; the core validates paths and announces the settings change.
    pub async fn save_claude_code_settings(
        &self,
        settings: ClaudeCodeSettings,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_claude_code_settings(settings.into())
        })
        .await
    }
}
