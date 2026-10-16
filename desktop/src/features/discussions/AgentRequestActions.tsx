import { type ReactElement, useEffect, useState } from "react";

import { Button } from "../../components";
import type { Message } from "../../generated/bindings";
import { steerAgentWithMessage } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";
import type { AgentRequestOutcome } from "./AgentRequestCard";
import { steerableMessages } from "./agentRequestModel";
import { messageText } from "./messageText";

import "./agentRequestActions.css";

/** A row's message text as the reader sees it, once the core located its mentions. */
type Excerpt = { text: string } | { failure: string };

/**
 * The shown text of each row's message, keyed by message and version, as the transcript shows it
 * ({@link messageText}); never the stored Markdown with its token links.
 */
function useExcerpts(rows: ReadonlyArray<Message>): ReadonlyMap<string, Excerpt> {
  const [excerpts, setExcerpts] = useState<ReadonlyMap<string, Excerpt>>(new Map());
  const wantedKey = JSON.stringify(rows.map((message) => ({ key: excerptKey(message), body: message.body })));
  useEffect(() => {
    let current = true;
    const pending = JSON.parse(wantedKey) as Array<{ key: string; body: string }>;
    if (pending.length === 0) return;
    void Promise.all(
      pending.map(async ({ key, body }): Promise<[string, Excerpt]> => {
        try {
          return [key, { text: await messageText(body) }];
        } catch (error: unknown) {
          return [key, { failure: describeFailure(error) }];
        }
      }),
    ).then((entries) => {
      if (current) setExcerpts(new Map(entries));
    });
    return () => {
      current = false;
    };
  }, [wantedKey]);
  return excerpts;
}

const excerptKey = (message: Message) => `${message.id}:${String(message.version)}`;

/**
 * "Steer my agent" beside another person's later message while this device's agent cooks in the
 * discussion, under its transcript (SPEC-018 REQ-115.7). The renderer's transcript has no controls,
 * so each row names the person and shows the message's start; the row leaves as soon as the core
 * reports an outcome. Requests to the agent have their card under the question instead
 * (`AgentRequestCard`).
 */
export function AgentRequestActions({
  messages,
  steerableAfter,
  onChanged,
  onOutcome,
}: {
  messages: ReadonlyArray<Message>;
  /** The ordinal of the message that started this device's turn here; `null` while the agent does not cook here. */
  steerableAfter: number | null;
  /** The core recorded an outcome, so the discussion is read again. */
  onChanged: () => void;
  onOutcome: (outcome: AgentRequestOutcome) => void;
}): ReactElement | null {
  const [busy, setBusy] = useState<string | null>(null);
  const rows = steerableMessages(messages, steerableAfter);
  const excerpts = useExcerpts(rows);
  if (rows.length === 0) return null;

  const steer = (message: Message) => {
    setBusy(message.id);
    onOutcome({ failure: null, notice: null });
    steerAgentWithMessage(message.id)
      .then(
        (result) => {
          onOutcome({
            failure: null,
            notice:
              "AddedToFollowUps" in result
                ? `Added to your follow-ups: ${result.AddedToFollowUps.reason}`
                : null,
          });
          onChanged();
        },
        (error: unknown) => {
          onOutcome({ failure: `Your agent could not be steered: ${describeFailure(error)}`, notice: null });
        },
      )
      .finally(() => {
        setBusy(null);
      });
  };

  return (
    <ul className="discussion-agent-requests" aria-label="Messages for your agent">
      {rows.map((message) => {
        const excerpt = excerpts.get(excerptKey(message));
        return (
          <li key={message.id} className="discussion-agent-request">
            <span className="discussion-agent-request-who">{message.person.label}</span>
            {excerpt === undefined ? (
              <span className="discussion-agent-request-excerpt" />
            ) : "text" in excerpt ? (
              <span className="discussion-agent-request-excerpt" title={excerpt.text}>
                {excerpt.text}
              </span>
            ) : (
              <span className="discussion-agent-request-excerpt" title={excerpt.failure}>
                The message text could not be shown.
              </span>
            )}
            <span className="discussion-agent-request-actions">
              <Button
                size="small"
                title="Send this message into the turn your agent is working on"
                disabled={busy !== null}
                onClick={() => {
                  steer(message);
                }}
              >
                Steer my agent
              </Button>
            </span>
          </li>
        );
      })}
    </ul>
  );
}
