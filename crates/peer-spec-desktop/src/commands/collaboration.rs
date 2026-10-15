//! Thin optional-capability commands. The core owns persistence, generation fencing and teardown.
//!
//! Sharing a specification (host: the Share dialog) and joining one (guest: the Join dialog and
//! the joined specification) are forwards of one core call each; roles, access, codes, presence
//! and message states are the core's (SPEC-009 revision 2026-10-10).
use super::{submit, workbench};
use crate::state::LaunchedWorkbench;
use peer_spec_core::collaboration::code_context::CodeContextStatus;
use peer_spec_core::collaboration::hosting::{
    GeneralAccess, PendingJoinCount, ShareOptions, ShareStatus,
};
use peer_spec_core::collaboration::lifecycle::CollaborationState;
use peer_spec_core::collaboration::person_code::SharedCheckout;
use peer_spec_core::collaboration::presence::PresenceStatus;
use peer_spec_core::collaboration::replica::{
    JoinId, JoinStatus, JoinTarget, NearbyShare, ReplicaStatus, SuggestedCheckout,
};
use peer_spec_core::collaboration::trust::MemberRole;
use peer_spec_core::preferences::CollaborationProfile;
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

#[tauri::command(rename_all = "snake_case")]
pub async fn collaboration_state(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<CollaborationState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.collaboration_state()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_collaboration_enabled(
    launched: State<'_, LaunchedWorkbench>,
    enabled: bool,
) -> Result<CollaborationState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.set_collaboration_enabled(enabled)
    })
    .await
}

/// The name suggested for a person who has not chosen one: the operating-system user. The core
/// stores only what the person chose; the interface prefills this suggestion.
#[tauri::command(rename_all = "snake_case")]
pub async fn suggested_display_name() -> Result<Option<String>, WorkbenchFailure> {
    Ok(["USERNAME", "USER"]
        .into_iter()
        .filter_map(|variable| std::env::var(variable).ok())
        .map(|name| name.trim().to_owned())
        .find(|name| !name.is_empty()))
}

/// The person's saved name for shared specifications, if they chose one.
#[tauri::command(rename_all = "snake_case")]
pub async fn collaboration_profile(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<CollaborationProfile, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.collaboration_profile()
    })
    .await
}

/// Replaces the person's saved name for shared specifications.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_collaboration_profile(
    launched: State<'_, LaunchedWorkbench>,
    profile: CollaborationProfile,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_collaboration_profile(profile)
    })
    .await
}

/// Shares a specification: starts its session and, for General access "anyone nearby", announces
/// it. Refused while it is shared or paused (use `resume_sharing`).
#[tauri::command(rename_all = "snake_case")]
pub async fn share_specification(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    options: ShareOptions,
) -> Result<ShareStatus, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.share_specification(&specification_id, options)
    })
    .await
}

/// The share of a specification as the Share dialog shows it; `None` if never shared.
#[tauri::command(rename_all = "snake_case")]
pub async fn share_status(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Option<ShareStatus>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.share_status(&specification_id)
    })
    .await
}

/// Continues a paused share with its stored session, people and log.
#[tauri::command(rename_all = "snake_case")]
pub async fn resume_sharing(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<ShareStatus, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.resume_sharing(&specification_id)
    })
    .await
}

/// Changes General access and Apply agent edits automatically; `null` keeps a choice.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_share_options(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    general_access: Option<GeneralAccess>,
    auto_apply: Option<bool>,
) -> Result<ShareStatus, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_share_options(&specification_id, general_access, auto_apply)
    })
    .await
}

/// Gives a known person a role, changes it, or with `null` removes their access.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_share_access(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    pin: String,
    role: Option<MemberRole>,
) -> Result<ShareStatus, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_share_access(&specification_id, &pin, role)
    })
    .await
}

/// Admits a first-time device with a role.
#[tauri::command(rename_all = "snake_case")]
pub async fn admit_share_request(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    request: u64,
    role: MemberRole,
) -> Result<ShareStatus, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.admit_share_request(&specification_id, request, role)
    })
    .await
}

/// Declines a pending request.
#[tauri::command(rename_all = "snake_case")]
pub async fn decline_share_request(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    request: u64,
) -> Result<ShareStatus, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.decline_share_request(&specification_id, request)
    })
    .await
}

/// The comparison code of a pending Secured request, for display; showing it is recorded.
#[tauri::command(rename_all = "snake_case")]
pub async fn show_share_code(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    request: u64,
) -> Result<String, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.show_share_code(&specification_id, request)
    })
    .await
}

/// An invite link to the active share, valid for 10 minutes and for one device.
#[tauri::command(rename_all = "snake_case")]
pub async fn create_share_invitation(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<String, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.create_share_invitation(&specification_id)
    })
    .await
}

/// Stops sharing: ends the session for connected people and records the share as ended.
#[tauri::command(rename_all = "snake_case")]
pub async fn stop_sharing(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.stop_sharing(&specification_id)
    })
    .await
}

/// Sets the file the host has open (`null`: none), shown to everyone in the share.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_host_open_file(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: Option<String>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.set_host_open_file(&specification_id, relative_path)
    })
    .await
}

