// @vitest-environment happy-dom
import { act, createElement as h, type ReactElement, useEffect } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { useDirtyGuard } from "./DirtyGuard";
import { DraftFooter } from "./DraftFooter";
import { DraftRegistryContext, useDraft, useDraftRegistry, useDraftState } from "./drafts";

/** A page with a text draft, as Prompts will have: footer, registration with the dialog. */
function Page({ write }: { write: (text: string) => Promise<void> }): ReactElement {
  const draft = useDraftState<string>(write);
  const { load } = draft;
  useEffect(() => {
    load("stored");
  }, [load]);
  useDraft("prompts", { dirty: draft.dirty, save: draft.save, revert: draft.revert });
  return h(
    "div",
    null,
    h("output", { id: "value" }, draft.value),
    h(
      "button",
      {
        id: "edit",
        onClick: () => {
          draft.edit("changed");
        },
      },
      "Edit",
    ),
    h(
      "button",
      {
        id: "edit-again",
        onClick: () => {
          draft.edit("changed again");
        },
      },
      "Edit again",
    ),
    h(DraftFooter, {
      dirty: draft.dirty,
      saving: draft.saving,
      failure: draft.failure,
      onRevert: draft.revert,
      onSave: () => {
        void draft.save();
      },
    }),
  );
}

/** The dialog side: the registry, a close control and the guard's question. */
function Dialog(props: {
  write: (text: string) => Promise<void>;
  onClose: () => void;
  onSaveFailed: (pageId: string) => void;
}): ReactElement {
  const registry = useDraftRegistry();
  const guard = useDirtyGuard(registry, props.onClose, props.onSaveFailed);
  return h(
    DraftRegistryContext,
    { value: registry },
    h(Page, { write: props.write }),
    h("button", { id: "close", onClick: guard.requestClose }, "Close"),
    h("output", { id: "dirty-pages" }, [...registry.dirtyIds].join(",")),
    guard.question,
  );
}

/** Lets the chained promises of Save (the write, then the guard) finish inside act. */
async function settle(): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

function setup(write: (text: string) => Promise<void> = () => Promise.resolve()) {
  const onClose = vi.fn();
  const onSaveFailed = vi.fn();
  const view = mount(h(Dialog, { write, onClose, onSaveFailed }));
  const press = (selector: string): void => {
    click(query(view.container, selector));
  };
  // The text of a button, in the open question when there is one (the footer has its own Save).
  const pressByText = (text: string): void => {
    const scope = document.querySelector("dialog") ?? document;
    const button = [...scope.querySelectorAll("button")].find((candidate) => candidate.textContent === text);
    if (button === undefined) throw new Error(`No button "${text}"`);
    click(button);
  };
  return { view, onClose, onSaveFailed, press, pressByText };
}

describe("a page with a text draft and the dirty guard", () => {
  it("closes at once when nothing is unsaved", () => {
    const { view, onClose, press } = setup();
    press("#close");
    expect(onClose).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("marks the page dirty, and Revert returns to the stored value", () => {
    const { view, press, pressByText } = setup();
    press("#edit");
    expect(query(view.container, "#value").textContent).toBe("changed");
    expect(query(view.container, "#dirty-pages").textContent).toBe("prompts");
    expect(view.container.textContent).toContain("Unsaved changes");
    pressByText("Revert");
    expect(query(view.container, "#value").textContent).toBe("stored");
    expect(query(view.container, "#dirty-pages").textContent).toBe("");
    view.unmount();
  });

  it("asks before closing a dirty page; Cancel keeps it open and the draft", () => {
    const { view, onClose, press, pressByText } = setup();
    press("#edit");
    press("#close");
    expect(document.querySelector("dialog")?.textContent).toContain("Save changes before closing?");
    pressByText("Cancel");
    expect(document.querySelector("dialog")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
    expect(query(view.container, "#value").textContent).toBe("changed");
    view.unmount();
  });

  it("Discard reverts the draft and closes", () => {
    const write = vi.fn(() => Promise.resolve());
    const { view, onClose, press, pressByText } = setup(write);
    press("#edit");
    press("#close");
    pressByText("Discard");
    expect(onClose).toHaveBeenCalledOnce();
    expect(write).not.toHaveBeenCalled();
    expect(query(view.container, "#value").textContent).toBe("stored");
    view.unmount();
  });

  it("Save writes the draft and closes", async () => {
    const write = vi.fn(() => Promise.resolve());
    const { view, onClose, press, pressByText } = setup(write);
    press("#edit");
    press("#close");
    pressByText("Save");
    await settle();
    expect(write).toHaveBeenCalledExactlyOnceWith("changed");
    expect(onClose).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("keeps an edit made while Save is writing as the new draft", async () => {
    let finish: () => void = () => undefined;
    const write = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    const { view, press, pressByText } = setup(write);
    press("#edit");
    pressByText("Save");
    press("#edit-again");
    finish();
    await settle();
    expect(write).toHaveBeenCalledExactlyOnceWith("changed");
    expect(query(view.container, "#value").textContent).toBe("changed again");
    expect(query(view.container, "#dirty-pages").textContent).toBe("prompts");
    view.unmount();
  });

  it("stays open when Save fails, names the page, and keeps the draft with the reason", async () => {
    const { view, onClose, onSaveFailed, press, pressByText } = setup(() =>
      Promise.reject(new Error("The prompt file could not be written.")),
    );
    press("#edit");
    press("#close");
    pressByText("Save");
    await settle();
    expect(onClose).not.toHaveBeenCalled();
    expect(onSaveFailed).toHaveBeenCalledExactlyOnceWith("prompts");
    expect(query(view.container, "#value").textContent).toBe("changed");
    expect(query(view.container, "[role=alert]").textContent).toContain(
      "The prompt file could not be written.",
    );
    view.unmount();
  });
});
