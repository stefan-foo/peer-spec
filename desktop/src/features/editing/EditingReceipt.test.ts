// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { click, mount, query } from "../../components/mountForTest";
import { activity, job } from "./editingFixtures";
import { noEditing, SpecificationEditing } from "./editingStore";
import { EditingReceipt } from "./EditingReceipt";

describe("composer editing receipts", () => {
  const actions = new SpecificationEditing("spec", new EntityCache());

  it.each(["Running", "Applied"] as const)("does not repeat %s above the composer", (state) => {
    const current = job("current", { state });
    const view = mount(
      h(EditingReceipt, {
        editing: { ...noEditing, actions, activity: activity([current]) },
        job: current,
        conversationId: current.conversation_id,
      }),
    );
    expect(view.container.textContent).toBe("");
    expect(view.container.querySelector(".editing-receipt-stack")).toBeNull();
    view.unmount();
  });

  it("keeps a required review visible and retries only the selected failed request", () => {
    const review = job("review", { state: "WaitingForReview" });
    const view = mount(
      h(EditingReceipt, {
        editing: { ...noEditing, actions, activity: activity([review]) },
        job: review,
        conversationId: review.conversation_id,
      }),
    );
    expect(query(view.container, '[role="status"]').textContent).toBe("Waiting for review");
    const failed = job("failed", { state: "Failed", can_retry: true });
    const retry = vi.spyOn(actions, "retry").mockResolvedValue(true);
    view.rerender(
      h(EditingReceipt, {
        editing: { ...noEditing, actions, activity: activity([failed]) },
        job: failed,
        conversationId: failed.conversation_id,
      }),
    );
    expect(query(view.container, '[role="status"]').textContent).toBe("Failed");
    click(query(view.container, "button"));
    expect(retry).toHaveBeenCalledExactlyOnceWith(failed);
    view.unmount();
    retry.mockRestore();
  });
});
