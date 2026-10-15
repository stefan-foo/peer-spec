import type {
  CodeContextStatus,
  CollaborationProfile,
  CollaborationState,
  GeneralAccess,
  JoinId,
  JoinStatus,
  JoinTarget,
  MemberRole,
  NearbyShare,
  PendingJoinCount,
  PresenceStatus,
  ReplicaStatus,
  ShareOptions,
  SharedCheckout,
  ShareStatus,
  SuggestedCheckout,
} from "../generated/bindings";
import { call } from "./host";

/** Reads the optional capability without starting networking or discovering a provider. */
export function collaborationState(): Promise<CollaborationState> {
  return call("collaboration_state");
}

/** The core fences and stops owned work, persists the choice and returns its visible state. */
export function setCollaborationEnabled(enabled: boolean): Promise<CollaborationState> {
  return call("set_collaboration_enabled", { enabled });
}

/** `suggested_display_name`: the operating-system user, which prefills "Your name" until one is chosen. */
export function suggestedDisplayName(): Promise<string | null> {
  return call("suggested_display_name");
}

/** `collaboration_profile`: the person's saved name for shared specifications, if they chose one. */
export function collaborationProfile(): Promise<CollaborationProfile> {
  return call("collaboration_profile");
}

/** `save_collaboration_profile`: the core validates the name (1 to 128 bytes, not blank). */
export function saveCollaborationProfile(profile: CollaborationProfile): Promise<null> {
  return call("save_collaboration_profile", { profile });
}

// The Share dialog (host). Each call returns the share as the dialog shows it, or nothing.

/** `share_specification`: starts the session; refused while the specification is shared or paused. */
export function shareSpecification(specificationId: string, options: ShareOptions): Promise<ShareStatus> {
  return call("share_specification", { specification_id: specificationId, options });
}

/** `share_status`: `null` for a specification that was never shared. */
export function shareStatus(specificationId: string): Promise<ShareStatus | null> {
  return call("share_status", { specification_id: specificationId });
}

/** `resume_sharing`: continues a paused share with its stored session and people. */
export function resumeSharing(specificationId: string): Promise<ShareStatus> {
  return call("resume_sharing", { specification_id: specificationId });
}

/** `set_share_options`: `null` keeps a choice. */
export function setShareOptions(
  specificationId: string,
  generalAccess: GeneralAccess | null,
  autoApply: boolean | null,
): Promise<ShareStatus> {
  return call("set_share_options", {
    specification_id: specificationId,
    general_access: generalAccess,
    auto_apply: autoApply,
  });
}

/** `set_share_access`: a role for a known person, or `null` to remove their access. */
export function setShareAccess(
  specificationId: string,
  pin: string,
  role: MemberRole | null,
): Promise<ShareStatus> {
  return call("set_share_access", { specification_id: specificationId, pin, role });
}

/** `admit_share_request`: admits a first-time device with a role. */
export function admitShareRequest(
  specificationId: string,
  request: number,
  role: MemberRole,
): Promise<ShareStatus> {
  return call("admit_share_request", { specification_id: specificationId, request, role });
}

/** `decline_share_request`: nothing about the device is remembered. */
export function declineShareRequest(specificationId: string, request: number): Promise<ShareStatus> {
  return call("decline_share_request", { specification_id: specificationId, request });
}

/** `show_share_code`: the comparison code of a Secured request; showing it is recorded by the core. */
export function showShareCode(specificationId: string, request: number): Promise<string> {
  return call("show_share_code", { specification_id: specificationId, request });
}

/** `create_share_invitation`: a link valid for 10 minutes and for one device. */
export function createShareInvitation(specificationId: string): Promise<string> {
  return call("create_share_invitation", { specification_id: specificationId });
}

/** `stop_sharing`: ends the session for connected people. */
export function stopSharing(specificationId: string): Promise<null> {
  return call("stop_sharing", { specification_id: specificationId });
}

/** `set_host_open_file`: the file the host has open (`null`: none), shown to everyone in the share. */
export function setHostOpenFile(specificationId: string, relativePath: string | null): Promise<null> {
  return call("set_host_open_file", { specification_id: specificationId, relative_path: relativePath });
}

/** `pending_join_counts`: pending join requests per hosted specification (only those with some); re-read on `ShareChanged`. */
export function pendingJoinCounts(): Promise<PendingJoinCount[]> {
  return call("pending_join_counts");
}

