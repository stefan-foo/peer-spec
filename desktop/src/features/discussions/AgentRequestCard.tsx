import { type ReactElement, type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Button, Icon, MenuButton } from "../../components";
import type {
  AgentRequestCard as RequestCardKind,
  CodeContextStatus,
  Message,
  MessageAgentRequest,
  PersonRef,
} from "../../generated/bindings";
import { setAgentTalkOverride } from "../../ipc/agentSettings";
import { approveAgentRequest, declineAgentRequest } from "../../ipc/composer";
import type { ContentSuggestions } from "../reader/ContentSurface";
import { transcriptSlots } from "../review/transcriptSlots";
import {
  type AgentRequestOutcome,
  alwaysAllowLabel,
  approvedAsFollowUp,
  ownerCheckout,
  runRequestAction,
} from "./agentRequestModel";

import "../agent/workLine.css";
import "./agentRequestCard.css";

/** What the owner does with a request from its card. */
interface RequestDecisions {
  busy: boolean;
  approve: (message: Message, alwaysAllow: boolean) => void;
  decline: (message: Message) => void;
}

/** A request with the card the core says this reader sees under it. */
interface CardedRequest {
  message: Message;
  request: MessageAgentRequest & { card: RequestCardKind };
}

/** The words of a card that only says where a request stands. */
const statusText: Readonly<Record<"Waiting" | "Declined" | "Unfinished", (owner: PersonRef) => string>> = {
  Waiting: (owner) => `Requires ${owner.label}’s approval`,
  Declined: () => "Declined",
  Unfinished: () => "Didn’t finish",
};

/**
 * One request to another person's agent, directly under the question for everyone in the discussion
 * (SPEC-020 D6, REQ-130.1–2), as the core's `agent_request.card` says this reader sees it. The owner
 * sees Decline and a split Approve whose menu also allows the person from now on; everyone else sees
 * that it requires the owner's approval, that the owner's agent is cooking (with the owner's checkout
 * when it differs from the reader's), that it was declined, or that the run did not finish.
 * The answer itself follows in the transcript.
 */
export function AgentRequestCard({
  message,
  request,
  decisions,
  codeContext,
}: CardedRequest & {
  decisions: RequestDecisions;
  codeContext: CodeContextStatus | null;
}): ReactElement {
  const { card, agent_owner: owner } = request;
  if (card === "Decide") return <DecideCard message={message} decisions={decisions} />;
  const checkout = card === "Cooking" ? ownerCheckout(owner, codeContext) : null;
  return (
    <div className="agent-request-card" data-kind={card.toLowerCase()}>
      <span className="agent-request-card-text">
        {card === "Cooking" ? (
          <>
            <span className="agent-request-card-cooking">Cooking…</span>
            {checkout !== null && <span className="agent-request-card-detail"> {checkout}</span>}
          </>
        ) : (
          statusText[card](owner)
        )}
      </span>
    </div>
  );
}

/** The owner's card: Decline and a split Approve whose menu also allows the person from now on. */
function DecideCard({ message, decisions }: { message: Message; decisions: RequestDecisions }): ReactElement {
  const [menuOpen, setMenuOpen] = useState(false);
  const person = message.person;
  const allow = alwaysAllowLabel(person);
  return (
    <div
      className="agent-request-card"
      data-kind="decide"
      role="group"
      aria-label={`${person.label} asks your agent`}
    >
      <span className="agent-request-card-text">{person.label} asks your agent</span>
      <span className="agent-request-card-actions">
        <Button
          size="small"
          disabled={decisions.busy}
          onClick={() => {
            decisions.decline(message);
          }}
        >
          Decline
        </Button>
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
      </span>
    </div>
  );
}

/** The requests in `messages` that show a card now (the core's `agent_request.card`), in transcript order. */
function cardedRequests(messages: ReadonlyArray<Message>): CardedRequest[] {
  return messages.flatMap((message): CardedRequest[] => {
    const request = message.agent_request;
    return request === null || request.card === null
      ? []
      : [{ message, request: { ...request, card: request.card } }];
  });
}

/**
 * The request cards of a discussion as host slots directly after their requests, placed with the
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
  codeContext,
  onChanged,
  onOutcome,
}: {
  messages: ReadonlyArray<Message>;
  takenSpans: ReadonlyMap<string, number>;
  firstSpan: number;
  usedSlots: number;
  codeContext: CodeContextStatus | null;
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
        cardedRequests(messages),
        (carded) => carded.message.id,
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
        const receipt = await approveAgentRequest(message.id);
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

  const slots = placement.placed.map(({ item: carded, spanIndex }) => {
    const id = `agent-request-${carded.message.id}`;
    return {
      id,
      spanIndex,
      markup: "",
      controlsHeight: heights.get(id) ?? 40,
      controls: (
        <MeasuredRequestCard key={id} id={id} onMeasure={measure}>
          <AgentRequestCard {...carded} decisions={decisions} codeContext={codeContext} />
        </MeasuredRequestCard>
      ),
    };
  });
  const unplaced =
    placement.unplaced.length === 0 ? null : (
      <div className="agent-request-cards-unplaced" role="region" aria-label="Requests to agents">
        {placement.unplaced.map((carded) => (
          <AgentRequestCard
            key={carded.message.id}
            {...carded}
            decisions={decisions}
            codeContext={codeContext}
          />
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
