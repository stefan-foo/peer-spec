import type { AddressedAction, Message, MessageSync, PersonRef } from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { reasoningLabel } from "../settings/agentChoice";
import { initials } from "../collaboration/collaborationModel";
import { personColorOf } from "../collaboration/personColor";
import { requestStatusText } from "./agentRequestModel";
import { authorLabel } from "./discussionModel";
import { type WorkLineModel, workLineModel } from "../agent/workLineModel";

/**
 * The markup of a discussion transcript for the content surface (design §7.3: all messages of a
 * discussion in one surface, not one web view per message). Each message's body is the markup
 * the core rendered; this adds what the renderer's transcript styles expect: layout B of SPEC-018
 * REQ-113 (role classes, person colour class, avatar, run grouping, author and time). The renderer
 * sanitizes the whole markup again, which drops `style` and `data-*` attributes, so the person
 * colour is a class (`person-0` to `person-7`) that `renderer/reader.css` turns into `--person`.
 * Each message ends with its hover row (`discussion-message-actions`): its time, which the renderer
 * words relative to now when the row shows, and the Copy button the renderer adds; the message's
 * `id` (`message-<id>`) names it to the host when the person copies it.
 */

const escapes: Readonly<Record<string, string>> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
};

function escapeText(text: string): string {
  return text.replace(/[&<>"]/g, (character) => escapes[character] ?? character);
}

const messageFullTime = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "long" });

/**
 * A message's recorded instant for its hover row: the instant itself (`datetime`, from which the
 * renderer words the time relative to now, so it stays current without rendering the transcript
 * again) and the full local date and time for the tooltip. `null` for an instant that cannot be read.
 */
export function messageInstant(recordedAt: string): { datetime: string; full: string } | null {
  const instant = new Date(recordedAt);
  if (Number.isNaN(instant.getTime())) return null;
  return { datetime: instant.toISOString(), full: messageFullTime.format(instant) };
}

/**
 * What a message of a joined specification says about its delivery to the host: "Sending…" until
 * the host confirmed it, "Not sent" when the host refused it. A confirmed message says nothing.
 */
export function syncText(sync: MessageSync): { text: string; title: string } | null {
  switch (sync) {
    case "Committed":
      return null;
    case "Pending":
      return { text: "Sending…", title: "Waiting for the host to confirm this message" };
    case "Rejected":
      return { text: "Not sent", title: "The host did not accept this message" };
  }
}

/**
 * The messages the person can send again: their own (or their own agent's) messages the host
 * refused ("Not sent"). Retry is offered for each under the transcript.
 */
export function unsentMessages(messages: ReadonlyArray<Message>): Message[] {
  return messages.filter((message) => message.sync === "Rejected" && message.person.is_self);
}

function workStepMarkup(step: WorkLineModel["steps"][number]): string {
  const thought = step.kind === "ReasoningSummary";
  const classes = [thought ? "work-thought" : "", step.live ? "work-live" : ""].filter((name) => name !== "");
  const text = thought
    ? `<p class="work-text">${escapeText(step.detail ?? step.label)}</p>`
    : `<span class="work-verb">${escapeText(step.verb)}</span><code>${escapeText(step.label)}</code>`;
  const response =
    thought || step.detail === null
      ? ""
      : `<details class="work-response"><summary>${step.kind === "Command" ? "Command details" : "Details"}</summary><pre>${escapeText(step.detail)}</pre></details>`;
  return (
    `<li${classes.length === 0 ? "" : ` class="${classes.join(" ")}"`}>${text}` +
    (step.completion === null ? "" : `<small>${escapeText(step.completion)}</small>`) +
    `${response}</li>`
  );
}

/**
 * The work line of an agent reply: the summary, and the steps on a thin rail with a verb column. The
 * `summary` is the line's own unless given.
 */
function workMarkup(model: WorkLineModel, summary: string = model.summary): string {
  if (!model.visible) return "";
  return `<details class="discussion-work-line"${model.active ? " data-active open" : ""}><summary title="Duration of reported work, from provider step observation times">${escapeText(summary)}</summary><ol>${model.steps
    .map(workStepMarkup)
    .join("")}</ol></details>`;
}

