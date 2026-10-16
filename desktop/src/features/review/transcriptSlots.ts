import protocol from "../../../../renderer/protocol.json";
import type { Message } from "../../generated/bindings";

/**
 * Places host slots directly after the transcript messages they belong to (the suggestions of a
 * discussion and its request cards) and returns the message spans the transcript markup needs.
 * Transcript spans follow every body span, so a slot cannot accidentally attach to a source block
 * inside another message. A message that already has a span (`taken`, an earlier placement) keeps
 * it; others get the next free span from `firstSpan`, and `usedSlots` slots are already placed. Each
 * item takes a markup slot and a host-control slot; an item whose message is not loaded, or beyond
 * the renderer's bounds, is `unplaced` and stays available below the transcript.
 */
export function transcriptSlots<T>(
  messages: readonly Message[],
  items: readonly T[],
  messageOf: (item: T) => string,
  firstSpan: number = firstTranscriptSpan(messages),
  taken: ReadonlyMap<string, number> = new Map(),
  usedSlots = 0,
): { spans: Map<string, number>; placed: Array<{ item: T; spanIndex: number }>; unplaced: T[] } {
  const spans = new Map(taken);
  let nextSpan = Math.max(firstSpan, ...Array.from(taken.values(), (span) => span + 1));
  const placed: Array<{ item: T; spanIndex: number }> = [];
  const unplaced: T[] = [];
  const messageIds = new Set(messages.map((message) => message.id));
  for (const item of items) {
    const messageId = messageOf(item);
    const span = spans.get(messageId) ?? nextSpan;
    if (
      !messageIds.has(messageId) ||
      span > protocol.limits.maximumSpanIndex ||
      (usedSlots + placed.length + 1) * 2 > protocol.limits.maximumInlineSlots
    ) {
      unplaced.push(item);
      continue;
    }
    if (!spans.has(messageId)) {
      spans.set(messageId, span);
      nextSpan += 1;
    }
    placed.push({ item, spanIndex: span });
  }
  return { spans, placed, unplaced };
}

/** The first span after every message body span; it depends on the messages only, not on the records. */
export function firstTranscriptSpan(messages: readonly Message[]): number {
  let nextSpan = 0;
  for (const message of messages) {
    for (const match of message.html.matchAll(/\bdata-ps-source=["'](\d+)["']/g)) {
      nextSpan = Math.max(nextSpan, Number(match[1]) + 1);
    }
  }
  return nextSpan;
}
