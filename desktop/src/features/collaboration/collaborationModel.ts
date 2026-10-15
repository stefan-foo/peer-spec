import type {
  GeneralAccess,
  JoinFailure,
  JoinMode,
  JoinStatus,
  MemberRole,
  PersonRef,
  PresenceStatus,
  ReplicaLinkStatus,
  ReplicaRole,
  ReplicaStatus,
  ShareRequest,
  ShareStatus,
} from "../../generated/bindings";
import type { PopUpOption } from "../../components";
import { personColor, personColorOf } from "./personColor";
import { presentPerson } from "./presenceModel";

/**
 * Presentation of sharing (SPEC-009 revision 2026-10-10, "Names"). Roles, access, admission,
 * codes, presence and the link state are the core's; this file only words what the core reported
 * and derives what a control may offer from it, so the Share and Join dialogs hold no rules.
 */

/** The roles a host can give, in the order the Share dialog lists them. */
export const memberRoleOptions: ReadonlyArray<PopUpOption<MemberRole>> = [
  { value: "viewer", label: "Viewer" },
  { value: "commenter", label: "Commenter" },
  { value: "editor", label: "Editor" },
];

/** What a role can do, for the role pop-up's help. */
export const roleExplanation =
  "Viewers read. Commenters also post in discussions and ask their own agents. Editors also have their agents change the documents.";

/** The label of a role a host gives. */
export function memberRoleLabel(role: MemberRole): string {
  return memberRoleOptions.find((option) => option.value === role)?.label ?? role;
}

/** The label of a person's role in a joined specification; the host is the Owner. */
export function replicaRoleLabel(role: ReplicaRole): string {
  return role;
}

/** General access choices (the Share dialog's section). */
export const generalAccessOptions: ReadonlyArray<PopUpOption<GeneralAccess>> = [
  { value: "PeopleWithAccess", label: "Only people with access" },
  { value: "AnyoneNearby", label: "Anyone nearby can ask to join" },
];

/** Join mode choices; Secured is the default. */
export const joinModeOptions: ReadonlyArray<PopUpOption<JoinMode>> = [
  { value: "secured", label: "Secured" },
  { value: "open", label: "Open" },
];

/** Why Secured exists, behind the Join mode info icon. */
export const joinModeExplanation =
  "Secured: a person who asks to join for the first time sees a code that you must see on their screen too, so you know the request is theirs. Open: you admit by name without a code. Use Open only on a network you trust.";

/** The initials of a name for an avatar: the first letters of its first two words, or "?" for none. */
export function initials(name: string): string {
  const words = name
    .trim()
    .split(/\s+/)
    .filter((word) => word !== "");
  if (words.length === 0) return "?";
  const letters = words.slice(0, 2).map((word) => Array.from(word)[0] ?? "");
  return letters.join("").toLocaleUpperCase();
}

/** One person in the avatar row. */
export interface AvatarEntry {
  key: string;
  /** The person's device key pin, which presence and code context match on; `null` for this device's person. */
  pin: string | null;
  /** Display only: two people may share a name. */
  name: string;
  /** The person's palette index (`personColor`), the same in every avatar and message (REQ-113.2). */
  color: number;
  isSelf: boolean;
  /**
   * Whether the person is connected now; `null` where that does not apply (a device asking to join),
   * whose circle is drawn neither connected nor dimmed. Only a connected person reports a file.
   */
  connected: boolean | null;
  openFile: string | null;
  /** The person's code context (D16), for example "feature/x @abc1234 · uncommitted code changes". */
  code?: string | null;
}

/**
 * This device's own person as an avatar: their own name (`name`, "You" only while none is saved) and
 * the colour of their key pin (`ownPin`, `own_key_pin`), as every other device colours them.
 */
export function selfAvatar(
  name: string | null,
  ownPin: string | null,
  connected: boolean,
  openFile: string | null,
): AvatarEntry {
  return {
    key: "self",
    pin: null,
    name: name ?? "You",
    color: personColor(ownPin ?? "self"),
    isSelf: true,
    connected,
    openFile,
  };
}