/**
 * What an agent answer says about its work (REQ-113.4). Your own agent's settled answer reads "Worked for
 * ‹duration› · ‹n› commands" and opens to the reported reasoning summaries and commands; another person's
 * reads "Worked for ‹duration›" only (SPEC-018 D13). A running line keeps its live summary, and a run
 * whose duration was not reported keeps the model's own wording, which says what was not reported.
 */
function workedMarkup(model: WorkLineModel, own: boolean): string {
  if (!model.visible) return "";
  if (model.active || model.elapsed === null) return own ? workMarkup(model) : "";
  const duration = `Worked for ${model.elapsed}`;
  if (!own) return `<p class="discussion-worked">${escapeText(duration)}</p>`;
  const commands = model.steps.filter((step) => step.kind === "Command").length;
  return workMarkup(model, commands === 0 ? duration : `${duration} · ${pluralize(commands, "command")}`);
}

/** Consecutive messages of one author within this many minutes are one run (REQ-113.1). */
const runGroupMinutes = 5;

/** Whether `message` continues the run of `previous`: the same person and kind of author, close in time. */
function continuesRun(message: Message, previous: Message | undefined): boolean {
  if (previous === undefined || previous.person.id !== message.person.id) return false;
  if ((previous.author === "LocalHuman") !== (message.author === "LocalHuman")) return false;
  const gap = Date.parse(message.recorded_at) - Date.parse(previous.recorded_at);
  return gap >= 0 && gap <= runGroupMinutes * 60_000;
}

/**
 * What the transcript marks about messages to an agent besides their labels, which come with each
 * message (`Message.addressed`, SPEC-018 design §4.4, REQ-114.7): `waiting` is your agent's turn in
 * progress that has not answered yet, with its reported working time.
 */
export interface TranscriptMarkers {
  waiting: { elapsed: string | null } | null;
  /**
   * The reasoning level of your own agent's answers by message identity, from their runs
   * (`ConversationRunWorkSteps.reasoning_effort`), shown after the model ("Opus 5.5 · High",
   * REQ-113.3). Another person's answers have none until the message carries it.
   */
  reasoning?: ReadonlyMap<string, string> | undefined;
  /** This device's own key pin (`own_key_pin`), which colours your own messages in a shared specification. */
  ownPin?: string | null;
}

const noMarkers: TranscriptMarkers = { waiting: null };

/** The model of an agent answer, with its reasoning level when known: "Opus 5.5 · High". */
export function modelMeta(model: string, effort: string | undefined): string {
  return effort === undefined || effort === "" ? model : `${model} · ${reasoningLabel(effort)}`;
}

/**
 * The label on the name line of a message to an agent (D8, REQ-114.7): "Asked agent" or "Edit by agent"
 * for your own agent, "Asked ‹Name›'s agent" or "Edit by ‹Name›'s agent" for another person's.
 */
export function addressedLabel(action: AddressedAction, owner: PersonRef): string {
  const agent = owner.is_self ? "agent" : `${owner.label}'s agent`;
  return action === "ask" ? `Asked ${agent}` : `Edit by ${agent}`;
}

/** The line where your agent's answer will appear while its turn works (REQ-114.7). */
export function waitingText(elapsed: string | null): string {
  return elapsed === null ? "The agent is working…" : `The agent is working… ${elapsed}`;
}

/** The glyph of an agent's square avatar. */
const agentGlyph = "›_";

/** The work line of an answer whose run is not known: a settled line has nothing to measure. */
const unknownWork = workLineModel(null, null, 0);

