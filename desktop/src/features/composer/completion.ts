/**
 * What the message box's one completion list offers (SPEC-018 design §4.2): skills for `$`, who to
 * address for `@` and the agent commands for `/`. Skills come from the provider's catalog, ranked
 * by the core (`useCompletion`); the other sources are the box's own short lists, filtered by what
 * was typed. A further source (`#` references, T11) adds a trigger in `skillToken.ts`, an item kind
 * here and its rows; the list, its keyboard and its placement stay the same.
 */
import type { AgentSkill, EncodedPeerToken, PersonRef } from "../../generated/bindings";
import type { AgentAction } from "./agentTag";
import { agentCommands } from "./agentAddressing";
import type { CompletionTrigger } from "./skillToken";

/** One row of the list. */
export type CompletionItem =
  | { kind: "skill"; skill: AgentSkill }
  /** Your own agent. Other people's agents join the list only where their owner introduced them (T9). */
  | { kind: "agent" }
  /** A person with their token as the core encoded it. */
  | { kind: "person"; person: PersonRef; token: EncodedPeerToken }
  | { kind: "command"; command: AgentAction; name: string; description: string };

/** A source of rows the box lists without a provider: `@` and `/`. */
export interface LocalCompletionSource {
  trigger: Exclude<CompletionTrigger, "$">;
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
    case "person":
      return `person:${item.person.id}`;
    case "command":
      return `command:${item.command}`;
  }
}

/** What a row shows: its name, a quieter note beside it, a description line and a tooltip. */
export function itemPresentation(item: CompletionItem): {
  name: string;
  note: string;
  description: string;
  title: string;
} {
  switch (item.kind) {
    case "skill":
      return {
        name: item.skill.name,
        note: item.skill.origin,
        description: item.skill.description,
        title: item.skill.path,
      };
    case "agent":
      return { name: "Agent", note: "", description: "Your agent", title: "Ask your agent" };
    case "person":
      return {
        name: item.person.label,
        note: "",
        description: "Notify this person",
        title: item.person.label,
      };
    case "command":
      return { name: item.name, note: "", description: item.description, title: item.description };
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

/**
 * The `@` source: your agent first (unless the text already holds its token, REQ-114.3), then the
 * people of a shared discussion by name.
 */
export function addressingSource(
  people: ReadonlyArray<AddressablePerson>,
  agentTokenPresent: boolean,
): LocalCompletionSource {
  return {
    trigger: "@",
    items: (query) => [
      ...(agentTokenPresent || !matches("agent", query) ? [] : [{ kind: "agent" } as const]),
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
  return trigger === "@" ? "No one matches" : "No matching command";
}