/** Another person with access (or asking to join) as an avatar, coloured by their key pin. */
export function personAvatar(
  person: { pin: string; label: string },
  connected: boolean | null,
  openFile: string | null,
): AvatarEntry {
  return {
    key: person.pin,
    pin: person.pin,
    name: person.label,
    color: personColor(person.pin),
    isSelf: false,
    connected,
    openFile,
  };
}

/**
 * A person of a transcript or of a joined specification (`PersonRef`, with their device key pin
 * `pin`) as an avatar: this device's own person as {@link selfAvatar} names them, anyone else by
 * their label; coloured as their messages are ({@link personColorOf}).
 */
export function personRefAvatar(
  person: PersonRef,
  pin: string | null,
  selfName: string | null,
  ownPin: string | null,
  connected: boolean,
  openFile: string | null,
): AvatarEntry {
  const shown = person.is_self
    ? selfAvatar(selfName, ownPin, connected, openFile)
    : personAvatar({ pin: pin ?? person.id, label: person.label }, connected, openFile);
  return { ...shown, key: person.id, pin, color: personColorOf(person, ownPin) };
}

/** The person's full name as an avatar names it: "‹Name› (you)" for this device's person. */
export function avatarName(entry: AvatarEntry): string {
  return entry.isSelf && entry.name !== "You" ? `${entry.name} (you)` : entry.name;
}

/**
 * What an avatar says besides the name: "Not connected", or the file the person views and their
 * checkout when the core reported them.
 */
export function avatarDetails(entry: AvatarEntry): string[] {
  if (!entry.connected) return ["Not connected"];
  const details: string[] = [];
  if (entry.openFile !== null) details.push(`Viewing ${entry.openFile}`);
  if (entry.code !== undefined && entry.code !== null) details.push(entry.code);
  return details;
}

/**
 * "‹Name› · viewing ‹file› · ‹branch› @‹head›"; a person who is not connected says so instead of
 * a file and a checkout.
 */
export function avatarTooltip(entry: AvatarEntry): string {
  const name = entry.isSelf ? `${entry.name} (you)` : entry.name;
  if (!entry.connected) return `${name} · not connected`;
  const parts = [name];
  if (entry.openFile !== null) parts.push(`viewing ${entry.openFile}`);
  if (entry.code !== undefined && entry.code !== null) parts.push(entry.code);
  return parts.join(" · ");
}

/**
 * The avatar row of a specification the person shares: the people with access, and the person
 * themselves only while nobody else has access (the bar is narrow, and the host needs no avatar
 * to know who they are). `selfName` is the name the person gave; it falls back to "You". Who is
 * connected and which file they view come from `presence` (SPEC-018 §7.7), matched by key pin. Each
 * person is coloured by their key pin, the person themselves by `ownPin`.
 */
export function hostAvatars(
  share: ShareStatus,
  selfName: string | null,
  presence: PresenceStatus | null,
  ownPin: string | null,
): AvatarEntry[] {
  if (share.people.length === 0) {
    const self = presentPerson(presence, { isSelf: true, pin: null });
    return [selfAvatar(selfName, ownPin, true, self?.open_file ?? null)];
  }
  return inRowOrder(
    share.people.map((person) => {
      const present = presentPerson(presence, { isSelf: false, pin: person.pin });
      return personAvatar(person, present !== null, present?.open_file ?? null);
    }),
  );
}

/**
 * The order of an avatar row: the people connected now, then those who are not, then the person
 * themselves; within each part the core's order (a joined specification's host first) stays.
 */
export function inRowOrder<Entry extends Pick<AvatarEntry, "isSelf" | "connected">>(
  entries: ReadonlyArray<Entry>,
): Entry[] {
  const rank = (entry: Entry): number => (entry.isSelf ? 2 : entry.connected === false ? 1 : 0);
  return [...entries].sort((first, second) => rank(first) - rank(second));
}

/** A person of a joined specification: their avatar and the role the core gave them (the host is the Owner). */
export type GuestPerson = AvatarEntry & { role: ReplicaRole };

