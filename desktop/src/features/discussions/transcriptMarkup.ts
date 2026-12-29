import { formatBytes } from "../../components/formatBytes";
import type {
  AgentModel,
  AgentQuestionAnswer,
  Attachment,
  LookedPicture,
  ExcerptReply,
  ForkOrigin,
  Message,
  MessageSync,
  ModelRef,
  PersonRef,
  RunCorrection,
  SideChatLink,
  ViewerContextLabel,
} from "../../generated/bindings";
import { reasoningLabel } from "../settings/agentChoice";
import { providerNames } from "../settings/providerState";
import { initials } from "../collaboration/collaborationModel";
import { personColorOf, secondAgentColor } from "../collaboration/personColor";
import { requestStatusText } from "./agentRequestModel";
import {
  agentLabel,
  authorLabel,
  displayTitle,
  hasOtherParticipants,
  personAgentLabel,
} from "./discussionModel";
import type { RunFailureAction } from "../agent/runPresentation";
import { isImageAttachment } from "./attachmentModel";
import { pluralize } from "../../components/pluralize";
import {
  type SubagentModel,
  type WorkLineModel,
  type WorkStepModel,
  workLineModel,
} from "../agent/workLineModel";
import type { PeerAgentTurn } from "./peerActivityModel";

/**
 * The markup of a discussion transcript for the content surface (design §7.3: all messages of a
 * discussion in one surface, not one web view per message). Each message's body is the markup
 * the core rendered; this adds what the renderer's transcript styles expect: layout B of SPEC-018
 * REQ-113 (role classes, person colour class, avatar, run grouping, author and time). The renderer
 * sanitizes the whole markup again, which drops `style` and `data-*` attributes, so the person
 * colour is a class (`person-0` to `person-7`) that `renderer/reader.css` turns into `--person`.
 * Each message ends with its hover row (`discussion-message-actions`): its time, which the renderer
 * words relative to now when the row shows, and the Copy button the renderer adds; the message's
 * `id` (`message-<id>`) names it to the host when the person copies it. A message's attachments are
 * a block before its bubble ({@link attachmentsMarkup}).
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

/** Plain text as paragraphs (blank-line separated) with its single line breaks kept, escaped. */
function plainTextMarkup(text: string): string {
  return text
    .split(/\r?\n\s*\r?\n/)
    .filter((paragraph) => paragraph.trim() !== "")
    .map((paragraph) => `<p>${escapeText(paragraph.trim()).replace(/\r?\n/g, "<br>")}</p>`)
    .join("");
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

/**
 * One reported step: a thought or the agent's earlier message (`work-commentary`, SPEC-034 D5) as a
 * text row of the Markdown the core rendered (its plain text when the step was read without it), any
 * other step as its verb and label with its details folded.
 */
/** The box the thumbnail of a picture an agent looked at fits in (its aspect kept, never scaled up). */
const lookThumbnailBox = { width: 120, height: 90 };

/**
 * A settled image call with its stored picture: "Image returned" and a small thumbnail, which
 * the renderer makes a button that opens the full picture. A running turn's steps travel through the bounded live
 * update, which carries no references, so its look is a plain row until the turn settles.
 */
function lookStepMarkup(verb: string, picture: LookedPicture): string {
  const size = fittedSize(picture.width, picture.height, lookThumbnailBox);
  const title = escapeText(`${picture.screen_path} at ${String(picture.width)} × ${String(picture.height)}`);
  return (
    `<li class="work-look"><span class="work-verb">${escapeText(verb)}</span>` +
    `<span class="work-look-image" aria-label="Preview picture of ${escapeText(picture.screen_path)}" title="${title}">` +
    `<img data-ps-attachment="${picture.digest}" data-ps-attachment-size="${String(size.width)}x${String(size.height)}" alt=""></span></li>`
  );
}

/**
 * A subagent's row: its name, what it does now or how it ended, and its time, with its own steps folded.
 * Rows below each other line up as a table.
 */
function subagentMarkup(step: WorkStepModel, subagent: SubagentModel): string {
  const time =
    subagent.startedAt !== null
      ? `<time class="discussion-work-clock" datetime="${new Date(subagent.startedAt).toISOString()}"></time>`
      : `<span class="work-agent-time">${escapeText(subagent.duration ?? "")}</span>`;
  const omitted =
    subagent.omitted === 0
      ? ""
      : `<li class="work-step-omitted"><small>${pluralize(subagent.omitted, "earlier step", "earlier steps")} not kept</small></li>`;
  const steps = subagent.steps.map((own) => workStepMarkup(own, subagent.state === "running", true)).join("");
  const identity = step.id === null ? "" : ` work-step-${encodeURIComponent(step.id)}`;
  return (
    `<li class="${escapeText(`work-agent is-${subagent.state}${identity}`)}"><details class="work-response work-tool"><summary>` +
    `<span class="work-agent-name">${escapeText(step.label)}</span>` +
    `<span class="work-agent-now">${escapeText(subagent.now)}</span>${time}</summary>` +
    `<ol class="work-group-steps">${omitted}${steps}</ol></details></li>`
  );
}

/** `named` shows a command on its folded row, for a list opened to see what a subagent did. */
function workStepMarkup(step: WorkStepModel, active: boolean, named = false): string {
  if (step.subagent !== null) return subagentMarkup(step, step.subagent);
  // Keep the generic verb for file names; honor a human observation caption from the core.
  const label = step.label.trim().replaceAll("\\", "/").replace(/^\.\//, "");
  const observation =
    step.kind === "ViewedImage" && step.picture !== null && label !== step.picture.screen_path
      ? step.label
      : null;
  if (step.kind === "ViewedImage" && step.picture !== null && !active)
    return lookStepMarkup(observation ?? step.verb, step.picture);
  const thought = step.kind === "ReasoningSummary";
  const commentary = step.kind === "Commentary";
  const text =
    thought || commentary
      ? step.html !== null
        ? `<div class="work-text">${step.html}</div>`
        : `<p class="work-text">${escapeText(step.detail ?? step.label)}</p>`
      : observation !== null
        ? `<span class="work-verb">${escapeText(observation)}</span>`
        : `<span class="work-verb">${escapeText(step.verb)}</span><code>${escapeText(step.label)}</code>`;
  const completion = step.completion === null ? "" : `<small>${escapeText(step.completion)}</small>`;
  const children =
    step.subagents === null
      ? ""
      : `<div class="work-subagents" aria-label="Subagents">${step.subagents
          .map(
            (agent) =>
              `<div class="work-subagent"><span>Subagent</span><code>${escapeText(agent.threadId)}</code><small>${escapeText(agent.status)}</small></div>`,
          )
          .join("")}</div>`;
  const command = step.kind === "Command";
  const commandCompletion = step.completion === "In progress" ? "" : completion;
  const response = command
    ? `<details class="work-response work-tool"><summary><span>${escapeText(step.verb)}</span>${named ? `<code>${escapeText(step.label)}</code>` : ""}${commandCompletion}</summary><pre>${escapeText(step.label)}${step.detail === null ? "" : `\n\n${escapeText(step.detail)}`}</pre></details>`
    : thought || commentary || step.detail === null
      ? ""
      : `<details class="work-response work-tool"><summary>${text}${completion}</summary><pre>${escapeText(step.detail)}</pre></details>`;
  const classes = [
    thought ? "work-thought" : commentary ? "work-commentary" : "",
    step.id === null ? "" : `work-step-${encodeURIComponent(step.id)}`,
  ].filter(Boolean);
  const kind = classes.length === 0 ? "" : ` class="${escapeText(classes.join(" "))}"`;
  return `<li${kind}>${response === "" ? text + completion : response}${children}</li>`;
}

/** Steps with a row of their own; adjacent others share one disclosure. */
const ownRowKinds: ReadonlySet<WorkStepModel["kind"]> = new Set([
  "Commentary",
  "Notice",
  "Truncated",
  "Subagent",
]);

/** Adjacent internal activity shares one disclosure; commentary, subagents and record notices remain visible. */
function workStepsMarkup(steps: WorkLineModel["steps"], active: boolean): string {
  const rows: string[] = [];
  let index = 0;
  while (index < steps.length) {
    const first = steps[index];
    if (first === undefined) break;
    if (ownRowKinds.has(first.kind)) {
      rows.push(workStepMarkup(first, active));
      index += 1;
      continue;
    }
    const start = index;
    const group: WorkStepModel[] = [];
    while (index < steps.length) {
      const step = steps[index];
      if (step === undefined || ownRowKinds.has(step.kind)) break;
      group.push(step);
      index += 1;
    }
    const noun = group.every((step) => step.kind === "Command")
      ? group.length === 1
        ? "command"
        : "commands"
      : group.every((step) => step.kind === "ReasoningSummary")
        ? group.length === 1
          ? "thought"
          : "thoughts"
        : group.length === 1
          ? "activity"
          : "activities";
    const identity = encodeURIComponent(first.id ?? `index-${String(start)}`);
    rows.push(
      `<li class="work-group work-group-${escapeText(identity)}"><details class="work-group-details"><summary><span>${String(group.length)} ${noun}</span></summary><ol class="work-group-steps">${group.map((step) => workStepMarkup(step, active)).join("")}</ol></details></li>`,
    );
  }
  return rows.join("");
}

/** The labels of the failed work line's actions; the renderer turns each into a button that posts `runFailureAction`. */
const runFailureActionLabels: Readonly<Record<RunFailureAction, string>> = {
  retry: "Retry",
  newSession: "Start new session",
  openSettings: "Open settings",
  dismiss: "Dismiss",
};

/** The failed state's last row: the run's error and its actions, which the renderer makes buttons of. */
function failureMarkup(failure: string, actions: readonly RunFailureAction[]): string {
  const buttons = actions
    .map(
      (action) =>
        `<span class="discussion-work-action action-${action}">${escapeText(runFailureActionLabels[action])}</span>`,
    )
    .join("");
  return (
    `<li class="work-failure"><p class="work-text">${escapeText(failure)}</p>` +
    (buttons === "" ? "" : `<p class="discussion-work-actions">${buttons}</p>`) +
    "</li>"
  );
}

/** What an automatic fix fixes: "problems (attempt 1 of 3)". */
function fixedProblems(correction: RunCorrection): string {
  return `problems (attempt ${String(correction.attempt)} of ${String(correction.limit)})`;
}

/**
 * A running turn's status below its name, identifying the session being prepared and showing
 * "Cooking…" after, what an automatic fix does ("Fixing problems (attempt 1 of 3)") or which automatic
 * retry this is ("Retrying (attempt 2)"); "Waiting for you" while a question or approval waits for the person. No clock is invented before a step has
 * begun, and none runs while the turn waits for the person.
 */
function runningSummary(model: WorkLineModel, preparation: string | null): string {
  const { startedAt, waiting, fixing, retrying } = model;
  const clock =
    startedAt === null || waiting || retrying !== null
      ? ""
      : ` <time class="discussion-work-clock" datetime="${new Date(startedAt).toISOString()}" aria-hidden="true"></time>`;
  const label =
    preparation !== null
      ? `${preparation}…`
      : waiting
        ? "Waiting for you"
        : retrying !== null
          ? `Retrying (attempt ${String(retrying)})`
          : fixing === null
            ? "Cooking…"
            : `Fixing ${fixedProblems(fixing)}`;
  return `<p class="discussion-work-summary"><span class="discussion-work-status"><span class="discussion-work-label">${label}</span>${clock}</span></p>`;
}

/**
 * The owner's work stays in order, with adjacent internal activity grouped behind native disclosures.
 * Commentary stays outside groups, and command details open independently within them. The status is
 * the preparation status, then "Cooking… ‹clock›" below the agent's name; the clock counts from the first
 * reported step and the renderer ticks it. Once settled, duration joins the name-line metadata.
 * The status span is the one polite announcement; the ticking clock stays out of it.
 *
 * A turn that ended with an error (`model.failure`) is the line's failed state in the same place: the
 * status reads "Failed" instead of "Cooking…", and the
 * last row is the error with `actions`. A stopped turn (`model.stopped`) is a neutral muted line in the
 * same place, "Stopped after 41s", with the partial
 * answer it kept muted below; it is not a failure.
 */
function workMarkup(
  runId: string,
  model: WorkLineModel,
  actions: readonly RunFailureAction[] = [],
  afterSteer?: string,
  /** Whose turn it is, for the announcement of its end. */
  whose = "agent",
): string {
  if (!model.visible) return "";
  const failed = model.failure !== null;
  const stopped = model.stopped !== null;
  const preparation = model.starting
    ? `Preparing ${model.startingProvider === null ? "agent" : providerNames[model.startingProvider]} session`
    : null;
  const doing =
    preparation ??
    (model.waiting
      ? "The agent is waiting for you"
      : model.retrying !== null
        ? `Retrying the agent’s turn (attempt ${String(model.retrying)})`
        : model.fixing === null
          ? "The agent is cooking"
          : `The agent is fixing ${fixedProblems(model.fixing)}`);
  const status = model.active
    ? `<span class="visually-hidden" role="status">${doing}</span>`
    : failed
      ? `<span class="visually-hidden" role="status">The ${whose}’s turn failed</span>`
      : stopped
        ? `<span class="visually-hidden" role="status">The ${whose}’s turn was stopped</span>`
        : "";
  // A settled turn's own line: "Failed" for a failure, "Stopped after 41s" for a stop.
  const settledLabel = failed ? model.summary : model.stopped;
  const summary = model.active
    ? runningSummary(model, preparation)
    : settledLabel !== null
      ? `<p class="discussion-work-summary"><span class="discussion-work-status"><span class="discussion-work-label">${escapeText(settledLabel)}</span></span></p>`
      : "";
  // The streamed answer is the core's rendering of its Markdown, which the renderer sanitizes like a
  // message. A stopped turn keeps its partial answer, muted below its line (`.is-stopped + …`).
  const interim =
    model.interimHtml !== null
      ? `<div class="discussion-work-interim">${model.interimHtml}</div>`
      : stopped && model.interim !== null
        ? `<div class="discussion-work-interim">${plainTextMarkup(model.interim)}</div>`
        : "";
  const state = model.active
    ? model.waiting
      ? " is-running is-waiting"
      : " is-running"
    : failed
      ? " is-failed"
      : stopped
        ? " is-stopped"
        : "";
  const failure = model.failure === null ? "" : failureMarkup(model.failure, actions);
  const section = afterSteer === undefined ? "" : ` work-after-${escapeText(afterSteer)}`;
  return `<div class="discussion-work${state}${section}" id="work-${escapeText(runId)}">${summary}${status}<ol class="discussion-work-steps">${workStepsMarkup(model.steps, model.active)}${failure}</ol></div>${interim}`;
}

/** Active work has a stable placeholder; its changing content is sent separately to the renderer. */
function staticWorkMarkup(
  runId: string,
  model: WorkLineModel,
  actions: readonly RunFailureAction[] = [],
  afterSteer?: string,
): string {
  return workMarkup(
    runId,
    model.active ? { ...model, steps: [], startedAt: null, interim: null, interimHtml: null } : model,
    actions,
    model.active ? afterSteer : undefined,
  );
}

/** Steers are placed in message order, using the posted time and the retained order of work. */
function workSections(model: WorkLineModel, messages: readonly Message[], steeredIds: readonly string[]) {
  const steers = messages.filter((message) => steeredIds.includes(message.id));
  const steeredAt = Date.parse(steers.at(-1)?.recorded_at ?? "");
  const { interimStep } = model;
  const interimBefore = interimStep?.observedAt != null && interimStep.observedAt < steeredAt;
  const steps = interimBefore ? [...model.steps, interimStep] : model.steps;
  let from = 0;
  const before = steers.map((message) => {
    const at = Date.parse(message.recorded_at);
    // Keep the observed prefix together, including commentary inserted before a previously logged
    // step. A start wins over a completion so an in-flight command stays where it began.
    let end = steps.length;
    while (end > from) {
      const observedAt = steps[end - 1]?.observedAt;
      if (observedAt != null && observedAt < at) break;
      end -= 1;
    }
    const section = { steer: message.id, steps: steps.slice(from, end) };
    from = end;
    return section;
  });
  const remaining: WorkLineModel = { ...model, steps: steps.slice(from) };
  return {
    before,
    remaining: interimBefore ? { ...remaining, interim: null, interimHtml: null } : remaining,
  };
}

/** The latest active work bodies, updated without replacing messages or their inline change cards. */
export function transcriptWorkUpdates(
  work: ReadonlyMap<string, WorkLineModel> | undefined,
  working: TranscriptMarkers["working"],
  messages: readonly Message[] = [],
  steeredMessages?: TranscriptMarkers["steeredMessages"],
): readonly { runId: string; markup: string }[] {
  const updates = [...(work ?? [])].flatMap(([runId, model]) =>
    model.active ? [{ runId, markup: workMarkup(runId, model) }] : [],
  );
  if (working?.work.active === true) {
    const { runId } = working;
    const { before, remaining } = workSections(working.work, messages, steeredMessages?.get(runId) ?? []);
    for (const { steer, steps } of before)
      if (steps.length > 0)
        updates.push({ runId: `${runId}:${steer}`, markup: priorStepsMarkup(runId, steer, steps, true) });
    updates.push({ runId, markup: workMarkup(runId, remaining) });
  }
  return updates;
}

/**
 * The name-line metadata of an agent answer: the model, its reasoning level and, once the turn settled
 * with reported steps, how long it worked ("Sonnet 5.5 · Low · Worked for 1m 12s", SPEC-034 D5).
 */
function workMeta(meta: string, model: WorkLineModel): string {
  if (model.active || !model.visible || model.stopped !== null)
    return `<span class="discussion-message-meta">${escapeText(meta)}</span>`;
  const text = model.elapsed === null ? meta : `${meta} · Worked for ${model.elapsed}`;
  return `<span class="discussion-message-meta">${escapeText(text)}</span>`;
}

/** Consecutive messages of one author within this many minutes are one run (REQ-113.1). */
const runGroupMinutes = 5;

/** Whether `message` continues the run of `previous`: the same person and kind of author, close in time. */
function continuesRun(message: Message, previous: Message | undefined): boolean {
  if (previous === undefined || previous.person.id !== message.person.id) return false;
  if ((previous.author === "LocalHuman") !== (message.author === "LocalHuman")) return false;
  if ((previous.author === "PeerSpec") !== (message.author === "PeerSpec")) return false;
  if (previous.second_agent || message.second_agent) return false;
  const gap = Date.parse(message.recorded_at) - Date.parse(previous.recorded_at);
  return gap >= 0 && gap <= runGroupMinutes * 60_000;
}

/** What the discussion's second agent is called where its model is not known. */
const secondAgent = "second agent";

/** An agent's turn that has not answered yet, or that ended with an error. */
interface AgentTurn {
  runId: string;
  /** The model the run was asked of, where it is known. */
  model?: NamedModel | null | undefined;
  work: WorkLineModel;
  /** What the host offers for its failure. */
  actions?: readonly RunFailureAction[];
}

/** What a discussion's second agent does: it reads the main agent's answer, or answers the person. */
export interface SecondAgentActivity {
  doing: "reading" | "answering" | "waiting for you";
  /** The model of its run, where it is known; the discussion may have another by now. */
  model?: NamedModel | null;
}

/**
 * What the transcript marks about messages to an agent besides their labels, which come with each
 * message (`Message.addressed`, `Message.replies_to`): `working` is your agent's turn in
 * progress that has not answered yet, which the transcript shows as the agent's message in the making,
 * or that ended with an error (its failed state, with the `actions` the host offers for it).
 */
export interface TranscriptMarkers {
  working: AgentTurn | null;
  /** The discussion's second agent now, by its model. */
  second?: ModelRef | null;
  /** What the second agent does now. */
  secondDoing?: SecondAgentActivity | null;
  /** The second agent's newest run, which failed: an answer to the person, or a reading. */
  secondFailed?: AgentTurn | null | undefined;
  secondFailedReading?: boolean;
  /**
   * The reasoning level of your own agent's answers by message identity, from their runs
   * (`ConversationRunWorkSteps.reasoning_effort`), shown after the model ("Opus 5.5 · High",
   * REQ-113.3). Another person's answers have none until the message carries it.
   */
  reasoning?: ReadonlyMap<string, string> | undefined;
  /** Confirmed in-turn messages by run, interleaved with the run's observed work. */
  steeredMessages?: ReadonlyMap<string, readonly string[]> | undefined;
  /** Submitted question forms keyed by their human message, read from retained run evidence. */
  questionAnswers?: ReadonlyMap<string, readonly AgentQuestionAnswer[]> | undefined;
  /** This device's own key pin (`own_key_pin`), which colours your own messages in a shared specification. */
  ownPin?: string | null;
  /**
   * Where each other person's agent cooks when it differs from the reader's checkout ("on feature/x
   * @abc1234", `ownerCheckout`), by the owner's person id; shown on their approved requests.
   */
  checkouts?: ReadonlyMap<string, string> | undefined;
  /** Other people's agents cooking in the discussion (presence), each where its answer will appear. */
  peerTurns?: ReadonlyArray<PeerAgentTurn> | undefined;
  /**
   * The names of the provider's models as the picker shows them ("Haiku 5.5"), by `authorModelKey`.
   * A message stores the model's id ("haiku", or the full "claude-haiku-5-5" the alias resolves to);
   * a model the provider no longer advertises keeps its stored id.
   */
  modelNames?: ReadonlyMap<string, string> | undefined;
  /** An agent's messages offer Fork from here. */
  canFork?: boolean;
  /** Where the discussion was forked from, shown after the messages copied from there. */
  forkedFrom?: ForkOrigin | null;
}

/** The key of a model in `TranscriptMarkers.modelNames`: the author's provider and stored model id. */
export function authorModelKey(provider: string, modelId: string): string {
  return `${provider}:${modelId}`;
}

/**
 * `TranscriptMarkers.modelNames` for the models a provider advertises: each is named under its
 * identifier and under the full identifier it resolves to, since an answer stores either.
 */
export function advertisedModelNames(models: ReadonlyArray<AgentModel>): ReadonlyMap<string, string> {
  const names = new Map<string, string>();
  for (const model of models) {
    names.set(authorModelKey(model.provider, model.id), model.display_name);
    if (model.resolved_id !== undefined && model.resolved_id !== null) {
      names.set(authorModelKey(model.provider, model.resolved_id), model.display_name);
    }
  }
  return names;
}

const noMarkers: TranscriptMarkers = { working: null };

/** A model as a run or a message's author names it. */
export type NamedModel = Pick<ModelRef, "model_id"> & { provider: string };

/** A model's name as the picker shows it. */
export function modelName(model: NamedModel, names: TranscriptMarkers["modelNames"]): string {
  return names?.get(authorModelKey(model.provider, model.model_id)) ?? model.model_id;
}

/**
 * The name of the second agent that wrote `message` or was sent it, its model: for the person's
 * message the one that answered, else the one `asked`. `null` when neither is known.
 */
function secondAgentName(
  message: Message,
  messages: ReadonlyArray<Message>,
  asked: NamedModel | null,
  modelNames: TranscriptMarkers["modelNames"],
): string | null {
  const answer =
    message.author === "LocalHuman"
      ? messages.find((other) => other.second_agent && other.replies_to === message.id)
      : message;
  const model = answer === undefined ? asked : authorModel(answer);
  return model === null ? null : modelName(model, modelNames);
}

/** The model that wrote `message`; `null` for a person's and PeerSpec's own. */
function authorModel({ author }: Message): NamedModel | null {
  return typeof author === "object"
    ? { provider: author.Provider.provider, model_id: author.Provider.model }
    : null;
}

/** The model of an agent answer, with its reasoning level when known: "Opus 5.5 · High". */
export function modelMeta(model: string, effort: string | undefined): string {
  return effort === undefined || effort === "" ? model : `${model} · ${reasoningLabel(effort)}`;
}

/**
 * The label on the name line of a message to an agent, worded for the reader (SPEC-020 D5,
 * REQ-129.4): "to your agent" when the reader owns the agent, "to ‹Name›'s agent" otherwise.
 */
export function addressedLabel(owner: PersonRef): string {
  return owner.is_self ? "to your agent" : `to ${personAgentLabel(owner)}`;
}

/**
 * "Replying to ‹name›" on an agent answer's name line (SPEC-020 D5, D11): the author of the message
 * the answer replies to, "you" for the reader. `null` when the answer replies to no message in
 * `byId`.
 */
export function replyingLabel(message: Message, byId: ReadonlyMap<string, Message>): string | null {
  const replied = message.replies_to === null ? undefined : byId.get(message.replies_to);
  if (replied === undefined) return null;
  return `Replying to ${replied.person.is_self ? "you" : replied.person.label}`;
}

/** Images shown as tiles before the last tile stands for the rest, and file chips shown before "+N files". */
const shownImageTiles = 4;
const shownFileChips = 4;
/** The box one image of a message fits in (a single image keeps its aspect); several images are 132 x 96 tiles. */
const singleImageBox = { width: 240, height: 180 };

/**
 * The size of a single image in the transcript: its recorded size scaled down to fit the box, never up.
 * The markup carries it as `data-ps-attachment-size`, so the space is reserved before the bytes arrive.
 */
export function singleImageSize(width: number, height: number): { width: number; height: number } {
  return fittedSize(width, height, singleImageBox);
}

/** A picture's recorded size scaled down to fit `box`, never up. */
function fittedSize(
  width: number,
  height: number,
  box: { width: number; height: number },
): { width: number; height: number } {
  const scale = Math.min(1, box.width / width, box.height / height);
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

/**
 * One image tile, which the renderer makes a button naming the picture's digest to the host when the person opens
 * it. `rest` is the number the overlay shows on the last tile of a message with more images than tiles. A design
 * picture is named by its screen (`screen`, REQ-183.3) instead of its file name.
 */
function imageMarkup(
  attachment: Attachment,
  single: { width: number; height: number } | null,
  rest: number | null,
  screen: string | undefined,
): string {
  const name = escapeText(screen === undefined ? attachment.name : `picture of ${screen}`);
  const title = screen === undefined ? name : escapeText(`Picture of ${screen}`);
  const size =
    single === null ? "" : ` data-ps-attachment-size="${String(single.width)}x${String(single.height)}"`;
  const label = rest === null ? `Preview ${name}` : `Preview ${String(rest)} images, starting with ${name}`;
  const overlay =
    rest === null ? "" : `<span class="attachment-overflow" aria-hidden="true">+${String(rest)}</span>`;
  return (
    `<span class="attachment-image${screen === undefined ? "" : " is-screen"}" aria-label="${label}" title="${title}">` +
    `<img data-ps-attachment="${attachment.digest}"${size} alt="">${overlay}</span>`
  );
}

/** One file chip, which the renderer makes a button: its type glyph (the renderer draws it), name and size. */
function fileChipMarkup(attachment: Attachment, extra: boolean): string {
  const name = escapeText(attachment.name);
  const size = formatBytes(attachment.bytes);
  return (
    `<span class="attachment-file${extra ? " is-extra" : ""}" data-ps-attachment="${attachment.digest}" aria-label="Open ${name} in the default app" title="${name} · ${size}">` +
    `<span class="attachment-glyph"></span><span class="attachment-file-name">${name}</span><span class="attachment-file-size">${size}</span></span>`
  );
}

/**
 * A message's attachments, shown before its bubble (the renderer lays them out above it, aligned with it): the images
 * as one picture or a grid of at most {@link shownImageTiles} tiles, whose last tile carries "+N" when there are more;
 * then the other files as chips, more than {@link shownFileChips} of them behind a "+N files" disclosure that opens
 * in place. An image without a recorded size is a tile whatever the count. Empty when there are no attachments.
 * `screens` names the screen of each design picture by attachment id.
 */
export function attachmentsMarkup(
  attachments: ReadonlyArray<Attachment>,
  screens: ReadonlyMap<string, string> = new Map(),
): string {
  if (attachments.length === 0) return "";
  const images = attachments.filter(isImageAttachment);
  const files = attachments.filter((attachment) => !isImageAttachment(attachment));
  const lone = images.length === 1 ? images[0] : undefined;
  const width = lone?.width ?? 0;
  const height = lone?.height ?? 0;
  const loneSize = width > 0 && height > 0 ? singleImageSize(width, height) : null;
  const tiles = images.slice(0, shownImageTiles).map((attachment, index) => {
    const rest =
      images.length > shownImageTiles && index === shownImageTiles - 1
        ? images.length - shownImageTiles + 1
        : null;
    return imageMarkup(attachment, loneSize, rest, screens.get(attachment.id));
  });
  const imageBlock =
    tiles.length === 0
      ? ""
      : `<div class="attachment-images${loneSize === null ? "" : " is-single"}">${tiles.join("")}</div>`;
  const chips = files.map((attachment, index) => fileChipMarkup(attachment, index >= shownFileChips));
  const collapsed = files.length > shownFileChips;
  const fileBlock =
    chips.length === 0
      ? ""
      : `<div class="attachment-files">${chips.slice(0, shownFileChips).join("")}` +
        (collapsed
          ? `<details class="attachment-more"><summary>+${String(files.length - shownFileChips)} files</summary></details>`
          : "") +
        `${chips.slice(shownFileChips).join("")}</div>`;
  return `<div class="discussion-attachments">${imageBlock}${fileBlock}</div>`;
}

/** The screen each design picture of `message` shows, by the id of the attachment that holds it (REQ-183.3). */
function pictureScreens(message: Message): Map<string, string> {
  const screens = new Map<string, string>();
  for (const picture of message.design_pictures) {
    if ("Attached" in picture.content)
      screens.set(picture.content.Attached.attachment_id, picture.screen_path);
  }
  return screens;
}

/** Names the missing screen picture or close-up and says why it could not be taken (REQ-183.4). */
function missingPicturesMarkup(message: Message): string {
  return message.design_pictures
    .map(({ content, screen_path: screen, place }) => {
      if (!("Missing" in content)) return "";

      const label =
        place === null ? `No picture of ${screen}` : `No close-up of place ${String(place)} on ${screen}`;
      // Capture uses the same stored visibility reason for the whole screen and for a close-up's crop.
      const reason =
        place !== null && content.Missing.reason === "the screen was not visible in the window"
          ? "there was no visible area to capture"
          : content.Missing.reason;
      return `<p class="discussion-addressed discussion-picture-missing">${escapeText(`${label}: ${reason}`)}</p>`;
    })
    .join("");
}

/** The work of an answer whose run is not known: nothing to show. */
const unknownWork = workLineModel(null, null, 0);

/** Compact disclosures keep submitted question/answer pairs distinct from ordinary prompts. */
function questionAnswersMarkup(messageId: string, questions: readonly AgentQuestionAnswer[]): string {
  const cards = questions
    .map((item, index) => {
      const question = escapeText(item.question);
      const answer = escapeText(item.answers.join("\n"));
      const label = `${String(index + 1)}${item.header === "" ? "" : ` · ${item.header}`}`;
      return (
        `<details id="question-answer-${escapeText(messageId)}-${String(index)}" class="discussion-question-answer">` +
        `<summary><span class="question-answer-heading">${escapeText(label)}</span>` +
        `<span class="question-answer-preview"><span class="question-preview">${question}</span><span class="answer-preview">${answer}</span></span></summary>` +
        `<div class="question-answer-detail"><p class="question-answer-label">Question</p><p class="question-answer-text">${question}</p>` +
        `<p class="question-answer-label">Your answer</p><p class="question-answer-text">${answer}</p></div></details>`
      );
    })
    .join("");
  return `<section class="discussion-question-answers" aria-label="Answers to agent questions"><p class="question-answers-title">${String(questions.length)} ${questions.length === 1 ? "question answered" : "questions answered"}</p>${cards}</section>`;
}

/**
 * The excerpts a message replies to (SPEC-033 REQ-252.3), one quote card each with the person's note below
 * it, which lead the message's text. A card names the message its excerpt came from
 * (`data-ps-source-message`), which the renderer makes a control that shows that message with the excerpt
 * highlighted. A card whose source was withdrawn keeps its excerpt and reads "Message withdrawn", with no
 * source: it is not a control (D20). Empty when the message replies to no excerpt.
 */
export function excerptRepliesMarkup(replies: ReadonlyArray<ExcerptReply>): string {
  if (replies.length === 0) return "";
  const cards = replies.map((reply) => {
    const excerpt = `<span class="quote-excerpt">${escapeText(reply.excerpt)}</span>`;
    const card = reply.source_withdrawn
      ? `<div class="discussion-quote-card is-withdrawn">${excerpt}<span class="quote-withdrawn">Message withdrawn</span></div>`
      : `<div class="discussion-quote-card" data-ps-source-message="${escapeText(reply.source_message_id)}">${excerpt}</div>`;
    const note =
      reply.note.trim() === "" ? "" : `<p class="discussion-quote-note">${escapeText(reply.note.trim())}</p>`;
    return `<div class="discussion-excerpt-reply">${card}${note}</div>`;
  });
  return `<div class="discussion-excerpt-replies">${cards.join("")}</div>`;
}

/** Only the readable context summary enters chat markup; the core retains instructions and source separately. */
function viewerContextsMarkup(contexts: readonly ViewerContextLabel[]): string {
  if (contexts.length === 0) return "";
  return `<div class="discussion-viewer-contexts" aria-label="Request context">${contexts
    .map(
      (context) =>
        `<span class="discussion-viewer-context" title="${escapeText(context.relative_path)}">${escapeText(context.label)}</span>`,
    )
    .join("")}</div>`;
}

/** Side-chat links shown below a message; the rest wait behind "N more side chats" (REQ-256.1). */
const shownSideChatLinks = 3;

function sideChatLinkMarkup(link: SideChatLink): string {
  const label = `Side chat · ${link.title}`;
  return (
    `<span class="discussion-side-chat${link.needs_you ? " needs-you" : ""}" data-ps-side-chat="${escapeText(link.conversation_id)}"` +
    ` aria-label="${escapeText(link.needs_you ? `${label}, needs you` : label)}"><span class="side-chat-title">${escapeText(label)}</span></span>`
  );
}

/**
 * The links to a message's side chats (REQ-256.1), below its text: "Side chat · ‹title›" each, with a dot
 * when the side chat needs the person. The first three show; the rest are behind a native disclosure,
 * "N more side chats", that opens in place and carries the dot when any of them needs the person. The
 * renderer makes a button of each link, which posts `openSideChat`. Empty when the message has no side chat.
 */
export function sideChatsMarkup(messageId: string, links: ReadonlyArray<SideChatLink>): string {
  if (links.length === 0) return "";
  const rest = links.slice(shownSideChatLinks);
  const more =
    rest.length === 0
      ? ""
      : `<details class="discussion-side-chats-more" id="side-chats-more-${escapeText(messageId)}">` +
        `<summary${rest.some((link) => link.needs_you) ? ' class="needs-you"' : ""}>${String(rest.length)} more side ${rest.length === 1 ? "chat" : "chats"}</summary>` +
        `${rest.map(sideChatLinkMarkup).join("")}</details>`;
  return `<div class="discussion-side-chats">${links.slice(0, shownSideChatLinks).map(sideChatLinkMarkup).join("")}${more}</div>`;
}

/** The line after a fork's copied messages. The renderer makes a button of the source's title (`openForkSource`). */
function forkOriginMarkup(origin: ForkOrigin): string {
  return origin.title === null
    ? `<p class="discussion-fork-origin"><span>Forked from a deleted discussion</span></p>`
    : `<p class="discussion-fork-origin"><span>Forked from</span>` +
        `<span class="discussion-fork-source">${escapeText(displayTitle(origin.title))}</span></p>`;
}

/** What assistive technology hears after the second agent's name, which its colour and avatar show. */
const secondAgentRole = `<span class="visually-hidden">, ${secondAgent}</span>`;

function secondAgentAvatar(name: string): string {
  return `<span class="discussion-avatar" aria-hidden="true">${escapeText(initials(name).slice(0, 1))}</span>`;
}

function secondAgentArticle(name: string, color: number, body: string): string {
  return (
    `<article class="discussion-message is-person is-second person-${String(color)}">${secondAgentAvatar(name)}` +
    `${body}</article>`
  );
}

/** One line, without the work of an agent. A reading is not announced: it often ends in silence. */
function secondDoingMarkup(name: string, color: number, doing: SecondAgentActivity["doing"]): string {
  const announced = doing === "reading" ? ' aria-live="off"' : ' role="status"';
  return secondAgentArticle(
    name,
    color,
    `<p class="discussion-second-doing"${announced}>${escapeText(name)} is ${doing}…</p>`,
  );
}

function secondFailedMarkup(name: string, color: number, turn: AgentTurn): string {
  const failure = { ...turn.work, steps: [], summary: "Failed" };
  const work = workMarkup(turn.runId, failure, turn.actions, undefined, secondAgent);
  return secondAgentArticle(
    name,
    color,
    `<div class="discussion-bubble"><header><strong>${escapeText(name)}</strong>${secondAgentRole}</header>` +
      `<div class="discussion-message-body">${work}</div></div>`,
  );
}

function messageMarkup(
  message: Message,
  previous: Message | undefined,
  shared: boolean,
  ownPin: string | null,
  work: ReadonlyMap<string, WorkLineModel>,
  spanIndex: number | undefined,
  effort: string | undefined,
  byId: ReadonlyMap<string, Message>,
  checkouts: ReadonlyMap<string, string> | undefined,
  modelNames: ReadonlyMap<string, string> | undefined,
  questionAnswers: readonly AgentQuestionAnswer[] | undefined,
  remainingWork: WorkLineModel | undefined,
  canFork: boolean,
  /** A fork's copy of a message: its agent run, with its instructions, stays with the original. */
  copied: boolean,
  /** The second agent's name where it wrote the message or was sent it, or for an answer to it. */
  second: string | null,
): string {
  // PeerSpec's own messages (stored by the removed look-again pass, REQ-185.6) sit unboxed like an agent's answer, with
  // a quiet name line and none of an agent's work, model or instructions.
  const app = message.author === "PeerSpec";
  const written = authorModel(message);
  // The second agent looks like another person in the discussion, named by its model.
  const guest = message.second_agent && written !== null;
  const agent = message.author !== "LocalHuman" && !app && !guest;
  const own = message.person.is_self && !guest;
  const author = guest ? (second ?? secondAgent) : authorLabel(message.author, message.person);
  // Only an agent's message names a model; a person's and PeerSpec's own messages do not.
  const model =
    written === null ? null : modelMeta(modelName(written, modelNames), own || guest ? effort : undefined);
  const authorTitle = guest
    ? `${model ?? author} · ${secondAgent}`
    : model === null
      ? author
      : `${author} · ${model}`;
  const instant = messageInstant(message.recorded_at);
  const sync = syncText(message.sync);
  // Participant layout preserves saved attribution even after sharing ends. Solo transcripts
  // keep their simpler bubbles without person colours, avatars or grouping.
  const classes = [
    "discussion-message",
    app ? "is-agent is-app" : agent ? "is-agent" : own ? "is-own" : "is-person",
  ];
  if (agent && own) classes.push("is-own");
  if (message.second_agent) classes.push("is-second");
  if (questionAnswers !== undefined) classes.push("is-question-answers");
  if (message.attachments.length > 0) classes.push("has-attachments");
  if (message.attachments.length > 0 && message.body.trim() === "") classes.push("has-no-text");
  let avatar = "";
  if (message.second_agent) {
    classes.push(`person-${String(secondAgentColor(ownPin))}`);
    if (guest) avatar = secondAgentAvatar(author);
  } else if (shared) {
    classes.push(`person-${String(personColorOf(message.person, ownPin))}`);
    if (continuesRun(message, previous)) classes.push("is-continued");
    // An agent has no avatar: its name ("Agent", "Jana's agent") says whose it is.
    if (!agent && !own && !app)
      avatar = `<span class="discussion-avatar" aria-hidden="true">${escapeText(initials(author))}</span>`;
  }
  const syncMarkup =
    sync === null
      ? ""
      : `<span class="discussion-message-sync" title="${escapeText(sync.title)}">${escapeText(sync.text)}</span>`;
  // Every person's message to an agent, named for the reader by the agent's owner, at the end of the name line.
  const addressed = message.addressed;
  const addressee = message.second_agent
    ? `to ${second ?? `the ${secondAgent}`}`
    : addressed === null
      ? null
      : addressedLabel(addressed.agent_owner);
  const label =
    agent || guest || app || addressee === null
      ? ""
      : `<span class="discussion-addressed">${escapeText(addressee)}</span>`;
  // Whom an agent answer replies to, where there are other people to tell apart.
  const replied = message.replies_to === null ? undefined : byId.get(message.replies_to);
  const answersGuest = agent && replied?.second_agent === true && second !== null;
  const replying = answersGuest
    ? `Replying to ${second}`
    : agent && shared
      ? replyingLabel(message, byId)
      : null;
  const replyingMarkup =
    replying === null ? "" : `<span class="discussion-replying">${escapeText(replying)}</span>`;
  const agentWork = (message.person.is_self ? work.get(message.id) : undefined) ?? unknownWork;
  const header =
    `<header title="${escapeText(authorTitle)}"><strong>${escapeText(author)}</strong>` +
    `${guest ? secondAgentRole : ""}${replyingMarkup}` +
    (model === null || guest ? "" : workMeta(model, agentWork)) +
    `${syncMarkup}${label}</header>`;
  // A request or steer says where it stands in its own bubble (REQ-115.7, SPEC-020 D6); only the owner's
  // decision is a card under the message.
  const owner = message.agent_request?.agent_owner;
  const checkout = owner === undefined ? undefined : checkouts?.get(owner.id);
  const requestStatus = requestStatusText(message, checkout ?? null);
  const status =
    requestStatus === null
      ? ""
      : `<p class="discussion-addressed discussion-request-status">${escapeText(requestStatus)}</p>`;
  const time =
    instant === null
      ? ""
      : `<time class="discussion-message-time" datetime="${instant.datetime}" title="${escapeText(instant.full)}"></time>`;
  const instructions =
    (agent || guest) && message.person.is_self && !copied
      ? '<span class="discussion-instructions">Instructions sent</span>'
      : "";
  const fork = (agent || guest) && canFork ? '<span class="discussion-fork">Fork from here</span>' : "";
  const actions = `<div class="discussion-message-actions">${time}${fork}${instructions}</div>`;
  const messageBody =
    questionAnswers === undefined ? message.html : questionAnswersMarkup(message.id, questionAnswers);
  // The quote cards follow an agent's work (which the renderer expects first) and lead the text; the links to
  // side chats end the body.
  const body =
    `<div class="discussion-message-body">${agent ? staticWorkMarkup(message.id, remainingWork ?? agentWork) : ""}` +
    `${viewerContextsMarkup(message.viewer_contexts)}${excerptRepliesMarkup(message.excerpt_replies)}${messageBody}${sideChatsMarkup(message.id, message.side_chats)}</div>`;
  const open = `<article id="message-${escapeText(message.id)}" class="${classes.join(" ")}" tabindex="0"${spanIndex === undefined ? "" : ` data-ps-source="${String(spanIndex)}"`}>`;
  // Agent answers are unboxed under their name; people's messages are bubbles with the avatar beside.
  return `${open}${avatar}${attachmentsMarkup(message.attachments, pictureScreens(message))}<div class="discussion-bubble">${header}${body}${missingPicturesMarkup(message)}${status}</div>${actions}</article>`;
}

/**
 * Your agent's turn that has not answered yet, as the message it will become: the agent's name with the
 * running disclosure below it. The answer replaces it, and its work keeps the container's id. A turn
 * that ended with an error stays there in its failed state until the person retries or dismisses it.
 */
function workingMarkup(
  runId: string,
  work: WorkLineModel,
  actions: readonly RunFailureAction[] | undefined,
  afterSteer?: string,
): string {
  const meta = work.active || work.failure !== null || work.stopped !== null ? "" : workMeta("Work", work);
  return (
    `<article class="discussion-message is-agent is-own"><div class="discussion-bubble">` +
    `<header><strong>${escapeText(agentLabel)}</strong>${meta}</header>` +
    `<div class="discussion-message-body">${staticWorkMarkup(runId, work, actions, afterSteer)}</div></div></article>`
  );
}

/** Earlier steps use a separate article at the steering boundary. */
function priorWorkMarkup(
  runId: string,
  steer: string,
  steps: WorkLineModel["steps"],
  active: boolean,
): string {
  return (
    `<article class="discussion-message is-agent is-own"><div class="discussion-bubble">` +
    `<header><strong>${escapeText(agentLabel)}</strong></header>` +
    `<div class="discussion-message-body">${priorStepsMarkup(runId, steer, active ? [] : steps, active)}</div></div></article>`
  );
}

/** The steps before a steering message; while the turn runs they are sent like its other work. */
function priorStepsMarkup(
  runId: string,
  steer: string,
  steps: WorkLineModel["steps"],
  active: boolean,
): string {
  return (
    `<div class="discussion-work${active ? " is-running is-prior" : ""}" id="work-${escapeText(runId)}:${escapeText(steer)}">` +
    `<ol class="discussion-work-steps">${workStepsMarkup(steps, active)}</ol></div>`
  );
}

/**
 * Another person's agent cooking, where its answer will appear: one line in the style of your own
 * agent's running line, "Alex's agent · Cooking · 0:42", with "Cooking" shimmering and the clock
 * counting from the start the owner's device reported (the renderer ticks it). It has no steps, so
 * the renderer makes no toggle of it. The status span is the one polite announcement.
 */
function peerTurnMarkup(turn: PeerAgentTurn): string {
  const name = escapeText(turn.name);
  const clock = ` · <time class="discussion-work-clock" datetime="${new Date(turn.startedAt).toISOString()}" aria-hidden="true"></time>`;
  return (
    `<article class="discussion-message is-agent"><div class="discussion-bubble"><div class="discussion-message-body">` +
    `<div class="discussion-work is-running" id="work-peer-${escapeText(turn.key)}"><p class="discussion-work-summary">` +
    `<span class="discussion-work-status" aria-hidden="true">${name} · <span class="discussion-work-label">Cooking</span>${clock}</span>` +
    `<span class="visually-hidden" role="status">${name} is cooking</span></p><ol class="discussion-work-steps"></ol></div>` +
    `</div></div></article>`
  );
}

/**
 * The transcript of `messages` in their given (submission) order, with the agents' `work` by message.
 * Confirmed steering separates the same run's work, also after completion.
 * `shared` says the specification is shared or
 * joined. Saved messages from other people retain the same colours, avatars, grouping and reply labels
 * after sharing ends.
 * `markers` adds the labels of messages to an agent, the turn in progress and the reasoning levels.
 */
export function transcriptMarkup(
  messages: ReadonlyArray<Message>,
  work: ReadonlyMap<string, WorkLineModel> = new Map(),
  messageSpans: ReadonlyMap<string, number> = new Map(),
  shared = false,
  markers: TranscriptMarkers = noMarkers,
): string {
  const showPeople = shared || hasOtherParticipants(messages);
  const byId = new Map(messages.map((message) => [message.id, message]));
  const workBefore = new Map<string, string[]>();
  const remainingWork = new Map<string, WorkLineModel>();
  let liveAfterSteer: string | undefined;
  for (const [runId, steeredMessages] of markers.steeredMessages ?? []) {
    if (steeredMessages.length === 0 || byId.get(runId)?.person.is_self === false) continue;
    const live = markers.working?.runId === runId ? markers.working : null;
    const model = live?.work ?? work.get(runId);
    if (model?.visible !== true) continue;
    const { before, remaining } = workSections(model, messages, steeredMessages);
    if (before.length === 0) continue;
    for (const { steer, steps } of before) {
      const articles = workBefore.get(steer) ?? [];
      if (steps.length > 0) articles.push(priorWorkMarkup(runId, steer, steps, model.active));
      workBefore.set(steer, articles);
    }
    if (live !== null) liveAfterSteer = before.at(-1)?.steer;
    remainingWork.set(runId, {
      ...remaining,
      visible: live !== null || remaining.steps.length > 0,
    });
  }
  const secondColor = secondAgentColor(markers.ownPin ?? null);
  const { second = null, secondFailed = null, secondDoing = null, modelNames } = markers;
  const failed =
    second === null || secondFailed === null
      ? ""
      : secondFailedMarkup(modelName(secondFailed.model ?? second, modelNames), secondColor, secondFailed);
  const doing =
    second === null || secondDoing === null
      ? ""
      : secondDoingMarkup(modelName(secondDoing.model ?? second, modelNames), secondColor, secondDoing.doing);
  // A failed answer stands under the message it was for, a failed reading at the end.
  const failedReading = markers.secondFailedReading === true;
  const answering = secondDoing?.doing === "reading" ? null : secondDoing;
  const asked = answering ?? (failedReading ? null : secondFailed);
  const askedModel = asked === null ? null : (asked.model ?? second);
  const askedLast = messages
    .filter((message) => message.second_agent && message.author === "LocalHuman")
    .at(-1);
  const lastCopied = messages.findIndex((message) => message.id === markers.forkedFrom?.last_message_id);
  const articles = messages
    .map((message, index) => {
      const replied = message.replies_to === null ? undefined : byId.get(message.replies_to);
      const heard = message.second_agent ? message : replied?.second_agent === true ? replied : null;
      return (
        (workBefore.get(message.id) ?? []).join("") +
        messageMarkup(
          message,
          workBefore.has(message.id) ? undefined : messages[index - 1],
          showPeople,
          markers.ownPin ?? null,
          work,
          messageSpans.get(message.id),
          markers.reasoning?.get(message.id),
          byId,
          markers.checkouts,
          markers.modelNames,
          markers.questionAnswers?.get(message.id),
          remainingWork.get(message.id),
          markers.canFork ?? false,
          index <= lastCopied,
          heard === null
            ? null
            : secondAgentName(heard, messages, heard === askedLast ? askedModel : null, modelNames),
        ) +
        (message === askedLast && !failedReading ? failed : "") +
        (markers.forkedFrom?.last_message_id === message.id ? forkOriginMarkup(markers.forkedFrom) : "")
      );
    })
    .join("");
  const peers = (markers.peerTurns ?? []).map(peerTurnMarkup).join("");
  const live = markers.working;
  const working =
    live === null
      ? ""
      : workingMarkup(live.runId, remainingWork.get(live.runId) ?? live.work, live.actions, liveAfterSteer);
  return `<section class="discussion-transcript">${articles}${failedReading ? failed : ""}${peers}${working}${doing}</section>`;
}