/** `presence_status`: who is present, from memory; `null` while not shared now or not connected. Re-read on `PresenceChanged`. */
export function presenceStatus(specificationId: string): Promise<PresenceStatus | null> {
  return call("presence_status", { specification_id: specificationId });
}

/**
 * `set_typing`: this person is typing in `discussion` of a shared or joined specification (`null`:
 * stopped). Carries no text; the core keeps a 5 s lease (SPEC-018 REQ-119.3).
 */
export function setTyping(specificationId: string, discussion: string | null): Promise<null> {
  return call("set_typing", { specification_id: specificationId, discussion });
}

/** `own_key_pin`: this device's key pin once a collaboration key exists; never creates one. */
export function ownKeyPin(): Promise<string | null> {
  return call("own_key_pin");
}

// The Join dialog and joined specifications (guest).

/** `start_nearby_browse`: while the Join dialog is open only. */
export function startNearbyBrowse(): Promise<null> {
  return call("start_nearby_browse");
}

/** `nearby_shares`: the listings found so far; untrusted until pairing proves the host. */
export function nearbyShares(): Promise<NearbyShare[]> {
  return call("nearby_shares");
}

/** `stop_nearby_browse`: the Join dialog closed. */
export function stopNearbyBrowse(): Promise<null> {
  return call("stop_nearby_browse");
}

/** `begin_join`: starts a join on its own thread; follow it with {@link joinStatus}. */
export function beginJoin(target: JoinTarget, displayName: string): Promise<JoinId> {
  return call("begin_join", { target, display_name: displayName });
}

/** `join_status`: where a join is. */
export function joinStatus(join: JoinId): Promise<JoinStatus> {
  return call("join_status", { join });
}

/** `cancel_join`: also "Codes differ". */
export function cancelJoin(join: JoinId): Promise<null> {
  return call("cancel_join", { join });
}

/** `leave_share`: the joined specification stays readable. */
export function leaveShare(specificationId: string): Promise<null> {
  return call("leave_share", { specification_id: specificationId });
}

/** `reconnect_share`: connects a paused or left replica again. */
export function reconnectShare(specificationId: string): Promise<null> {
  return call("reconnect_share", { specification_id: specificationId });
}

/** `retry_message`: sends the person's own message that the host refused ("Not sent") again. */
export function retryMessage(messageId: string): Promise<null> {
  return call("retry_message", { message_id: messageId });
}

/** `replica_status`: `null` for a specification that is not a joined one. */
export function replicaStatus(specificationId: string): Promise<ReplicaStatus | null> {
  return call("replica_status", { specification_id: specificationId });
}

/** `set_replica_open_file`: the file this person has open in a joined specification. */
export function setReplicaOpenFile(specificationId: string, relativePath: string | null): Promise<null> {
  return call("set_replica_open_file", { specification_id: specificationId, relative_path: relativePath });
}

/** `collaboration_context`: everyone's code context compared with the host's; `null` when not shared now. */
export function collaborationContext(specificationId: string): Promise<CodeContextStatus | null> {
  return call("collaboration_context", { specification_id: specificationId });
}

/**
 * `shared_checkout`: the project this device would act on for the code of a person on `branch`
 * (`null`: detached) in a shared specification, and why a switch to it would be refused now.
 * Reads Git metadata only, never the network.
 */
export function sharedCheckout(specificationId: string, branch: string | null): Promise<SharedCheckout> {
  return call("shared_checkout", { specification_id: specificationId, branch });
}

/** `suggested_replica_checkouts`: local projects of the repository the host shares. */
export function suggestedReplicaCheckouts(specificationId: string): Promise<SuggestedCheckout[]> {
  return call("suggested_replica_checkouts", { specification_id: specificationId });
}

/** `link_replica_checkout`: links this person's checkout; a different repository is refused. */
export function linkReplicaCheckout(specificationId: string, path: string): Promise<null> {
  return call("link_replica_checkout", { specification_id: specificationId, path });
}

/** `unlink_replica_checkout`: the joined specification's agents read no code afterwards. */
export function unlinkReplicaCheckout(specificationId: string): Promise<null> {
  return call("unlink_replica_checkout", { specification_id: specificationId });
}
