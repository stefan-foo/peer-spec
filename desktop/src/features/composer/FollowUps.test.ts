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
    mode: "Ask",
    choice: null,
    created_at: "2026-10-06T10:00:00Z",
    version: 1,
    state,
    attachments: [],
  };
}

describe("FollowUpList", () => {
  const waiting = followUp("f1", "Then check the README", "Waiting");
  const held = followUp("f2", "And the rules", {
    Held: { reason: "DeliveryRefused", detail: "Four agent conversations are already active." },
  });

  it("offers Steer now for every follow-up while the turn runs, and shows why one is held", () => {
    const handlers = { onEdit: vi.fn(), onSendNow: vi.fn(), onRemove: vi.fn() };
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
    expect(items[0]?.textContent).toContain("Queued · Ask");
    expect(items[1]?.textContent).toContain("Held: not sent");
    expect(query(items[1] as HTMLElement, "[data-held='true']").getAttribute("title")).toBe(
      "Four agent conversations are already active.",
    );

    click(query(view.container, "button[aria-label^='Steer now with follow-up “Then']"));
    expect(handlers.onSendNow).toHaveBeenCalledWith(waiting);
    click(query(view.container, "button[aria-label^='Steer now with follow-up “And']"));
    expect(handlers.onSendNow).toHaveBeenCalledWith(held);
    expect(view.container.querySelector("button[aria-label^='Send follow-up']")).toBeNull();
    click(query(view.container, "button[aria-label^='Edit follow-up “And']"));
    expect(handlers.onEdit).toHaveBeenCalledWith(held);
    click(query(view.container, "button[aria-label^='Remove follow-up “Then']"));
    expect(handlers.onRemove).toHaveBeenCalledWith(waiting);
    view.unmount();
  });

  it("sends a waiting follow-up instead of steering when no turn runs, and renders nothing when empty", () => {
    const handlers = { onEdit: vi.fn(), onSendNow: vi.fn(), onRemove: vi.fn() };
    const view = mount(
      h(FollowUpList, {
        followUps: [waiting],
        running: false,
        steerUnavailable: null,
        busy: false,
        ...handlers,
      }),
    );
    expect(view.container.querySelector("button[aria-label^='Steer now']")).toBeNull();
    expect(query(view.container, "button[aria-label^='Send follow-up']").textContent).toBe("Send now");
    view.rerender(
      h(FollowUpList, { followUps: [], running: false, steerUnavailable: null, busy: false, ...handlers }),
    );
    expect(view.container.querySelector("ul")).toBeNull();
    view.unmount();
  });

  it("disables Steer now with the core's reason when the turn takes no messages", () => {
    const handlers = { onEdit: vi.fn(), onSendNow: vi.fn(), onRemove: vi.fn() };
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
      view.container.querySelectorAll<HTMLButtonElement>("button[aria-label^='Steer now with follow-up']"),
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
    const handlers = { onEdit: vi.fn(), onSendNow: vi.fn(), onRemove: vi.fn() };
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
    expect(second?.textContent).toContain("Queued · Ask");
    expect(
      (query(second as HTMLElement, "button[aria-label^='Steer now']") as HTMLButtonElement).disabled,
    ).toBe(false);
    view.unmount();
  });

  it("names a follow-up of only attachments by its files, counts them, and cannot steer a running turn with them", () => {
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
    const view = mount(
      h(FollowUpList, {
        followUps: [files],
        running: true,
        steerUnavailable: null,
        busy: false,
        onEdit: vi.fn(),
        onSendNow: vi.fn(),
        onRemove: vi.fn(),
      }),
    );
    const row = query(view.container, "li");
    expect(row.textContent).toContain("image.png, notes.pdf");
    expect(row.textContent).toContain("Queued · Ask · 2 files");
    const steer = query(row, "button[aria-label^='Steer now']") as HTMLButtonElement;
    expect(steer.disabled).toBe(true);
    expect(steer.title).toMatch(/Attachments can’t steer a running turn/);
    view.unmount();
  });
});
