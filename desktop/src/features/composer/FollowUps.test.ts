// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { FollowUp } from "../../generated/bindings";
import { FollowUpList } from "./FollowUps";

function followUp(id: string, body: string, state: FollowUp["state"]): FollowUp {
  return {
    id,
    conversation_id: "c1",
    position: 1,
    body,
    mode: "Agent",
    choice: null,
    created_at: "2026-10-06T10:00:00Z",
    version: 1,
    state,
    attachments: [],
    excerpt_replies: [],
    viewer_contexts: [],
  };
}

describe("FollowUpList", () => {
  it("shows retained context labels separately from the clean queued request", () => {
    const request = {
      ...followUp("context", "Move it under the window", "Waiting"),
      viewer_contexts: [{ label: "Item · Stock shelf", relative_path: "list.inventory.json" }],
    };
    const view = mount(
      h(FollowUpList, {
        followUps: [request],
        ask: null,
        running: false,
        turnAnswersOnly: false,
        steerUnavailable: null,
        busy: false,
        onEdit: vi.fn(),
        onSendNow: vi.fn(),
        onAskNow: vi.fn(),
        onStopAsk: vi.fn(),
        onRemove: vi.fn(),
      }),
    );
    expect(view.container.querySelector(".viewer-context-chip")?.textContent).toBe("Item · Stock shelf");
    expect(view.container.querySelector(".pending-request-text")?.textContent).toBe(
      "Move it under the window",
    );
    expect(view.container.querySelector(".pending-request")?.getAttribute("title")).toBe(
      "Move it under the window",
    );
    view.unmount();
  });
  const waiting = followUp("f1", "Then check the README", "Waiting");
  const held = followUp("f2", "And the rules", {
    Held: { reason: "DeliveryRefused", detail: "Four agent conversations are already active." },
  });

  it("offers Steer for every follow-up while the turn runs, and shows why one is held", () => {
    const handlers = {
      ask: null,
      turnAnswersOnly: false,
      onEdit: vi.fn(),
      onSendNow: vi.fn(),
      onAskNow: vi.fn(),
      onStopAsk: vi.fn(),
      onRemove: vi.fn(),
    };
    const view = mount(
      h(FollowUpList, {
        followUps: [waiting, held],
        running: true,
        steerUnavailable: null,
        busy: false,
        ...handlers,
      }),
    );
    const items = view.container.querySelectorAll("li");
    expect(items).toHaveLength(2);
    expect(items[0]?.textContent).toContain("Queued");
    expect(items[1]?.textContent).toContain("Not sent");
    expect(query(items[1] as HTMLElement, "[data-held='true']").getAttribute("title")).toBe(
      "Not sent · Four agent conversations are already active.",
    );

    click(query(view.container, "button[aria-label^='Steer with follow-up “Then']"));
    expect(handlers.onSendNow).toHaveBeenCalledWith(waiting);
    click(query(view.container, "button[aria-label^='Steer with follow-up “And']"));
    expect(handlers.onSendNow).toHaveBeenCalledWith(held);
    expect(view.container.querySelector("button[aria-label^='Send follow-up']")).toBeNull();
    click(query(view.container, "button[aria-label^='Edit follow-up “And']"));
    expect(handlers.onEdit).toHaveBeenCalledWith(held);
    click(query(view.container, "button[aria-label^='Remove follow-up “Then']"));
    expect(handlers.onRemove).toHaveBeenCalledWith(waiting);
    view.unmount();
  });

  it("sends a waiting follow-up instead of steering when no turn runs, and renders nothing when empty", () => {
    const handlers = {
      ask: null,
      turnAnswersOnly: false,
      onEdit: vi.fn(),
      onSendNow: vi.fn(),
      onAskNow: vi.fn(),
      onStopAsk: vi.fn(),
      onRemove: vi.fn(),
    };
    const view = mount(
      h(FollowUpList, {
        followUps: [waiting],
        running: false,
        steerUnavailable: null,
        busy: false,
        ...handlers,
      }),
    );
    expect(view.container.querySelector("button[aria-label^='Steer with']")).toBeNull();
    expect(query(view.container, "button[aria-label^='Send follow-up']").textContent).toBe("Send now");
    view.rerender(
      h(FollowUpList, { followUps: [], running: false, steerUnavailable: null, busy: false, ...handlers }),
    );
    expect(view.container.querySelector("ul")).toBeNull();
    view.unmount();
  });

  it("disables Steer with the core's reason when the turn takes no messages", () => {
    const handlers = {
      ask: null,
      turnAnswersOnly: false,
      onEdit: vi.fn(),
      onSendNow: vi.fn(),
      onAskNow: vi.fn(),
      onStopAsk: vi.fn(),
      onRemove: vi.fn(),
    };
    const reason =
      "This Claude Code session can't take messages during a turn. The message will be sent after the turn.";
    const view = mount(
      h(FollowUpList, {
        followUps: [waiting, held],
        running: true,
        steerUnavailable: reason,
        busy: false,
        ...handlers,
      }),
    );
    const steers = Array.from(
      view.container.querySelectorAll<HTMLButtonElement>("button[aria-label^='Steer with follow-up']"),
    );
    // A held row cannot be sent past a turn that takes no messages either.
    expect(steers).toHaveLength(2);
    for (const steer of steers) {
      expect(steer.disabled).toBe(true);
      expect(steer.getAttribute("title")).toBe(reason);
    }
    expect(
      (query(view.container, "button[aria-label^='Edit follow-up “Then']") as HTMLButtonElement).disabled,
    ).toBe(false);
    view.unmount();
  });

  it("shows a row being sent as Sending, with nothing to change until it is delivered or returned", () => {
    const handlers = {
      ask: null,
      turnAnswersOnly: false,
      onEdit: vi.fn(),
      onSendNow: vi.fn(),
      onAskNow: vi.fn(),
      onStopAsk: vi.fn(),
      onRemove: vi.fn(),
    };
    const sending = followUp("f3", "Also read the tests", "Sending");
    const view = mount(
      h(FollowUpList, {
        followUps: [sending, waiting],
        running: true,
        steerUnavailable: null,
        busy: false,
        ...handlers,
      }),
    );
    const [first, second] = Array.from(view.container.querySelectorAll("li"));
    expect(first?.textContent).toContain("Sending");
    for (const button of Array.from((first as HTMLElement).querySelectorAll("button"))) {
      expect(button.disabled).toBe(true);
    }
    expect(second?.textContent).toContain("Queued");
    expect(
      (query(second as HTMLElement, "button[aria-label^='Steer with']") as HTMLButtonElement).disabled,
    ).toBe(false);
    // Written to the agent, it waits for the agent to confirm it.
    view.rerender(
      h(FollowUpList, {
        followUps: [followUp("f3", "Also read the tests", "Sent")],
        running: true,
        steerUnavailable: null,
        busy: false,
        ...handlers,
      }),
    );
    expect(query(view.container, "li").textContent).toContain("Sent, waiting for the agent");
    view.unmount();
  });

  it("names a follow-up of only attachments by its files, counts them, and steers with them", () => {
    const attachment = {
      id: "a1",
      name: "image.png",
      media_type: "image/png",
      bytes: 10,
      width: 4,
      height: 3,
      digest: "d".repeat(64),
    };
    const files = {
      ...followUp("f3", "", "Waiting"),
      attachments: [attachment, { ...attachment, id: "a2", name: "notes.pdf" }],
    };
    const sendNow = vi.fn();
    const view = mount(
      h(FollowUpList, {
        followUps: [files],
        running: true,
        steerUnavailable: null,
        busy: false,
        ask: null,
        turnAnswersOnly: false,
        onEdit: vi.fn(),
        onSendNow: sendNow,
        onAskNow: vi.fn(),
        onStopAsk: vi.fn(),
        onRemove: vi.fn(),
      }),
    );
    const row = query(view.container, "li");
    expect(row.textContent).toContain("image.png, notes.pdf");
    expect(row.textContent).toContain("Queued · 2 files");
    const steer = query(row, "button[aria-label^='Steer with']") as HTMLButtonElement;
    expect(steer.disabled).toBe(false);
    click(steer);
    expect(sendNow).toHaveBeenCalledExactlyOnceWith(files);
    view.unmount();
  });
});
