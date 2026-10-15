import type {
  MemberRole,
  PendingJoinCount,
  PresenceStatus,
  SharePerson,
  ShareRequest,
  ShareStatus,
} from "../../generated/bindings";
import { canAdmit, memberRoleLabel } from "./collaborationModel";
import { presentPerson } from "./presenceModel";

/**
 * Join requests as the Share button, the people popover, the toast, the sidebar and Home show them
 * (SPEC-018 REQ-111). Who may join, when Admit is allowed and when a request ends are the core's; this
 * file words what the core reported and keeps the one admission rule the Share dialog and the popover
 * share.
 */

/** One request of a hosted specification, with what identifies it for the window's lifetime. */
export interface JoinRequestEntry {
  /** The share's session and the request's number: numbers start again with a new session. */
  key: string;
  specificationId: string;
  request: ShareRequest;
}

/** The identity of a request across reads: its session and its number. */
export function requestKey(
  share: Pick<ShareStatus, "session">,
  request: Pick<ShareRequest, "request">,
): string {
  return `${share.session}:${String(request.request)}`;
}

/**
 * The requests still asking to join: the core lists an expired request for a moment so its row can
 * say so (REQ-111.7), but it no longer counts, announces or needs anyone.
 */
export function askingRequests(pending: ReadonlyArray<ShareRequest>): ShareRequest[] {
  return pending.filter((request) => !request.expired);
}

/** Every request of `shares` still asking to join, in the core's order. */
export function joinRequestEntries(shares: ReadonlyArray<ShareStatus>): JoinRequestEntry[] {
  return shares.flatMap((share) =>
    share.state === "Active"
      ? askingRequests(share.pending).map((request) => ({
          key: requestKey(share, request),
          specificationId: share.specification_id,
          request,
        }))
      : [],
  );
}

/**
 * The requests among `entries` this window has not announced yet, and the announced set with them.
 * A request is announced (toast, attention) once for the window's lifetime, whatever reads follow.
 */
export function announce(
  entries: ReadonlyArray<JoinRequestEntry>,
  seen: ReadonlySet<string>,
): { fresh: JoinRequestEntry[]; seen: Set<string> } {
  const fresh = entries.filter((entry) => !seen.has(entry.key));
  return { fresh, seen: new Set([...seen, ...fresh.map((entry) => entry.key)]) };
}

/** Pending requests per specification, from `pending_join_counts`; a specification without any is absent. */
export function pendingBySpecification(counts: ReadonlyArray<PendingJoinCount>): ReadonlyMap<string, number> {
  return new Map(
    counts.filter((count) => count.pending > 0).map((count) => [count.specification_id, count.pending]),
  );
}

/** Both list the same requests in the same order. */
export function sameRequests(
  first: ReadonlyArray<JoinRequestEntry>,
  second: ReadonlyArray<JoinRequestEntry>,
): boolean {
  return (
    first.length === second.length &&
    first.every((entry, index) => {
      const other = second[index];
      return (
        other !== undefined &&
        other.key === entry.key &&
        other.request.label === entry.request.label &&
        other.request.comparison_code === entry.request.comparison_code
      );
    })
  );
}

/**
 * The requests a specification's sidebar row marks with a dot (REQ-111.5): its pending requests while
 * it is not the specification shown, whose Share button carries them; `null` for no dot.
 */
export function sidebarJoinCount(
  pending: ReadonlyMap<string, number>,
  specificationId: string,
  shownSpecificationId: string | null,
): number | null {
  if (specificationId === shownSpecificationId) return null;
  return pending.get(specificationId) ?? null;
}

/** "1 person asking to join", the sidebar dot's tooltip and the row's accessible name. */
export function joinDotLabel(count: number): string {
  return count === 1 ? "1 person asking to join" : `${String(count)} people asking to join`;
}

/** "Mina is asking to join". */
export function askingToJoinText(label: string): string {
  return `${label} is asking to join`;
}

/**
 * The Share button's tooltip: the first requester while requests are pending (REQ-111.1), else what
 * the button does.
 */
export function shareButtonTooltip(pending: ReadonlyArray<ShareRequest>, paused: boolean): string {
  const first = pending[0];
  if (first === undefined) return paused ? "Sharing is paused" : "Share this specification";
  const others = pending.length - 1;
  return others === 0
    ? askingToJoinText(first.label)
    : `${first.label} and ${String(others)} ${others === 1 ? "other are" : "others are"} asking to join`;
}

/** The second line of a request: a first-time device, and how it found the share. */
export function requestDetail(request: ShareRequest): string {
  return `New device · ${request.invited ? "invite link" : "nearby"}`;
}

/**
 * A request's age (REQ-111.2), from the arrival time the core recorded: "40 s ago", "2 min ago";
 * "Expired" once the core marked it so (REQ-111.7). The age never decides expiry.
 */
export function requestAge(request: Pick<ShareRequest, "arrived_at_ms" | "expired">, nowMs: number): string {
  if (request.expired) return "Expired";
  const seconds = Math.max(0, Math.floor((nowMs - request.arrived_at_ms) / 1000));
  return seconds < 60 ? `${String(seconds)} s ago` : `${String(Math.floor(seconds / 60))} min ago`;
}

/**
 * The code a request shows and whether Admit is available (SPEC-009 REQ-084.3): a Secured request
 * needs its comparison code on screen first, whether the status carries it or this view took it with
 * `show_share_code` just now.
 */
export function requestAdmission(
  request: ShareRequest,
  shownCode: string | null,
): { code: string | null; admissible: boolean } {
  const code = request.comparison_code ?? shownCode;
  return { code, admissible: canAdmit({ ...request, comparison_code: code }) };
}

/** A person of the popover's people list: their role and, while present, the file they view or "away". */
export function personMeta(person: SharePerson, presence: PresenceStatus | null): string {
  const role = memberRoleLabel(person.role);
  const present = presentPerson(presence, { isSelf: false, pin: person.pin });
  if (present === null) return `${role} · not connected`;
  return present.open_file === null ? role : `${role} · ${present.open_file}`;
}

/** Whether the share is advertised to nearby devices (REQ-112.4). */
export function visibleNearby(share: ShareStatus): boolean {
  return share.general_access === "AnyoneNearby";
}

/** The role a request is admitted with until the host picks another. */
export const defaultAdmitRole: MemberRole = "viewer";
