// @vitest-environment happy-dom
import { act, createElement as h, Fragment } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type {
  AgentRequestCard as RequestCardKind,
  AgentRequestState,
  Message,
  PersonRef,
} from "../../generated/bindings";
import { setAgentTalkOverride } from "../../ipc/agentSettings";
import { approveAgentRequest, declineAgentRequest } from "../../ipc/composer";
import { useRequestCardSlots } from "./AgentRequestCard";
import type { AgentRequestOutcome } from "./agentRequestModel";

vi.mock("../../ipc/composer", () => ({
  approveAgentRequest: vi.fn(),
  declineAgentRequest: vi.fn(),
}));
vi.mock("../../ipc/agentSettings", () => ({
  setAgentTalkOverride: vi.fn(),
}));

const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };
const alex: PersonRef = { id: "p-alex", label: "Alex", is_self: false, pin: "b".repeat(64) };
const anna: PersonRef = { id: "p-anna", label: "Anna", is_self: false, pin: "c".repeat(64) };

/** The state behind each card the core shows. */
const stateOf: Record<RequestCardKind, AgentRequestState> = {
  Decide: "Waiting",
  Waiting: "Waiting",
  Cooking: "Approved",
  Declined: "Declined",
  Unfinished: "Unfinished",
};

/** A request by `person` to `owner`'s agent, with the card the core gives this reader (`null`: none). */
function request(
  person: PersonRef,
  owner: PersonRef,
  card: RequestCardKind | null,
  state?: AgentRequestState,
): Message {
  return {
    id: "m1",
    conversation_id: "c1",
    ordinal: 1,
    version: 1,
    body: "What does REQ-012 say about hard failures?",
    html: "",
    actor: "local-human",
    author: "LocalHuman",
    person,
    sync: "Committed",
    addressed: { action: "ask", agent_owner: owner },
    agent_request: { agent_owner: owner, state: state ?? (card === null ? "Steered" : stateOf[card]), card },
    replies_to: null,
    suggested_replies: [],
    attachments: [],
    design_pictures: [],
    second_agent: false,
    excerpt_replies: [],
    viewer_contexts: [],
    side_chats: [],
    recorded_at: "2026-10-16T10:00:00Z",
  };
}

const noSpans = new Map<string, number>();
const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
const buttons = (container: HTMLElement) =>
  Array.from(container.querySelectorAll("button")).map(
    (button) => button.textContent || button.getAttribute("aria-label"),
  );

/** The thread's use of the slots: each slot's controls in transcript order. */
function Cards(props: {
  messages: Message[];
  onChanged: () => void;
  onOutcome: (outcome: AgentRequestOutcome) => void;
}) {
  const { slots } = useRequestCardSlots({
    messages: props.messages,
    takenSpans: noSpans,
    firstSpan: 0,
    usedSlots: 0,
    onChanged: props.onChanged,
    onOutcome: props.onOutcome,
  });
  return h(Fragment, null, ...slots.map((slot) => slot.controls));
}

function show(messages: Message[]) {
  const outcomes: AgentRequestOutcome[] = [];
  const changed = vi.fn();
  const view = mount(
    h(Cards, { messages, onChanged: changed, onOutcome: (outcome) => outcomes.push(outcome) }),
  );
  return { view, outcomes, changed };
}

describe("the request card (SPEC-020 D6, SCN-394)", () => {
  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === "undefined")
      vi.stubGlobal(
        "ResizeObserver",
        class {
          observe() {}
          disconnect() {}
        },
      );
  });
  beforeEach(() => {
    vi.resetAllMocks();
  });

  it("is shown only to the owner, who decides; everyone else reads the request's own status line", () => {
    for (const card of ["Waiting", "Cooking", "Declined", "Unfinished"] as const)
      expect(show([request(self, anna, card)]).view.container.textContent).toBe("");
    expect(show([request(self, anna, null, "Approved")]).view.container.textContent).toBe("");
  });

  it("offers the owner a decision card like the change card: the prominent split Approve, then Decline", () => {
    const { view } = show([request(alex, self, "Decide")]);
    expect(query(view.container, ".proposal-card .change-card-title").textContent).toBe(
      "Alex asks your agent",
    );
    expect(buttons(view.container)).toEqual(["Approve", "More approval choices", "Decline"]);
  });

  it("approves once, then reads the discussion again", async () => {
    vi.mocked(approveAgentRequest).mockResolvedValue({
      Acted: { action: { TurnStarted: { run_id: "r1" } } },
    });
    const { view, outcomes, changed } = show([request(alex, self, "Decide")]);
    click(query(view.container, ".agent-request-approve > button"));
    await settle();
    expect(approveAgentRequest).toHaveBeenCalledExactlyOnceWith("m1", 1);
    expect(setAgentTalkOverride).not.toHaveBeenCalled();
    expect(changed).toHaveBeenCalledTimes(1);
    expect(outcomes.at(-1)).toEqual({ failure: null, notice: null });
  });

  it("always allows the person from the Approve menu: approves, then lets them ask without approval", async () => {
    vi.mocked(approveAgentRequest).mockResolvedValue({ AddedToFollowUps: { follow_up_id: "f1" } });
    vi.mocked(setAgentTalkOverride).mockResolvedValue({ policy: "ask_each_time", overrides: [] });
    const { view, outcomes } = show([request(alex, self, "Decide")]);
    click(query(view.container, "button[aria-haspopup='menu']"));
    const item = query(document.body, '[role="menuitem"]');
    expect(item.textContent).toContain("Always allow Alex");
    expect(item.textContent).toContain("Also lets your agent read Alex’s messages");
    click(item);
    await settle();
    expect(approveAgentRequest).toHaveBeenCalledExactlyOnceWith("m1", 1);
    expect(setAgentTalkOverride).toHaveBeenCalledExactlyOnceWith(alex.pin, "without_asking");
    expect(outcomes.at(-1)?.notice).toContain("follow-ups");
    view.unmount();
  });

  it("declines, and shows a refusal the way every failed action is shown", async () => {
    vi.mocked(declineAgentRequest).mockRejectedValue(new Error("The request was already answered."));
    const { view, outcomes, changed } = show([request(alex, self, "Decide")]);
    const decline = Array.from(view.container.querySelectorAll("button")).find(
      (button) => button.textContent === "Decline",
    );
    if (decline === undefined) throw new Error("Decline is missing");
    click(decline);
    await settle();
    expect(declineAgentRequest).toHaveBeenCalledExactlyOnceWith("m1");
    expect(changed).not.toHaveBeenCalled();
    expect(outcomes.at(-1)?.failure).toContain("The request could not be declined:");
  });
});