function messageMarkup(
  message: Message,
  previous: Message | undefined,
  shared: boolean,
  ownPin: string | null,
  work: ReadonlyMap<string, WorkLineModel>,
  spanIndex: number | undefined,
  effort: string | undefined,
): string {
  const agent = message.author !== "LocalHuman";
  const own = message.person.is_self;
  const author = authorLabel(message.author, message.person);
  const model =
    message.author === "LocalHuman"
      ? null
      : modelMeta(message.author.Provider.model, own ? effort : undefined);
  const authorTitle = model === null ? author : `${author} · ${model}`;
  const instant = messageInstant(message.recorded_at);
  const sync = syncText(message.sync);
  // Shared layout only: the person's colour, the avatar and the run grouping. A specification that is not
  // shared shows your messages on the right and the agent's on the left, and nothing that implies other people.
  const classes = ["discussion-message", agent ? "is-agent" : own ? "is-own" : "is-person"];
  if (agent && own) classes.push("is-own");
  let avatar = "";
  if (shared) {
    classes.push(`person-${String(personColorOf(message.person, ownPin))}`);
    if (continuesRun(message, previous)) classes.push("is-continued");
    if (agent) avatar = `<span class="discussion-avatar" aria-hidden="true">${agentGlyph}</span>`;
    else if (!own)
      avatar = `<span class="discussion-avatar" aria-hidden="true">${escapeText(initials(author))}</span>`;
  }
  const syncMarkup =
    sync === null
      ? ""
      : `<span class="discussion-message-sync" title="${escapeText(sync.title)}">${escapeText(sync.text)}</span>`;
  // Every person's message to an agent, named by the agent's owner, at the end of the name line.
  const addressed = message.addressed;
  const label =
    agent || addressed === null
      ? ""
      : `<span class="discussion-addressed">${escapeText(addressedLabel(addressed.action, addressed.agent_owner))}</span>`;
  const header =
    `<header title="${escapeText(authorTitle)}">${agent ? avatar : ""}<strong>${escapeText(author)}</strong>` +
    (model === null ? "" : `<span class="discussion-message-meta">${escapeText(model)}</span>`) +
    `${syncMarkup}${label}</header>`;
  // A request to another person's agent, or a steer, says where it stands (REQ-115.3, .7).
  const requestStatus = requestStatusText(message);
  const status =
    requestStatus === null
      ? ""
      : `<p class="discussion-addressed discussion-request-status">${escapeText(requestStatus)}</p>`;
  const time =
    instant === null
      ? ""
      : `<time class="discussion-message-time" datetime="${instant.datetime}" title="${escapeText(instant.full)}"></time>`;
  const actions = `<div class="discussion-message-actions">${time}</div>`;
  const body = `<div class="discussion-message-body">${agent ? workedMarkup(work.get(message.id) ?? unknownWork, own) : ""}${message.html}</div>`;
  const open = `<article id="message-${escapeText(message.id)}" class="${classes.join(" ")}" tabindex="0"${spanIndex === undefined ? "" : ` data-ps-source="${String(spanIndex)}"`}>`;
  // Agent answers are unboxed with the avatar leading the header; people's messages are bubbles with the avatar beside.
  return `${open}${agent ? "" : avatar}<div class="discussion-bubble">${header}${body}${status}</div>${actions}</article>`;
}

/**
 * The transcript of `messages` in their given (submission) order, with the agents' work lines
 * `work` by message. `shared` says the specification is shared or
 * joined, which adds the person colours (see {@link personColorOf}), avatars and run grouping.
 * `markers` adds the labels of messages to an agent, the waiting line and the reasoning levels.
 */
export function transcriptMarkup(
  messages: ReadonlyArray<Message>,
  work: ReadonlyMap<string, WorkLineModel> = new Map(),
  messageSpans: ReadonlyMap<string, number> = new Map(),
  shared = false,
  markers: TranscriptMarkers = noMarkers,
): string {
  const articles = messages
    .map((message, index) =>
      messageMarkup(
        message,
        messages[index - 1],
        shared,
        markers.ownPin ?? null,
        work,
        messageSpans.get(message.id),
        markers.reasoning?.get(message.id),
      ),
    )
    .join("");
  const waiting =
    markers.waiting === null
      ? ""
      : `<p class="discussion-waiting" role="status">${escapeText(waitingText(markers.waiting.elapsed))}</p>`;
  return `<section class="discussion-transcript">${articles}${waiting}</section>`;
}
