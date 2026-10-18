//! In-app sign-in and sign-out of a provider (SPEC-021 D3, REQ-135.2, SCN-402).
//!
//! Only a provider with an [`AccountAdapter`] ([`ProviderKind::account_adapter`]) signs in here,
//! which is what its [`ProviderKind::sign_in_support`] reports as `in_app`: Codex, through its
//! app-server's own browser login (`providers::codex::account`). Claude Code offers only its own
//! command to copy (REQ-135.3) and is refused with it. Peer Spec never reads, holds or passes a
//! credential; the provider's program owns the browser flow and its stored sign-in.
//!
//! A sign-in is one long operation: it starts the provider's metadata process, hands the page the
//! person opens to the interface's opener, waits for the provider's own completion (bounded by
//! the provider's login timeout and cancellable through the operation's cancellation) and then
//! reads the provider's sign-in on the same process. That status replaces the provider's status
//! in the latest setup windows adopt; its models are kept. At most one sign-in or sign-out runs
//! at a time ([`ActiveSignIn`]). Rendering Settings starts none of this.
//!
//! Dependency direction: uses the provider modules, the saved settings and the latest setup; used
//! by interface commands only.
use super::stop::StopCheckpoint;
use super::{ProviderKind, ProviderStatus, persistence, providers};
use crate::execution::recover_lock;
use crate::{Cancellation, Workbench, WorkbenchError};
use std::path::Path;
use std::sync::Mutex;

/// How Peer Spec signs one provider in and out through the provider's own program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AccountAdapter {
    /// Codex's app-server login and logout (`providers::codex::account`).
    Codex,
}

impl AccountAdapter {
    /// Signs in through the provider's own browser flow and returns its status read afterwards
    /// on the same process.
    fn sign_in(
        self,
        settings: &persistence::ProviderSettings,
        directory: &Path,
        open_sign_in_page: &mut dyn FnMut(&str) -> Result<(), WorkbenchError>,
        stop: &StopCheckpoint,
    ) -> Result<ProviderStatus, WorkbenchError> {
        match self {
            Self::Codex => {
                let executable = codex_executable(settings)?;
                let after = providers::codex::account::sign_in_with_chatgpt(
                    &executable,
                    directory,
                    &settings.session_switches(),
                    open_sign_in_page,
                    stop,
                )?;
                Ok(codex_status(&executable, after))
            }
        }
    }

    /// Signs out through the provider's own program and returns its status read afterwards on
    /// the same process.
    fn sign_out(
        self,
        settings: &persistence::ProviderSettings,
        directory: &Path,
        stop: &StopCheckpoint,
    ) -> Result<ProviderStatus, WorkbenchError> {
        match self {
            Self::Codex => {
                let executable = codex_executable(settings)?;
                let after = providers::codex::account::sign_out(
                    &executable,
                    directory,
                    &settings.session_switches(),
                    stop,
                )?;
                Ok(codex_status(&executable, after))
            }
        }
    }
}

/// The saved Codex executable, refused while Codex is turned off.
fn codex_executable(
    settings: &persistence::ProviderSettings,
) -> Result<std::path::PathBuf, WorkbenchError> {
    providers::codex::executable::require_enabled(&settings.codex)?;
    persistence::codex_executable(&settings.codex)
}

/// Codex's status from what its process reported after a sign-in or sign-out.
fn codex_status(
    executable: &Path,
    after: providers::codex::account::AccountAfter,
) -> ProviderStatus {
    ProviderStatus::answered(
        ProviderKind::Codex,
        executable.to_string_lossy().into_owned(),
        after.version,
        after.sign_in,
    )
}

/// The provider whose sign-in or sign-out is in progress, if any.
///
/// Ownership: part of the agent runtime. Invariant: at most one entry; it is set by
/// [`Workbench::sign_in_provider`] and [`Workbench::sign_out_provider`] for their whole duration
/// and cleared when the call returns, whatever its outcome. A poisoned lock is recovered: the
/// entry is only a provider. Cancelling a sign-in is cancelling its operation.
#[derive(Default)]
pub(crate) struct ActiveSignIn(Mutex<Option<ProviderKind>>);

/// Clears [`ActiveSignIn`] when the sign-in that set it returns.
struct SignInRegistration<'a>(&'a ActiveSignIn);

