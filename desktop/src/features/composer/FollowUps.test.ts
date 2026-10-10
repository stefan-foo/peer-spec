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
  };
}

describe("FollowUpList", () => {
  const waiting = followUp("f1", "Then check the README", "Waiting");
  const held = followUp("f2", "And the rules", {
    Held: { reason: "DeliveryRefused", detail: "Four agent conversations are already active." },
  });

  it("offers Steer now for a waiting follow-up and Send now with the reason for a held one", () => {
    const handlers = { onEdit: vi.fn(), onSendNow: vi.fn(), onRemove: vi.fn() };
    const view = mount(
      h(FollowUpList, { followUps: [waiting, held], running: true, busy: false, ...handlers }),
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
    click(query(view.container, "button[aria-label^='Send follow-up “And']"));
    expect(handlers.onSendNow).toHaveBeenCalledWith(held);
    click(query(view.container, "button[aria-label^='Edit follow-up “And']"));
    expect(handlers.onEdit).toHaveBeenCalledWith(held);
    click(query(view.container, "button[aria-label^='Remove follow-up “Then']"));
    expect(handlers.onRemove).toHaveBeenCalledWith(waiting);
    view.unmount();
  });

  it("sends a waiting follow-up instead of steering when no turn runs, and renders nothing when empty", () => {
    const handlers = { onEdit: vi.fn(), onSendNow: vi.fn(), onRemove: vi.fn() };
    const view = mount(h(FollowUpList, { followUps: [waiting], running: false, busy: false, ...handlers }));
    expect(view.container.querySelector("button[aria-label^='Steer now']")).toBeNull();
    expect(query(view.container, "button[aria-label^='Send follow-up']").textContent).toBe("Send now");
    view.rerender(h(FollowUpList, { followUps: [], running: false, busy: false, ...handlers }));
    expect(view.container.querySelector("ul")).toBeNull();
    view.unmount();
  });
});
