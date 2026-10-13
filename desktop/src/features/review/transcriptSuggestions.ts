import protocol from "../../../../renderer/protocol.json";
import type { Message, ProposalRow } from "../../generated/bindings";

/** A proposal's original message, with an independent presentation span for host controls. */
export interface TranscriptSuggestion {
  row: ProposalRow;
  spanIndex: number;
}

/**
 * Retains the core's message placement. Transcript spans follow every body span, so a record
 * cannot accidentally attach to a source block inside another message. Missing messages and
 * records beyond the renderer's bound remain available in the history footer.
 */
export function transcriptSuggestions(
  messages: readonly Message[],
  rows: readonly ProposalRow[],
  firstSpan: number = firstTranscriptSpan(messages),
) {
  let nextSpan = firstSpan;
  const spans = new Map<string, number>();
  const placed: TranscriptSuggestion[] = [];
  const unplaced: ProposalRow[] = [];
  const messageIds = new Set(messages.map((message) => message.id));
  for (const row of rows) {
    const messageId = row.placement_message_id;
    const span = spans.get(messageId) ?? nextSpan;
    // Each record uses a markup slot and a host-control slot in the existing protocol.
    if (
      !messageIds.has(messageId) ||
      span > protocol.limits.maximumSpanIndex ||
      (placed.length + 1) * 2 > protocol.limits.maximumInlineSlots
    ) {
      unplaced.push(row);
      continue;
    }
    if (!spans.has(messageId)) {
      spans.set(messageId, nextSpan);
      nextSpan += 1;
    }
    placed.push({ row, spanIndex: span });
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