/**
 * The people of a joined specification in {@link inRowOrder}: the host first among the people
 * connected (or not), as the core lists them, and the person themselves last. Who is
 * connected and which file they view come from `presence`, which is `null` while the link is not
 * connected, so then nobody shows as connected. The person themselves is named `selfName` and coloured
 * by `ownPin`, like on every other device.
 */
export function guestAvatars(
  replica: ReplicaStatus,
  presence: PresenceStatus | null,
  selfName: string | null,
  ownPin: string | null,
): GuestPerson[] {
  return inRowOrder(
    replica.people.map((entry) => {
      const present = presentPerson(presence, { isSelf: entry.person.is_self, pin: entry.pin });
      return {
        ...personRefAvatar(
          entry.person,
          entry.pin,
          selfName,
          ownPin,
          present !== null,
          present?.open_file ?? null,
        ),
        role: entry.role,
      };
    }),
  );
}

/** The visible state of a joined specification's link. */
export function linkLabel(link: ReplicaLinkStatus): string {
  if (typeof link === "object") return "Reconnecting…";
  switch (link) {
    case "Connecting":
      return "Connecting…";
    case "Connected":
      return "Connected";
    case "Paused":
      return "Paused";
    case "Left":
      return "Left";
    case "Ended":
      return "Sharing ended";
  }
}

/** What a link state means for the person, as the guest popover says it under the host's name. */
export function linkNote(link: ReplicaLinkStatus): string {
  if (typeof link === "object")
    return `Trying to reach the host again (attempt ${String(link.Reconnecting.attempt)}).`;
  switch (link) {
    case "Connecting":
      return "Connecting to the host.";
    case "Connected":
      return "Connected to the host.";
    case "Paused":
      return "Not connected to the host. Reconnect to resume.";
    case "Left":
      return "You left. The copy stays readable.";
    case "Ended":
      return "Sharing ended. The copy stays readable.";
  }
}

/** Whether Reconnect is offered: a link that is paused or that the person left (never an ended share). */
export function canReconnect(link: ReplicaLinkStatus): boolean {
  return link === "Paused" || link === "Left";
}

/** Whether Leave is offered: the person is still part of the share. */
export function canLeave(link: ReplicaLinkStatus): boolean {
  return link !== "Left" && link !== "Ended";
}

/** Whether the person may post in this joined specification's discussions (a Viewer reads only). */
export function canComment(replica: ReplicaStatus | null): boolean {
  return replica === null || replica.role !== "Viewer";
}

/**
 * Admit is available once the host could compare the codes: a Secured request needs the code
 * shown first (the core reports it as `comparison_code`), an Open one does not.
 */
export function canAdmit(request: ShareRequest): boolean {
  return !request.needs_code || request.comparison_code !== null;
}

/** "Not the device you know as ‹name›", the warning on a request whose name belongs to another device. */
export function nameConflictText(known: string): string {
  return `Not the device you know as ${known}`;
}

/** Where the Share dialog stands, from the core's share. */
export type ShareStage = "new" | "active" | "paused";

/** An ended or never-shared specification starts a new share; a paused one resumes. */
export function shareStage(share: ShareStatus | null): ShareStage {
  if (share === null || share.state === "Ended") return "new";
  return share.state === "Active" ? "active" : "paused";
}

/** Whether the specification is shared now, which the toolbar shows with people. */
export function isSharedNow(share: ShareStatus | null): share is ShareStatus {
  return share !== null && share.state === "Active";
}

/** Whether people other than this device's own take part: the specification is shared now, or it is a joined replica. */
export function isCollaborating(share: ShareStatus | null, replica: ReplicaStatus | null): boolean {
  return replica !== null || isSharedNow(share);
}

/** A pasted invitation link, trimmed; empty text is not a link. */
export function invitationLink(text: string): string | null {
  const link = text.trim();
  return link === "" ? null : link;
}

