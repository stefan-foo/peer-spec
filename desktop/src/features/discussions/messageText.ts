/**
 * A message's text as its author wrote it, for Copy on a transcript message: the Markdown body with
 * each skill mention as its `$name`, each agent or person token as its label for this reader and
 * each `#` reference as its words,
 * exactly as the message box shows the text when the message is edited (`locateProjection`). The
 * core locates the mentions and tokens; this module only asks it and projects the body.
 */
import { locatePeerTokens, locateReferences, locateSkillMentions } from "../../ipc/composer";
import { type MentionLocators, locateProjection } from "../composer/mentionProjection";
import { isOwnAgentToken } from "../composer/peerTokens";

const coreLocators: MentionLocators = {
  skills: locateSkillMentions,
  peers: locatePeerTokens,
  references: locateReferences,
};

/** The text of `body` as its author wrote it; rejects when the core cannot locate its mentions. */
export async function messageText(body: string, locate: MentionLocators = coreLocators): Promise<string> {
  return (await locateProjection(body, locate)).text;
}

/**
 * The text of a request for this reader's agent as its owner's request row shows it (SPEC-018
 * REQ-115.3): {@link messageText} without a leading token naming this reader's own agent, since the
 * row already says "asked your agent". Rejects when the core cannot locate the mentions.
 */
export async function agentRequestText(
  body: string,
  locate: MentionLocators = coreLocators,
): Promise<string> {
  const projection = await locateProjection(body, locate);
  const lead = projection.mentions[0];
  const ownAgentFirst =
    lead !== undefined &&
    lead.peer !== undefined &&
    isOwnAgentToken({ kind: lead.peer.kind, person: lead.peer.person ?? null }) &&
    projection.text.slice(0, lead.start).trim() === "";
  return ownAgentFirst ? projection.text.slice(lead.end).trimStart() : projection.text;
}
