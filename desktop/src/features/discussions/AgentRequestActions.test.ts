// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { Message, PersonRef } from "../../generated/bindings";
import {
  approveAgentRequest,
  declineAgentRequest,
  locatePeerTokens,
  locateReferences,
  locateSkillMentions,
  steerAgentWithMessage,
} from "../../ipc/composer";
import { AgentRequestActions } from "./AgentRequestActions";

vi.mock("../../ipc/composer", () => ({
  approveAgentRequest: vi.fn(),
  declineAgentRequest: vi.fn(),
  steerAgentWithMessage: vi.fn(),
  locateSkillMentions: vi.fn(),
  locatePeerTokens: vi.fn(),
  locateReferences: vi.fn(),
}));

const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };
const jana: PersonRef = { id: "p-jana", label: "Jana", is_self: false, pin: "b".repeat(64) };

function message(ordinal: number, waiting: boolean): Message {
  return {
    id: `m${String(ordinal)}`,
    conversation_id: "c1",
    ordinal,
    version: 1,
    body: "Can you check REQ-012?",
    html: "",
    actor: "local-human",
    author: "LocalHuman",
    person: jana,
    sync: "Committed",
    addressed: waiting ? { action: "edit", agent_owner: self } : null,
    agent_request: waiting ? { agent_owner: self, state: "Waiting" } : null,
    recorded_at: "2026-10-15T10:00:00Z",
  };
}

const buttons = (container: HTMLElement) =>
  Array.from(container.querySelectorAll("button")).map((button) => button.textContent);
const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));

describe("the owner's actions under the transcript", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(locateSkillMentions).mockResolvedValue([]);
    vi.mocked(locatePeerTokens).mockResolvedValue([]);
    vi.mocked(locateReferences).mockResolvedValue([]);
  });

  function show(messages: Message[], steerableAfter: number | null) {
    const outcomes: Array<{ failure: string | null; notice: string | null }> = [];
    const changed = vi.fn();
    const view = mount(
      h(AgentRequestActions, {
        messages,
        steerableAfter,
        onChanged: changed,
        onOutcome: (outcome) => outcomes.push(outcome),
      }),
    );
    return { view, outcomes, changed };
  }

  it("shows nothing when there is no request and the agent is not cooking", () => {
    const { view } = show([message(1, false)], null);
    expect(view.container.querySelector("ul")).toBeNull();
  });

  it("shows Decline and Approve for a request that waits, and says what it asks", () => {
    const { view } = show([message(1, true)], null);
    expect(buttons(view.container)).toEqual(["Decline", "Approve"]);
    expect(view.container.textContent).toContain("Jana asked your agent to edit");
  });

  it("shows the request as the reader sees it, without the token of your agent that the row already names", async () => {
    const pin = "c".repeat(64);
    const agent = `[@Alex's agent](peer-agent:${pin})`;
    const reference = "[#REQ-012](peer-ref:requirement/REQ-012)";
    const body = `${agent} please reword ${reference}`;
    const at = (text: string) => ({
      start_utf8: body.indexOf(text),
      end_utf8: body.indexOf(text) + text.length,
      start_utf16: body.indexOf(text),
      end_utf16: body.indexOf(text) + text.length,
    });
    vi.mocked(locatePeerTokens).mockResolvedValue([
      { kind: "agent", pin, label: "@agent", names_reader: true, person: self, ...at(agent) },
    ]);
    vi.mocked(locateReferences).mockResolvedValue([
      { kind: "requirement", label: "#REQ-012", passage: null, ...at(reference) },
    ]);
    const { view } = show([{ ...message(1, true), body }], null);
    await settle();
    const excerpt = query(view.container, ".discussion-agent-request-excerpt");
    expect(excerpt.textContent).toBe("please reword #REQ-012");
    expect(view.container.innerHTML).not.toContain("](peer-");
  });

  it("approves once, then reads the discussion again", async () => {
    vi.mocked(approveAgentRequest).mockResolvedValue({
      Acted: { action: { TurnStarted: { run_id: "r1" } } },
    });
    const { view, outcomes, changed } = show([message(1, true)], null);
    click(query(view.container, "button[data-variant='prominent']"));
    await settle();
    expect(approveAgentRequest).toHaveBeenCalledExactlyOnceWith("m1");
    expect(changed).toHaveBeenCalledTimes(1);
    expect(outcomes.at(-1)).toEqual({ failure: null, notice: null });
  });

  it("says when approving kept the message as a follow-up, as a notice and not as a failure", async () => {
    vi.mocked(approveAgentRequest).mockResolvedValue({ AddedToFollowUps: { follow_up_id: "f1" } });
    const { view, outcomes } = show([message(1, true)], null);
    click(query(view.container, "button[data-variant='prominent']"));
    await settle();
    expect(outcomes.at(-1)?.failure).toBeNull();
    expect(outcomes.at(-1)?.notice).toContain("follow-ups");
  });

  it("declines, and shows a refusal the way every failed action is shown", async () => {
    vi.mocked(declineAgentRequest).mockRejectedValue(new Error("The request was already answered."));
    const { view, outcomes, changed } = show([message(1, true)], null);
    // Decline is the first button of the row.
    click(query(view.container, "button"));
    await settle();
    expect(declineAgentRequest).toHaveBeenCalledExactlyOnceWith("m1");
    expect(changed).not.toHaveBeenCalled();
    expect(outcomes.at(-1)?.failure).toContain("The request could not be declined:");
  });

  it("offers Steer my agent beside a later message while the agent cooks, and reports why it became a follow-up", async () => {
    vi.mocked(steerAgentWithMessage).mockResolvedValue({
      AddedToFollowUps: { follow_up_id: "f2", reason: "The turn takes no messages yet." },
    });
    const { view, outcomes } = show([message(1, false), message(5, false)], 4);
    expect(buttons(view.container)).toEqual(["Steer my agent"]);
    click(query(view.container, "button"));
    await settle();
    expect(steerAgentWithMessage).toHaveBeenCalledExactlyOnceWith("m5");
    expect(outcomes.at(-1)?.notice).toBe("Added to your follow-ups: The turn takes no messages yet.");
  });

  it("offers all three on a request that waits while the agent cooks", () => {
    const { view } = show([message(5, true)], 4);
    expect(buttons(view.container)).toEqual(["Decline", "Approve", "Steer my agent"]);
  });
});