/// The number of pending join requests per specification this device hosts now (only those
/// with requests), from memory; re-read on `ShareChanged`.
#[tauri::command(rename_all = "snake_case")]
pub async fn pending_join_counts(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<PendingJoinCount>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        Ok(workbench.pending_join_counts())
    })
    .await
}

/// Who is present in a shared or joined specification, from memory; `null` while it is not
/// shared now or not connected. Re-read on `PresenceChanged`.
#[tauri::command(rename_all = "snake_case")]
pub async fn presence_status(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Option<PresenceStatus>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        Ok(workbench.presence_status(&specification_id))
    })
    .await
}

/// Reports that this person is typing in `discussion` of a shared or joined specification
/// (`null`: stopped). Called at most every 3 s per discussion while typing; carries no text.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_typing(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    discussion: Option<String>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.set_typing(&specification_id, discussion)
    })
    .await
}

/// This device's key pin once a collaboration key exists; `null` before. Never creates the key.
#[tauri::command(rename_all = "snake_case")]
pub async fn own_key_pin(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Option<String>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.own_key_pin()).await
}

/// Starts looking for nearby shares; the Join dialog calls it on open.
#[tauri::command(rename_all = "snake_case")]
pub async fn start_nearby_browse(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| workbench.start_nearby_browse()).await
}

/// The shares found nearby so far.
#[tauri::command(rename_all = "snake_case")]
pub async fn nearby_shares(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<NearbyShare>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.nearby_shares()).await
}

/// Ends the nearby search; the Join dialog calls it on close.
#[tauri::command(rename_all = "snake_case")]
pub async fn stop_nearby_browse(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| workbench.stop_nearby_browse()).await
}

/// Starts a join on its own thread and returns its identity at once.
#[tauri::command(rename_all = "snake_case")]
pub async fn begin_join(
    launched: State<'_, LaunchedWorkbench>,
    target: JoinTarget,
    display_name: String,
) -> Result<JoinId, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.begin_join(target, display_name)
    })
    .await
}

/// Where a join is.
#[tauri::command(rename_all = "snake_case")]
pub async fn join_status(
    launched: State<'_, LaunchedWorkbench>,
    join: JoinId,
) -> Result<JoinStatus, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.join_status(&join)).await
}

/// Cancels a join ("Codes differ" too).
#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_join(
    launched: State<'_, LaunchedWorkbench>,
    join: JoinId,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| workbench.cancel_join(&join)).await
}

/// Leaves a joined specification; its replica stays readable.
#[tauri::command(rename_all = "snake_case")]
pub async fn leave_share(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.leave_share(&specification_id)
    })
    .await
}

/// Connects a paused or left replica again.
#[tauri::command(rename_all = "snake_case")]
pub async fn reconnect_share(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.reconnect_share(&specification_id)
    })
    .await
}

/// Sends the person's own message that a joined specification's host refused ("Not sent") again.
#[tauri::command(rename_all = "snake_case")]
pub async fn retry_message(
    launched: State<'_, LaunchedWorkbench>,
    message_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.retry_message(&message_id)
    })
    .await
}

/// The sharing state of a joined specification; `None` for a specification that is not one.
#[tauri::command(rename_all = "snake_case")]
pub async fn replica_status(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Option<ReplicaStatus>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.replica_status(&specification_id)
    })
    .await
}

/// Sets the file this person has open in a joined specification (`null`: none).
#[tauri::command(rename_all = "snake_case")]
pub async fn set_replica_open_file(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: Option<String>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.set_replica_open_file(&specification_id, relative_path)
    })
    .await
}

/// Everyone's code context in a shared or joined specification compared with the host's
/// (SPEC-009 D16); `null` when it is not shared now or not connected.
#[tauri::command(rename_all = "snake_case")]
pub async fn collaboration_context(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Option<CodeContextStatus>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.collaboration_context(&specification_id)
    })
    .await
}

/// Where this device would act on the code of a person on `branch` (`null`: detached) in a
/// shared specification, and why a switch would be refused now. Reads Git metadata, never the
/// network; the interface reads it when a person's menu opens.
#[tauri::command(rename_all = "snake_case")]
pub async fn shared_checkout(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    branch: Option<String>,
) -> Result<SharedCheckout, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.shared_checkout(&specification_id, branch.as_deref(), &cancellation)
    })
    .await
}

/// Local projects of the repository the host of a joined specification shares. Reads Git.
#[tauri::command(rename_all = "snake_case")]
pub async fn suggested_replica_checkouts(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Vec<SuggestedCheckout>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |_| {
        workbench.suggested_replica_checkouts(&specification_id)
    })
    .await
}

/// Links this person's own checkout of the host's repository to a joined specification; a
/// different repository is refused. Reads Git.
#[tauri::command(rename_all = "snake_case")]
pub async fn link_replica_checkout(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    path: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |_| {
        workbench.link_replica_checkout(&specification_id, &path)
    })
    .await
}

/// Removes the checkout linked to a joined specification.
#[tauri::command(rename_all = "snake_case")]
pub async fn unlink_replica_checkout(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.unlink_replica_checkout(&specification_id)
    })
    .await
}