/** The name a person typed for hosts and guests, trimmed; blank is not a name. */
export function usableName(text: string): string | null {
  const name = text.trim();
  return name === "" ? null : name;
}

/** The reasons a host refused a request, as people read them. */
const refusals: Readonly<Record<string, string>> = {
  UnknownSession: "The host is no longer sharing this specification.",
  SessionEnded: "The host stopped sharing this specification.",
  InvitationUnknown: "This invitation link is not valid. Ask the host for a new one.",
  InvitationExpired: "This invitation link has expired. Ask the host for a new one.",
  InvitationConsumed: "This invitation link was already used. Ask the host for a new one.",
  OperationConflict: "This invitation belongs to another device. Ask the host for a new one.",
  PendingLimit: "The host has too many requests waiting. Try again later.",
  NameConflict:
    "The host knows another person by this name. Join with a different name, or ask the host to remove the other person first.",
  Revoked: "The host removed your access to this specification.",
  FeatureDisabled: "The host has turned collaboration off.",
  NotAdmitted: "The host did not admit you.",
  RoleDenied: "Your role does not allow this.",
  IncompatibleProtocol: "The host runs an incompatible version of Peer Spec.",
  HistoryMismatch: "Your copy and the host's histories differ. Remove the copy and join again.",
};

/** The text of a failed join (reachability, pairing and admission stay apart, REQ-018.4). */
export function joinFailureText(reason: JoinFailure): string {
  if (typeof reason === "object") {
    if ("Refused" in reason) {
      return refusals[reason.Refused.reason] ?? `The host refused the request (${reason.Refused.reason}).`;
    }
    return (
      refusals[reason.Ended.reason] ??
      `The connection ended before the specification arrived (${reason.Ended.reason}).`
    );
  }
  switch (reason) {
    case "CollaborationOff":
      return "Collaboration is off. Turn it on in Settings.";
    case "Identity":
      return "This device's identity could not be read or created.";
    case "Unreachable":
      return "The host could not be reached. Check that you are on the same network and that the host is sharing.";
    case "HostKeyChanged":
      return "The host presented a different device key than the one you know. Do not continue unless the host confirms the change.";
    case "Declined":
      return "The host declined your request.";
    case "Expired":
      return "The host did not answer in time. Ask the host to admit you and try again.";
    case "ModeDowngraded":
      return "The host offered weaker pairing than it announced, so joining was stopped.";
    case "Protocol":
      return "The host sent something this version does not understand.";
    case "Storage":
      return "This device could not save the join. Check the available disk space.";
    case "Cancelled":
      return "Joining was cancelled.";
  }
}

/** What the join dialog shows for a join in progress, from the core's status. */
export type JoinView =
  | { kind: "connecting" }
  | { kind: "compare"; code: string }
  | { kind: "waiting" }
  | { kind: "joined"; specificationId: string }
  | { kind: "failed"; message: string; cancelled: boolean };

/** Words the core's join status for the dialog; the codes are compared by people, never by code. */
export function joinView(status: JoinStatus): JoinView {
  if (typeof status === "object") {
    if ("CompareCode" in status) return { kind: "compare", code: status.CompareCode.code };
    if ("Joined" in status) return { kind: "joined", specificationId: status.Joined.specification_id };
    return {
      kind: "failed",
      message: joinFailureText(status.Failed.reason),
      cancelled: status.Failed.reason === "Cancelled",
    };
  }
  return status === "WaitingForHost" ? { kind: "waiting" } : { kind: "connecting" };
}

/** A join that no longer changes by itself: the dialog stops asking the core for its status. */
export function joinSettled(view: JoinView): boolean {
  return view.kind === "joined" || view.kind === "failed";
}

/** The text of a nearby listing's second line: who shares it and how first-time people are admitted. */
export function nearbyDetail(hostName: string, joinMode: "Secured" | "Open", knownHost: boolean): string {
  const parts = [`Shared by ${hostName}`];
  if (knownHost) parts.push("You know this host");
  else if (joinMode === "Secured") parts.push("Compares a code");
  return parts.join(" · ");
}
