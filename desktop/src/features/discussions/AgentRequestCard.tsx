import { type ReactElement, type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Button, Icon, MenuButton } from "../../components";
import type { Message } from "../../generated/bindings";
import { setAgentTalkOverride } from "../../ipc/agentSettings";
import { approveAgentRequest, declineAgentRequest } from "../../ipc/composer";
import type { ContentSuggestions } from "../reader/ContentSurface";
import { transcriptSlots } from "../review/transcriptSlots";
import {
  type AgentRequestOutcome,
  alwaysAllowLabel,
  approvedAsFollowUp,
  runRequestAction,
} from "./agentRequestModel";

import "../review/review.css";
import "./agentRequestCard.css";

/** What the owner does with a request from its card. */
interface RequestDecisions {
  busy: boolean;
  approve: (message: Message, alwaysAllow: boolean) => void;
  decline: (message: Message) => void;
}

/**
 * The owner's card under a request to their agent (SPEC-020 D6, REQ-130.1–2), styled as the
 * transcript's other decision cards (the change card): a header line, then the prominent split
 * Approve, whose menu also allows the person from now on, and Decline. Everyone else sees where the
 * request stands as a quiet line inside the request's bubble (`requestStatusText`).
 */
function DecideCard({ message, decisions }: { message: Message; decisions: RequestDecisions }): ReactElement {
  const [menuOpen, setMenuOpen] = useState(false);
  const person = message.person;
  const allow = alwaysAllowLabel(person);
  const heading = `${person.label} asks your agent`;
  return (
    <section className="proposal-card agent-request-card" data-kind="decide" aria-label={heading}>
      <div className="change-card">
        <div className="change-card-header">
          <span className="change-card-title">{heading}</span>
        </div>
        <div className="proposal-decisions">
          <span className="agent-request-approve">
            <Button
              size="small"
              variant="prominent"
              disabled={decisions.busy}
              onClick={() => {
                decisions.approve(message, false);
              }}
            >
              Approve
            </Button>
            <MenuButton
              label="More approval choices"
              icon={<Icon name="menu" size={12} />}
              variant="prominent"
              size="small"
              disabled={decisions.busy || person.pin === null}
              open={menuOpen}
              onOpenChange={setMenuOpen}
              actions={[
                {
                  label: allow.label,
                  description: allow.description,
                  onSelect: () => {
                    decisions.approve(message, true);
                  },
                },
              ]}
            />
          </span>
          <Button
            size="small"
            disabled={decisions.busy}
            onClick={() => {
              decisions.decline(message);
            }}
          >
            Decline
          </Button>
          <span className="proposal-decisions-spacer" />
        </div>
      </div>
    </section>
  );
}

/** The requests in `messages` that wait for this reader's decision (the core's `Decide` card), in transcript order. */
function decidedHere(messages: ReadonlyArray<Message>): Message[] {
  return messages.filter((message) => message.agent_request?.card === "Decide");
}

/**
 * The owner's request cards of a discussion as host slots directly after their requests, placed with the
 * suggestions' spans (`takenSpans`, from `firstSpan`, after `usedSlots` suggestion slots). Returns
 * the message spans the transcript markup needs, the slots, and the cards that did not fit (shown
 * under the transcript). Approving and declining report through `onOutcome` and read the
 * discussion again through `onChanged`.
 */
export function useRequestCardSlots({
  messages,
  takenSpans,
  firstSpan,
  usedSlots,
  onChanged,
  onOutcome,
}: {
  messages: ReadonlyArray<Message>;
  takenSpans: ReadonlyMap<string, number>;
  firstSpan: number;
  usedSlots: number;
  onChanged: () => void;
  onOutcome: (outcome: AgentRequestOutcome) => void;
}): { spans: ReadonlyMap<string, number>; slots: ContentSuggestions["slots"]; unplaced: ReactNode } {
  const [busy, setBusy] = useState(false);
  const [heights, setHeights] = useState<ReadonlyMap<string, number>>(new Map());
  const measure = useCallback((id: string, height: number) => {
    setHeights((current) => (current.get(id) === height ? current : new Map(current).set(id, height)));
  }, []);
  // Kept while its inputs are, so the transcript markup that takes its spans is not rebuilt each render.
  const placement = useMemo(
    () =>
      transcriptSlots(
        messages,
        decidedHere(messages),
        (message) => message.id,
        firstSpan,
        takenSpans,
        usedSlots,
      ),
    [messages, takenSpans, firstSpan, usedSlots],
  );

  const run = (failed: string, action: () => Promise<AgentRequestOutcome>) => {
    setBusy(true);
    void runRequestAction(failed, action, { onOutcome, onChanged }).finally(() => {
      setBusy(false);
    });
  };
  const decisions: RequestDecisions = {
    busy,
    // The request is approved first, so a later "without asking" start never takes it from the owner.
    approve: (message, alwaysAllow) => {
      run("The request could not be approved:", async () => {
        const receipt = await approveAgentRequest(message.id, message.version);
        if (alwaysAllow && message.person.pin !== null)
          await setAgentTalkOverride(message.person.pin, "without_asking");
        return { failure: null, notice: "AddedToFollowUps" in receipt ? approvedAsFollowUp : null };
      });
    },
    decline: (message) => {
      run("The request could not be declined:", async () => {
        await declineAgentRequest(message.id);
        return { failure: null, notice: null };
      });
    },
  };

  const slots = placement.placed.map(({ item: message, spanIndex }) => {
    const id = `agent-request-${message.id}`;
    return {
      id,
      spanIndex,
      markup: "",
      controlsHeight: heights.get(id) ?? 64,
      controls: (
        <MeasuredRequestCard key={id} id={id} onMeasure={measure}>
          <DecideCard message={message} decisions={decisions} />
        </MeasuredRequestCard>
      ),
    };
  });
  const unplaced =
    placement.unplaced.length === 0 ? null : (
      <div className="agent-request-cards-unplaced" role="region" aria-label="Requests to agents">
        {placement.unplaced.map((message) => (
          <DecideCard key={message.id} message={message} decisions={decisions} />
        ))}
      </div>
    );
  return { spans: placement.spans, slots, unplaced };
}

/** Reserves the card's full height at the current pane width. */
function MeasuredRequestCard({
  id,
  onMeasure,
  children,
}: {
  id: string;
  onMeasure: (id: string, height: number) => void;
  children: ReactElement;
}) {
  const element = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const node = element.current;
    if (node === null) return;
    const report = () => {
      onMeasure(id, Math.ceil(node.getBoundingClientRect().height));
    };
    report();
    const observer = new ResizeObserver(report);
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  }, [id, onMeasure]);
  return (
    <div ref={element} className="transcript-request">
      {children}
    </div>
  );
}
