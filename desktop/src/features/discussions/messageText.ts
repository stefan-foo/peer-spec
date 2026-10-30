/**
 * A message's text as its author wrote it, for Copy on a transcript message: the Markdown body with
 * each skill mention as its `$name`, each agent or person token as its label for this reader and
 * each `#` reference as its words,
 * exactly as the message box shows the text when the message is edited (`locateProjection`). The
 * core locates the mentions and tokens; this module only asks it and projects the body.
 */
import {
  locateExtensionCommands,
  locatePeerTokens,
  locateReferences,
  locateSkillMentions,
} from "../../ipc/composer";
import { type MentionLocators, locateProjection } from "../composer/mentionProjection";

const coreLocators: MentionLocators = {
  skills: locateSkillMentions,
  peers: locatePeerTokens,
  references: locateReferences,
  commands: locateExtensionCommands,
};

/** The text of `body` as its author wrote it; rejects when the core cannot locate its mentions. */
export async function messageText(body: string, locate: MentionLocators = coreLocators): Promise<string> {
  return (await locateProjection(body, locate)).text;
}
