/**
 * Agent and person tokens in message text (SPEC-018 design §4.1, REQ-114.3b), as the composer
 * presents them. A token is a Markdown link that names a person's agent or a person by key pin;
 * the core owns the format: it encodes a chosen token (`encode_peer_token`), finds the tokens of a
 * text and labels each for this reader (`locate_peer_tokens`), and renders them in the transcript.
 * This module only holds what the composer shows for one. The agent token is presentation only:
 * whether an agent runs comes from the tag at submission, never from the text.
 */
import type { LocatedPeerToken, PeerTokenKind, PersonRef } from "../../generated/bindings";

/**
 * What a token names: a person's agent or a person, by key pin. `person` is the local person the
 * pin names when the composer knows them (a located token's, or the person chosen from the list);
 * it is how another person's agent token tells whose agent is tagged.
 */
export interface PeerToken {
  kind: PeerTokenKind;
  pin: string;
  person?: PersonRef | null;
}

/** The other person whose agent a token names (REQ-115.2); absent for any other token, your own agent included. */
export function otherAgentOwner(token: PeerToken | undefined): PersonRef | undefined {
  if (token?.kind !== "agent" || token.person == null || token.person.is_self) return undefined;
  return token.person;
}

/** Whether `text` may hold a token, so the core is asked to locate them only then. */
export function mayHoldPeerToken(text: string): boolean {
  return text.includes("](peer-agent:") || text.includes("](peer-person:");
}

/** The tooltip of a token: whom its label (the core's, for this reader) names. */
export function peerTokenTitle(label: string, ownAgent: boolean): string {
  return ownAgent ? "Your agent" : label.slice(1);
}

/** Whether a located token names the reader's own agent. */
export function isOwnAgentToken(token: Pick<LocatedPeerToken, "kind" | "person">): boolean {
  return token.kind === "agent" && token.person?.is_self === true;
}
