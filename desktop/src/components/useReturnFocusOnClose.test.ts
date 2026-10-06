// @vitest-environment happy-dom
import { act, createElement as h, useState } from "react";
import { describe, expect, it } from "vitest";

import { mount, pressKey, query } from "./mountForTest";
import { useReturnFocusOnClose } from "./useReturnFocusOnClose";

function Transient({ onClose, closeOnPurpose }: { onClose: () => void; closeOnPurpose: boolean }) {
  const markClosing = useReturnFocusOnClose();
  return h("input", {
    id: "transient",
    autoFocus: true,
    onKeyDown: (event: { key: string }) => {
      if (event.key !== "Escape") return;
      if (closeOnPurpose) markClosing();
      onClose();
    },
  });
}

function Host({ closeOnPurpose }: { closeOnPurpose: boolean }) {
  const [open, setOpen] = useState(false);
  return h(
    "div",
    null,
    h(
      "button",
      {
        id: "opener",
        onClick: () => {
          setOpen(true);
        },
      },
      "Open",
    ),
    h("button", { id: "other" }, "Other"),
    open
      ? h(Transient, {
          closeOnPurpose,
          onClose: () => {
            setOpen(false);
          },
        })
      : null,
  );
}

function openFromButton(closeOnPurpose: boolean) {
  const view = mount(h(Host, { closeOnPurpose }));
  const opener = query(view.container, "#opener");
  act(() => {
    opener.focus();
  });
  act(() => {
    opener.click();
  });
  expect(document.activeElement).toBe(query(view.container, "#transient"));
  return { view, opener };
}

describe("useReturnFocusOnClose", () => {
  it("gives focus back to what had it when the control is closed on purpose", () => {
    const { view, opener } = openFromButton(true);
    pressKey(query(view.container, "#transient"), "Escape");
    expect(view.container.querySelector("#transient")).toBeNull();
    expect(document.activeElement).toBe(opener);
    view.unmount();
  });

  it("leaves focus alone when the control goes away for another reason", () => {
    const { view, opener } = openFromButton(false);
    pressKey(query(view.container, "#transient"), "Escape");
    expect(view.container.querySelector("#transient")).toBeNull();
    expect(document.activeElement).not.toBe(opener);
    view.unmount();
  });
});
