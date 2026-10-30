/**
 * What the message box's one completion list offers (SPEC-018 design §4.2): skills for `$`, who to
 * address for `@` (your agent and other people's agents set To, a person is mentioned), the
 * commands for `/` (SPEC-020 D2, and the `/compact` action) and the specification's requirements, headings and files for `#`
 * (§10). Skills and references come from catalogs the core discovers and ranks
 * (`useCompletion`); the other sources are the box's own short lists, filtered by what was typed.
 * The list, its keyboard and its placement are the same for every source.
 */
import type {
  AgentSkill,
  EncodedPeerToken,
  ExtensionCommand,
  PersonAgent,
  PersonRef,
  ReferenceCandidate,
} from "../../generated/bindings";
import { personAgentLabel } from "../discussions/discussionModel";
import { type AgentCommand, agentCommands } from "./agentAddressing";
import { compactCommand } from "./compactCommand";
import { type ComposerRecipient, recipientUnavailableText } from "./recipient";
import type { CompletionTrigger } from "./skillToken";

/** One row of the list. */
export type CompletionItem =
  | { kind: "skill"; skill: AgentSkill }
  /** Your own agent: sets To. */
  | { kind: "agent" }
  /** Another person's agent: sets To; `unavailable` greys it out with the reason (REQ-128.5). */
  | { kind: "otherAgent"; person: PersonRef; unavailable: string | null }
  /** A person with their token as the core encoded it. */
  | { kind: "person"; person: PersonRef; token: EncodedPeerToken }
  | { kind: "command"; command: AgentCommand; name: string; description: string }
  | { kind: "extensionCommand"; command: ExtensionCommand }
  /** `/compact`, an action sent on its own; `unavailable` greys it out with the reason. */
  | { kind: "compact"; unavailable: string | null }
  /** A requirement, heading or file of the specification, with its reference as the core encoded it. */
  | { kind: "reference"; reference: ReferenceCandidate };

/** A source of rows the box lists without a provider: `@` and `/`. */
export interface LocalCompletionSource {
  trigger: Exclude<CompletionTrigger, "$" | "#">;
  /** The rows for what was typed after the trigger, in the order shown. */
  items: (query: string, start?: number) => ReadonlyArray<CompletionItem>;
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
    case "extensionCommand":
      return `extensionCommand:${item.command.plugin_id}:${item.command.name}`;
    case "compact":
      return "compact";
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
        name: "Your agent",
        note: "",
        description: "Send this to your agent",
        title: "Send this to your agent",
        unavailable: null,
      };
    case "otherAgent":
      return {
        name: personAgentLabel(item.person),
        note: "",
        description: `Send this to ${personAgentLabel(item.person)}`,
        title: item.unavailable ?? personAgentLabel(item.person),
        unavailable: item.unavailable,
      };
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
        note: item.command === "design" ? "Peer Spec" : "",
        description: item.description,
        title: item.description,
        unavailable: null,
      };
    case "extensionCommand":
      return {
        name: item.command.label,
        note: item.command.plugin_name,
        description: item.command.description,
        title: `${item.command.plugin_name}: ${item.command.description}`,
        unavailable: null,
      };
    case "compact":
      return {
        name: compactCommand.name,
        note: "",
        description: compactCommand.description,
        title: item.unavailable ?? compactCommand.description,
        unavailable: item.unavailable,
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

/**
 * The `@` source: your agent first (unless it is To already), then the other people's agents of a
 * shared discussion (greyed out with the reason while they can't be reached; To is not offered
 * again), then the people of a shared discussion by name.
 */
export function addressingSource(
  people: ReadonlyArray<AddressablePerson>,
  agents: ReadonlyArray<PersonAgent>,
  to: ComposerRecipient,
): LocalCompletionSource {
  return {
    trigger: "@",
    items: (query) => [
      ...(to.kind === "own_agent" || !(matches("agent", query) || matches("your agent", query))
        ? []
        : [{ kind: "agent" } as const]),
      ...agents
        .filter(
          ({ person }) =>
            !(to.kind === "person_agent" && to.person_id === person.id) &&
            matches(personAgentLabel(person), query),
        )
        .map(
          ({ person, unavailable }) =>
            ({
              kind: "otherAgent",
              person,
              unavailable: unavailable === null ? null : recipientUnavailableText(unavailable),
            }) as const,
        ),
      ...people
        .filter(({ person }) => !person.is_self && matches(person.label, query))
        .map(({ person, token }) => ({ kind: "person", person, token }) as const),
    ],
  };
}

/**
 * The `/` source: `/ask`, `/chat` and `/agent` with their descriptions, then `/compact` when
 * `compact` offers it (the message goes to your agent), greyed out with its `unavailable` reason.
 * Specification chats also offer `/design`; a start composer hides the addressing commands.
 */
export function commandSource(
  compact: { unavailable: string | null } | null,
  options: { designs?: boolean; addressing?: boolean } = {},
): LocalCompletionSource {
  return {
    trigger: "/",
    items: (query, start = 0) => {
      if (start !== 0) return [];
      const typed = query.toLocaleLowerCase();
      return [
        ...agentCommands
          .filter(
            (command) =>
              (command.command === "design" ? options.designs === true : options.addressing !== false) &&
              command.name.slice(1).startsWith(typed),
          )
          .map((command) => ({ kind: "command", ...command }) as const),
        ...(compact !== null && compactCommand.name.slice(1).startsWith(typed)
          ? [{ kind: "compact", unavailable: compact.unavailable } as const]
          : []),
      ];
    },
  };
}

/** Extension commands match their local name, namespace or extension name. */
export function extensionCommandItems(
  commands: readonly ExtensionCommand[],
  query: string,
): CompletionItem[] {
  const typed = query.toLocaleLowerCase();
  return commands
    .filter((command) =>
      [command.label.slice(1), command.name, command.plugin_name].some((name) =>
        name.toLocaleLowerCase().startsWith(typed),
      ),
    )
    .map((command) => ({ kind: "extensionCommand", command }));
}

/** What the empty list says for a trigger. */
export function emptyListText(trigger: CompletionTrigger, loading: boolean): string {
  if (trigger === "$") return loading ? "Loading skills…" : "No matching skills";
  if (trigger === "#") return loading ? "Loading references…" : "No matching references";
  return trigger === "@" ? "No one matches" : loading ? "Loading commands…" : "No matching command";
}