impl ActiveSignIn {
    /// Registers a sign-in of `provider`; refused while another sign-in runs.
    fn begin(&self, provider: ProviderKind) -> Result<SignInRegistration<'_>, WorkbenchError> {
        let mut active = recover_lock(&self.0);
        if let Some(running) = active.as_ref() {
            return Err(WorkbenchError::Conflict(format!(
                "A {} sign-in is already in progress. Finish or cancel it first.",
                running.display_name()
            )));
        }
        *active = Some(provider);
        Ok(SignInRegistration(self))
    }
}

impl Drop for SignInRegistration<'_> {
    fn drop(&mut self) {
        recover_lock(&self.0.0).take();
    }
}

impl Workbench {
    /// Signs in to `provider` in the app (SPEC-021 REQ-135.2): starts the provider's own browser
    /// login, passes its page to `open_sign_in_page` (the interface opens it in the browser),
    /// waits for the provider to report completion and returns the provider's status read
    /// afterwards. Only the provider's notification completes a sign-in.
    ///
    /// Errors: `InvalidInput` for a provider without in-app sign-in (the message names its
    /// command); `Conflict` while another sign-in runs; `Unavailable` when the provider is off,
    /// cannot start, reports a failed sign-in or is not finished within its login timeout (the
    /// login is then cancelled); the opener's own error; `Cancelled` after a cancellation of
    /// `cancellation`, which also cancels the login in the provider.
    pub fn sign_in_provider(
        &self,
        provider: ProviderKind,
        open_sign_in_page: &mut dyn FnMut(&str) -> Result<(), WorkbenchError>,
        cancellation: &Cancellation,
    ) -> Result<ProviderStatus, WorkbenchError> {
        self.change_sign_in(
            provider,
            cancellation,
            |account, settings, directory, stop| {
                account.sign_in(settings, directory, open_sign_in_page, stop)
            },
        )
    }

    /// Signs out of `provider` through its own program (Codex: `account/logout`, which removes
    /// Codex's stored sign-in) and returns its status read afterwards. Refused like
    /// [`Self::sign_in_provider`], and while a sign-in runs.
    pub fn sign_out_provider(
        &self,
        provider: ProviderKind,
        cancellation: &Cancellation,
    ) -> Result<ProviderStatus, WorkbenchError> {
        self.change_sign_in(
            provider,
            cancellation,
            |account, settings, directory, stop| account.sign_out(settings, directory, stop),
        )
    }

    /// Runs `change` with `provider`'s account adapter as the one sign-in in progress, with the
    /// saved settings and the setup folder, and puts the status it returns in the latest setup in
    /// place of the provider's earlier status.
    fn change_sign_in(
        &self,
        provider: ProviderKind,
        cancellation: &Cancellation,
        change: impl FnOnce(
            AccountAdapter,
            &persistence::ProviderSettings,
            &Path,
            &StopCheckpoint,
        ) -> Result<ProviderStatus, WorkbenchError>,
    ) -> Result<ProviderStatus, WorkbenchError> {
        cancellation.check()?;
        let account = provider
            .account_adapter()
            .ok_or_else(|| no_in_app_sign_in(provider))?;
        let _registration = self.agents.sign_in.begin(provider)?;
        let _temporary_files = self.temporary_files_lease()?;
        let settings = persistence::settings_at(self.core.directory())?;
        let status = change(
            account,
            &settings,
            &self.agent_setup_directory()?,
            &cancellation.into(),
        )?;
        let replacement = status.clone();
        let adopted = self.agents.latest_discovery.update(
            move |setup| super::replace_status(setup, &replacement),
            self.core.changes(),
        );
        if !adopted {
            self.discover_agent_with_cancellation(cancellation)?;
        }
        Ok(status)
    }
}

/// The refusal of a provider that offers no in-app sign-in, naming its own command when it has
/// one (Claude Code: `claude auth login`, REQ-135.3).
fn no_in_app_sign_in(provider: ProviderKind) -> WorkbenchError {
    WorkbenchError::InvalidInput(match provider.sign_in_support().command {
        Some(command) => format!(
            "{} has no sign-in in Peer Spec. Run `{command}` in a terminal, then check again.",
            provider.display_name()
        ),
        None => format!("{} has no sign-in in Peer Spec.", provider.display_name()),
    })
}
