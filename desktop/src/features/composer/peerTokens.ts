/**
 * Agent and person tokens in message text (SPEC-018 design §4.1, REQ-114.3b). Like a skill
 * mention, a token is a Markdown link that carries an identity, not display words:
 * `[@agent](peer-agent:<person id>)` names that person's agent and `[@Jana](peer-person:<person id>)`
 * names a person. The words in the link are only what an older reader sees; every interface draws
 * the label per reader from the identity ({@link peerTokenLabel}).
 *
 * This module is the desktop's side of the format until the core owns the codec beside
 * `skill_mentions.rs` (design §4.1); it decodes plain links only and does not understand code
 * spans or block quotes. Ranges are UTF-16 code units, the text area's coordinates. The agent token
 * is presentation only: whether an agent runs comes from the tag at submission, never from here.
 */
import type { PersonRef } from "../../generated/bindings";

/** What a token names: a person's agent or a person, by the core's person identity (`people.id`). */
export type PeerToken = { kind: "agent"; personId: string } | { kind: "person"; personId: string };

/**
 * The identity the core gives the person using this device (`people::SELF_PERSON_ID`); every
 * `PersonRef` with `is_self` carries it.
 */
export const ownPersonId = "self";

const schemes: Readonly<Record<PeerToken["kind"], string>> = {
  agent: "peer-agent:",
  person: "peer-person:",
};

/** The words a stored link carries for an older reader. Brackets and line breaks would end the link. */
function storedLabel(token: PeerToken, name: string): string {
  return token.kind === "agent" ? "@agent" : `@${name.replace(/[[\]\r\n]/g, "")}`;
}

/** The canonical link of a token; `name` is the person's name for a person token (ignored for an agent). */
export function encodePeerToken(token: PeerToken, name = ""): string {
  return `[${storedLabel(token, name)}](${schemes[token.kind]}${token.personId})`;
}

/** The own agent's token: the one agent token the composer inserts (other agents come with T9). */
export const ownAgentToken: PeerToken = { kind: "agent", personId: ownPersonId };

/** One token found in a body: where its link is and what it names. */
export interface LocatedPeerToken {
  start: number;
  end: number;
  token: PeerToken;
  /** The words written in the link. */
  stored: string;
}

const tokenPattern = /\[(@[^[\]\r\n]{1,128})\]\((peer-agent|peer-person):([A-Za-z0-9-]{1,64})\)/g;

/** Finds the tokens of `body` in source order. */
export function locatePeerTokens(body: string): LocatedPeerToken[] {
  const found: LocatedPeerToken[] = [];
  for (const match of body.matchAll(tokenPattern)) {
    const [link, stored = "", scheme, personId = ""] = match;
    found.push({
      start: match.index,
      end: match.index + link.length,
      token: { kind: scheme === "peer-agent" ? "agent" : "person", personId },
      stored,
    });
  }
  return found;
}

/** Whether `text` may hold a token (a pasted selection is then decoded). */
export function mayHoldPeerToken(text: string): boolean {
  return text.includes("](peer-agent:") || text.includes("](peer-person:");
}

/**
 * The label of a token for the person reading it: "@agent" for your own agent, "@‹Name›'s agent"
 * for another person's, "@‹Name›" for a person, you included (REQ-114.3b). `people` holds the
 * people the reader knows by identity. For a person token `null` means the words written in the
 * link are the label: it names someone this reader does not know, or the reader, whose own person
 * has no stored name (the words are the name they were tagged with). An agent token of someone the
 * reader does not know reads "@another person's agent".
 */
export function peerTokenLabel(token: PeerToken, people: ReadonlyMap<string, PersonRef>): string | null {
  const person = people.get(token.personId);
  const own = person?.is_self === true || token.personId === ownPersonId;
  if (token.kind === "agent") {
    if (own) return "@agent";
    // The link's words are always "@agent", which would read as the reader's own.
    return person === undefined ? "@another person's agent" : `@${person.label}'s agent`;
  }
  // The device's own person has no stored name: the link's words (their name as written) stand.
  return person === undefined || person.label === "" ? null : `@${person.label}`;
}

/** Whether a token names the reader themself (a person token highlighted for them). */
export function namesReader(token: PeerToken, people: ReadonlyMap<string, PersonRef>): boolean {
  return token.kind === "person" && people.get(token.personId)?.is_self === true;
}

/** Whether `body` holds a token of the reader's own agent. */
export function addressesOwnAgent(body: string): boolean {
  return locatePeerTokens(body).some(({ token }) => token.kind === "agent" && token.personId === ownPersonId);
}
