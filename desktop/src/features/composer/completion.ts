/**
 * What the message box's one completion list offers (SPEC-018 design §4.2): skills for `$`, who to
 * address for `@`, the agent commands for `/` and the specification's requirements, headings and
 * files for `#` (§10). Skills and references come from catalogs the core discovers and ranks
 * (`useCompletion`); the other sources are the box's own short lists, filtered by what was typed.
 * The list, its keyboard and its placement are the same for every source.
 */
import type { AgentSkill, EncodedPeerToken, PersonRef, ReferenceCandidate } from "../../generated/bindings";
import { type AgentAction, agentOf } from "./agentTag";
import { agentCommands } from "./agentAddressing";
import type { CompletionTrigger } from "./skillToken";

/** One row of the list. */
export type CompletionItem =
  | { kind: "skill"; skill: AgentSkill }
  /** Your own agent. */
  | { kind: "agent" }
  /**
   * Another person's agent, offered only where its owner introduced it (REQ-115.1), with its token
   * as the core encoded it. `offline` greys it out: it can't be chosen while its owner is away (REQ-115.6).
   */
  | { kind: "otherAgent"; person: PersonRef; token: EncodedPeerToken; offline: boolean }
  /** A person with their token as the core encoded it. */
  | { kind: "person"; person: PersonRef; token: EncodedPeerToken }
  | { kind: "command"; command: AgentAction; name: string; description: string }
  /** A requirement, heading or file of the specification, with its reference as the core encoded it. */
  | { kind: "reference"; reference: ReferenceCandidate };

/** A source of rows the box lists without a provider: `@` and `/`. */
export interface LocalCompletionSource {
  trigger: Exclude<CompletionTrigger, "$" | "#">;
  /** The rows for what was typed after the trigger, in the order shown. */
  items: (query: string) => ReadonlyArray<CompletionItem>;
}

/** A row's identity among the rows shown. */
export function itemKey(item: CompletionItem): string {
  switch (item.kind) {
    case "skill":
      return `skill:${item.skill.path}`;
    case "agent":
      return "agent";
    case "otherAgent":
      return `agent:${item.person.id}`;
    case "person":
      return `person:${item.person.id}`;
    case "command":
      return `command:${item.command}`;
    case "reference":
      return `reference:${item.reference.source}`;
  }
}

/** What a row shows: its name, a quieter note beside it, a description line and a tooltip. */
export function itemPresentation(item: CompletionItem): {
  name: string;
  note: string;
  description: string;
  title: string;
  /** Why the row can't be chosen (it is greyed out and the tooltip says so); `null` when it can. */
  unavailable: string | null;
} {
  switch (item.kind) {
    case "skill":
      return {
        name: item.skill.name,
        note: item.skill.origin,
        description: item.skill.description,
        title: item.skill.path,
        unavailable: null,
      };
    case "agent":
      return {
        name: "Agent",
        note: "",
        description: "Your agent",
        title: "Ask your agent",
        unavailable: null,
      };
    case "otherAgent": {
      const unavailable = item.offline ? `${item.person.label} is offline` : null;
      return {
        name: agentOf(item.person),
        note: "",
        description: `Send this to ${agentOf(item.person)}`,
        title: unavailable ?? agentOf(item.person),
        unavailable,
      };
    }
    case "person":
      return {
        name: item.person.label,
        note: "",
        description: "Notify this person",
        title: item.person.label,
        unavailable: null,
      };
    case "command":
      return {
        name: item.name,
        note: "",
        description: item.description,
        title: item.description,
        unavailable: null,
      };
    case "reference":
      return {
        name: item.reference.name,
        note: item.reference.path,
        description: referenceDescription(item.reference),
        title: item.reference.path,
        unavailable: null,
      };
  }
}

/** The description line of a reference row: a requirement's title, else what kind of target it is. */
function referenceDescription(reference: ReferenceCandidate): string {
  switch (reference.kind) {
    case "requirement":
      return reference.title === "" ? "Requirement" : reference.title;
    case "heading":
      return "Section";
    case "file":
      return "File";
    case "passage":
      return "Passage";
  }
}

/** Whether `name` matches what was typed: any of its words starts with it, ignoring case. */
function matches(name: string, query: string): boolean {
  if (query === "") return true;
  const folded = query.toLocaleLowerCase();
  return name
    .toLocaleLowerCase()
    .split(/[\s'’-]+/u)
    .some((word) => word.startsWith(folded));
}

/** A person the `@` list offers, with their token as the core encoded it. */
export interface AddressablePerson {
  person: PersonRef;
  token: EncodedPeerToken;
}

/** The agent the text already tags, so the list does not offer that agent again; a plain value, so it compares by content. */
export type TaggedAgent = "own" | `person:${string}` | null;

/** The {@link TaggedAgent} of the agent token the text holds: yours, another person's, or none. */
export function taggedAgentOf(owner: PersonRef | "own" | null): TaggedAgent {
  return owner === null || owner === "own" ? owner : `person:${owner.id}`;
}

/**
 * The `@` source: your agent first (unless the text already holds its token, REQ-114.3), then the
 * other people's agents introduced in this discussion (REQ-115.1; `isOffline` greys out an owner who
 * is away, REQ-115.6; the tagged one is not offered again), then the people of a shared discussion
 * by name.
 */
export function addressingSource(
  people: ReadonlyArray<AddressablePerson>,
  introducedAgents: ReadonlyArray<AddressablePerson>,
  tagged: TaggedAgent,
  isOffline: (person: PersonRef) => boolean,
): LocalCompletionSource {
  return {
    trigger: "@",
    items: (query) => [
      ...(tagged === "own" || !matches("agent", query) ? [] : [{ kind: "agent" } as const]),
      ...introducedAgents
        .filter(
          ({ person }) =>
            !person.is_self && tagged !== `person:${person.id}` && matches(agentOf(person), query),
        )
        .map(
          ({ person, token }) => ({ kind: "otherAgent", person, token, offline: isOffline(person) }) as const,
        ),
      ...people
        .filter(({ person }) => !person.is_self && matches(person.label, query))
        .map(({ person, token }) => ({ kind: "person", person, token }) as const),
    ],
  };
}

/** The `/` source: `/ask` and `/edit` with their descriptions. */
export const commandSource: LocalCompletionSource = {
  trigger: "/",
  items: (query) =>
    agentCommands
      .filter((command) => command.name.slice(1).startsWith(query.toLocaleLowerCase()))
      .map((command) => ({ kind: "command", ...command }) as const),
};

/** What the empty list says for a trigger. */
export function emptyListText(trigger: CompletionTrigger, loading: boolean): string {
  if (trigger === "$") return loading ? "Loading skills…" : "No matching skills";
  if (trigger === "#") return loading ? "Loading references…" : "No matching references";
  return trigger === "@" ? "No one matches" : "No matching command";
}
