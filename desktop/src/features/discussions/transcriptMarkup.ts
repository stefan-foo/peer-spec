import { calendarDaysBetween, shortDate, yesterdayWord } from "../../components/localTime";
import type { Message, MessageSync } from "../../generated/bindings";
import { authorLabel } from "./discussionModel";
import { type WorkLineModel, workLineModel } from "../agent/workLineModel";

/**
 * The markup of a discussion transcript for the content surface (design §7.3: all messages of a
 * discussion in one surface, not one web view per message). Each message's body is the markup
 * the core rendered; this adds only the header the renderer's transcript styles expect (author
 * and time). The renderer sanitizes the whole markup again.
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

const messageTime = new Intl.DateTimeFormat(undefined, { timeStyle: "short" });
const messageFullTime = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "long" });

/**
 * The short local label of a recorded instant, and its full date and time for the tooltip. A
 * message from today shows its time only ("14:05"); one from yesterday adds "Yesterday", an older
 * one its date ("3 Oct 14:05"), with the year when it is not this year, so a discussion that
 * spans days reads unambiguously. `now` is the current instant.
 */
export function messageTimes(recordedAt: string, now: Date = new Date()): { short: string; full: string } {
  const instant = new Date(recordedAt);
  if (Number.isNaN(instant.getTime())) {
    return { short: "", full: "" };
  }
  const time = messageTime.format(instant);
  const days = calendarDaysBetween(instant.getTime(), now.getTime());
  const day = days === 0 ? "" : days === 1 ? yesterdayWord() : shortDate(instant, now);
  return {
    short: day === "" ? time : `${day} ${time}`,
    full: messageFullTime.format(instant),
  };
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

/** The work line of an agent reply: the summary, and the steps on a thin rail with a verb column. */
function workMarkup(model: WorkLineModel): string {
  if (!model.visible) return "";
  return `<details class="discussion-work-line"${model.active ? " data-active open" : ""}><summary title="Duration of reported work, from provider step observation times">${escapeText(model.summary)}</summary><ol>${model.steps
    .map(workStepMarkup)
    .join("")}</ol></details>`;
}

function messageMarkup(
  message: Message,
  now: Date,
  shared: boolean,
  work: ReadonlyMap<string, WorkLineModel>,
  spanIndex: number | undefined,
): string {
  const author = authorLabel(message.author, message.person);
  const agent = message.author !== "LocalHuman";
  const owner = message.person.is_self ? "you" : message.person.label;
  const model = message.author === "LocalHuman" ? null : message.author.Provider.model;
  const authorTitle = model === null ? author : `${author} · ${model} · for ${owner}`;
  const times = messageTimes(message.recorded_at, now);
  const sync = syncText(message.sync);
  const shownTime = sync === null ? times.short : `${times.short} · ${sync.text}`;
  const timeTitle = sync === null ? times.full : `${sync.title}. ${times.full}`;
  return (
    `<article class="discussion-message"${spanIndex === undefined ? "" : ` data-ps-source="${String(spanIndex)}"`}><header title="${escapeText(authorTitle)}">` +
    // The who-line (prototype `.msg .who`): "Agent", then "for you · model · 7:17" in quiet text.
    `<strong>${escapeText(author)}</strong><span class="discussion-message-meta">` +
    (agent && shared ? `<span class="discussion-agent-owner">for ${escapeText(owner)}</span> · ` : "") +
    (model === null ? "" : `${escapeText(model)} · `) +
    `<span class="discussion-message-time" title="${escapeText(timeTitle)}">${escapeText(shownTime)}</span></span>` +
    `</header><div class="discussion-message-body">${agent ? workMarkup(work.get(message.id) ?? workLineModel(null, null, now.getTime())) : ""}${message.html}</div></article>`
  );
}

/**
 * The transcript of `messages` in their given (submission) order; `now` decides which messages are
 * from today or yesterday (see {@link messageTimes}).
 */
export function transcriptMarkup(
  messages: ReadonlyArray<Message>,
  now: Date = new Date(),
  work: ReadonlyMap<string, WorkLineModel> = new Map(),
  messageSpans: ReadonlyMap<string, number> = new Map(),
): string {
  const shared = new Set(messages.map((message) => message.person.id)).size > 1;
  const articles = messages
    .map((message) => messageMarkup(message, now, shared, work, messageSpans.get(message.id)))
    .join("");
  return `<section class="discussion-transcript">${articles}</section>`;
}
