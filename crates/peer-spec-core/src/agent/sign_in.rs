//! In-app sign-in and sign-out of a provider (SPEC-021 D3, REQ-135.2, SCN-402).
//!
//! Only a provider whose [`ProviderKind::sign_in_support`] says `in_app` signs in here: Codex,
//! through its app-server's own browser login (`providers::codex::account`). Claude Code offers
//! only its own command to copy (REQ-135.3) and is refused with it. Peer Spec never reads, holds
//! or passes a credential; the provider's program owns the browser flow and its stored sign-in.
//!
//! A sign-in is one long operation: it starts the provider's metadata process, hands the page the
//! person opens to the interface's opener, waits for the provider's own completion (bounded by
//! the provider's login timeout and cancellable) and then reads the provider again with
//! [`Workbench::check_provider`], whose status it returns, so the latest setup windows adopt shows
//! the new sign-in. At most one sign-in runs at a time ([`ActiveSignIn`]); Cancel sign-in cancels
//! it from another lane. Rendering Settings starts none of this.
//!
//! Dependency direction: uses the provider modules, the saved settings and Check again; used by
//! interface commands only.
use super::{ProviderKind, ProviderStatus, persistence, providers};
use crate::execution::recover_lock;
use crate::{Cancellation, Workbench, WorkbenchError};
use std::sync::Mutex;

/// The sign-in in progress, if any: its provider and its operation's cancellation.
///
/// Ownership: part of the agent runtime. Invariant: at most one entry; it is set by
/// [`Workbench::sign_in_provider`] and [`Workbench::sign_out_provider`] for their whole duration
/// and cleared when the call returns, whatever its outcome. A poisoned lock is recovered: the entry is only a provider and a token.
#[derive(Default)]
pub(crate) struct ActiveSignIn(Mutex<Option<(ProviderKind, Cancellation)>>);

/// Clears [`ActiveSignIn`] when the sign-in that set it returns.
struct SignInRegistration<'a>(&'a ActiveSignIn);

impl ActiveSignIn {
    /// Registers a sign-in of `provider`; refused while another sign-in runs.
    fn begin(
        &self,
        provider: ProviderKind,
        cancellation: &Cancellation,
    ) -> Result<SignInRegistration<'_>, WorkbenchError> {
        let mut active = recover_lock(&self.0);
        if let Some((running, _)) = active.as_ref() {
            return Err(WorkbenchError::Conflict(format!(
                "A {} sign-in is already in progress. Finish or cancel it first.",
                running.display_name()
            )));
        }
        *active = Some((provider, cancellation.clone()));
        Ok(SignInRegistration(self))
    }

    /// Cancels the sign-in of `provider` when one runs; otherwise there is nothing to cancel.
    fn cancel(&self, provider: ProviderKind) {
        if let Some((running, cancellation)) = recover_lock(&self.0).as_ref()
            && *running == provider
        {
            cancellation.cancel();
        }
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
    /// waits for the provider to report completion and returns the provider's status read again
    /// afterwards. Only the provider's notification completes a sign-in.
    ///
    /// Errors: `InvalidInput` for a provider without in-app sign-in (the message names its
    /// command); `Conflict` while another sign-in runs; `Unavailable` when the provider is off,
    /// cannot start, reports a failed sign-in or is not finished within its login timeout (the
    /// login is then cancelled); the opener's own error; `Cancelled` after
    /// [`Self::cancel_sign_in`] or a cancellation of `cancellation`.
    pub fn sign_in_provider(
        &self,
        provider: ProviderKind,
        open_sign_in_page: &mut dyn FnMut(&str) -> Result<(), WorkbenchError>,
        cancellation: &Cancellation,
    ) -> Result<ProviderStatus, WorkbenchError> {
        cancellation.check()?;
        let ProviderKind::Codex = provider else {
            return Err(no_in_app_sign_in(provider));
        };
        let _registration = self.agents.sign_in.begin(provider, cancellation)?;
        let _temporary_files = self.temporary_files_lease()?;
        let settings = persistence::settings_at(self.core.directory())?;
        providers::codex::executable::require_enabled(&settings.codex)?;
        providers::codex::account::sign_in_with_chatgpt(
            &persistence::codex_executable(&settings.codex)?,
            &self.agent_setup_directory()?,
            &settings.session_switches(),
            open_sign_in_page,
            &cancellation.into(),
        )?;
        self.check_provider(provider, cancellation)
    }

    /// Cancels the sign-in of `provider` that [`Self::sign_in_provider`] is waiting on; the
    /// provider is asked to cancel its login and that call returns `Cancelled`. Without a running
    /// sign-in of `provider` nothing happens (it may have just finished). `InvalidInput` for a
    /// provider without in-app sign-in.
    pub fn cancel_sign_in(&self, provider: ProviderKind) -> Result<(), WorkbenchError> {
        if !provider.sign_in_support().in_app {
            return Err(no_in_app_sign_in(provider));
        }
        self.agents.sign_in.cancel(provider);
        Ok(())
    }

    /// Signs out of `provider` through its own program (Codex: `account/logout`, which removes
    /// Codex's stored sign-in) and returns its status read again. Refused like
    /// [`Self::sign_in_provider`], and while a sign-in runs.
    pub fn sign_out_provider(
        &self,
        provider: ProviderKind,
        cancellation: &Cancellation,
    ) -> Result<ProviderStatus, WorkbenchError> {
        cancellation.check()?;
        let ProviderKind::Codex = provider else {
            return Err(no_in_app_sign_in(provider));
        };
        let _registration = self.agents.sign_in.begin(provider, cancellation)?;
        let _temporary_files = self.temporary_files_lease()?;
        let settings = persistence::settings_at(self.core.directory())?;
        providers::codex::executable::require_enabled(&settings.codex)?;
        providers::codex::account::sign_out(
            &persistence::codex_executable(&settings.codex)?,
            &self.agent_setup_directory()?,
            &settings.session_switches(),
            &cancellation.into(),
        )?;
        self.check_provider(provider, cancellation)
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
