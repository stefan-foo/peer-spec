import { type ReactElement, useEffect, useState } from "react";

import { Button } from "../../components";
import type { Message } from "../../generated/bindings";
import { approveAgentRequest, declineAgentRequest, steerAgentWithMessage } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";
import { approvedAsFollowUp, canSteerWith, pendingApprovals } from "./agentRequestModel";
import { agentRequestText, messageText } from "./messageText";

import "./agentRequestActions.css";

/** What the thread shows about an action's outcome: a failure, or a notice that nothing went wrong. */
export interface AgentRequestOutcome {
  failure: string | null;
  notice: string | null;
}

/** A row's message text as the reader sees it, once the core located its mentions. */
type Excerpt = { text: string } | { failure: string };

/**
 * The shown text of each row's message, keyed by message and version: a request for this reader's
 * agent without its leading agent token ({@link agentRequestText}), any other message as the
 * transcript shows it ({@link messageText}). Never the stored Markdown with its token links.
 */
function useExcerpts(
  rows: ReadonlyArray<{ message: Message; asksAgent: boolean }>,
): ReadonlyMap<string, Excerpt> {
  const [excerpts, setExcerpts] = useState<ReadonlyMap<string, Excerpt>>(new Map());
  const wanted = rows.map(({ message, asksAgent }) => ({
    key: excerptKey(message),
    body: message.body,
    asksAgent,
  }));
  const wantedKey = JSON.stringify(wanted);
  useEffect(() => {
    let current = true;
    const pending = JSON.parse(wantedKey) as typeof wanted;
    if (pending.length === 0) return;
    void Promise.all(
      pending.map(async ({ key, body, asksAgent }): Promise<[string, Excerpt]> => {
        try {
          return [key, { text: await (asksAgent ? agentRequestText(body) : messageText(body)) }];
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
 * The owner's actions on other people's messages in a discussion, under its transcript (SPEC-018
 * REQ-115.3, .7): Approve and Decline for a request for this device's agent that waits for the
 * owner, and "Steer my agent" beside a message of another person while the agent cooks here. The
 * renderer's transcript has no controls, so each row names the person and shows the message's
 * start; the row leaves as soon as the core reports an outcome. Nothing runs without a press.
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
  const waiting = new Set(pendingApprovals(messages).map((message) => message.id));
  const rows = messages.filter((message) => waiting.has(message.id) || canSteerWith(message, steerableAfter));
  const excerpts = useExcerpts(rows.map((message) => ({ message, asksAgent: waiting.has(message.id) })));
  if (rows.length === 0) return null;

  const run = (messageId: string, failed: string, action: () => Promise<AgentRequestOutcome>) => {
    setBusy(messageId);
    onOutcome({ failure: null, notice: null });
    action()
      .then(
        (outcome) => {
          onOutcome(outcome);
          onChanged();
        },
        (error: unknown) => {
          onOutcome({ failure: `${failed} ${describeFailure(error)}`, notice: null });
        },
      )
      .finally(() => {
        setBusy(null);
      });
  };
  const approve = (message: Message) => {
    run(message.id, "The request could not be approved:", async () => {
      const receipt = await approveAgentRequest(message.id);
      return { failure: null, notice: "AddedToFollowUps" in receipt ? approvedAsFollowUp : null };
    });
  };
  const decline = (message: Message) => {
    run(message.id, "The request could not be declined:", async () => {
      await declineAgentRequest(message.id);
      return { failure: null, notice: null };
    });
  };
  const steer = (message: Message) => {
    run(message.id, "Your agent could not be steered:", async () => {
      const result = await steerAgentWithMessage(message.id);
      return {
        failure: null,
        notice:
          "AddedToFollowUps" in result ? `Added to your follow-ups: ${result.AddedToFollowUps.reason}` : null,
      };
    });
  };

  return (
    <ul className="discussion-agent-requests" aria-label="Messages for your agent">
      {rows.map((message) => {
        const asksAgent = waiting.has(message.id);
        const edit = message.addressed?.action === "edit";
        const excerpt = excerpts.get(excerptKey(message));
        return (
          <li key={message.id} className="discussion-agent-request">
            <span className="discussion-agent-request-who">
              {asksAgent
                ? `${message.person.label} asked your agent${edit ? " to edit" : ""}`
                : message.person.label}
            </span>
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
              {asksAgent && (
                <>
                  <Button
                    size="small"
                    title="Don’t run your agent on this message"
                    disabled={busy !== null}
                    onClick={() => {
                      decline(message);
                    }}
                  >
                    Decline
                  </Button>
                  <Button
                    size="small"
                    variant="prominent"
                    title="Run your agent on this message"
                    disabled={busy !== null}
                    onClick={() => {
                      approve(message);
                    }}
                  >
                    Approve
                  </Button>
                </>
              )}
              {canSteerWith(message, steerableAfter) && (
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
              )}
            </span>
          </li>
        );
      })}
    </ul>
  );
}
