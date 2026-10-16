/**
 * Person tokens in message text (SPEC-018 design §4.1, REQ-114.3b), as the composer presents them.
 * A token is a Markdown link that names a person by key pin; the core owns the format: it encodes
 * a chosen token (`encode_peer_token`), finds the tokens of a text and labels each for this reader
 * (`locate_peer_tokens`), and renders them in the transcript. This module only holds what the
 * composer shows for one.
 */
import type { PersonRef } from "../../generated/bindings";

/**
 * The person a token names, by key pin. `person` is the local person the pin names when the
 * composer knows them (a located token's, or the person chosen from the list).
 */
export interface PeerToken {
  pin: string;
  person?: PersonRef | null;
}

/** Whether `text` may hold a token, so the core is asked to locate them only then. */
export function mayHoldPeerToken(text: string): boolean {
  return text.includes("](peer-person:");
}

/** The tooltip of a token: whom its label (the core's, for this reader) names. */
export function peerTokenTitle(label: string): string {
  return label.slice(1);
}
