/**
 * A message's text as its author wrote it, for Copy on a transcript message: the Markdown body with
 * each skill mention as its `$name` and each agent or person token as its label for this reader,
 * exactly as the message box shows the text when the message is edited (`projectBody`). The core
 * locates the mentions and tokens; this module only asks it and projects the body.
 */
import type { LocatedPeerToken, LocatedSkillMention } from "../../generated/bindings";
import { locatePeerTokens, locateSkillMentions } from "../../ipc/composer";
import { projectBody } from "../composer/mentionProjection";
import { mayHoldPeerToken } from "../composer/peerTokens";

/** Where the mentions and tokens of a body come from: the core, unless a test says otherwise. */
export interface MessageTextLocators {
  skills: (body: string) => Promise<LocatedSkillMention[]>;
  peers: (body: string) => Promise<LocatedPeerToken[]>;
}

const coreLocators: MessageTextLocators = { skills: locateSkillMentions, peers: locatePeerTokens };

/** The text of `body` as its author wrote it; rejects when the core cannot locate its mentions. */
export async function messageText(body: string, locate: MessageTextLocators = coreLocators): Promise<string> {
  if (body.trim() === "") return body;
  const skills = await locate.skills(body);
  const peers = mayHoldPeerToken(body) ? await locate.peers(body) : [];
  return projectBody(body, skills, peers).text;
}
