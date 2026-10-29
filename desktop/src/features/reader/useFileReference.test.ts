// @vitest-environment happy-dom
import { act, createElement as h, useEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { mount, pressKey, query, type Mounted } from "../../components/mountForTest";
import type { DiscussionOwner, ReferenceTarget } from "../../generated/bindings";
import { useFileReference } from "./useFileReference";

const open = vi.hoisted(() => vi.fn());
vi.mock("../../ipc/references", () => ({ openReference: open }));

const owner: DiscussionOwner = { Project: { project_id: "project" } };
const outside: ReferenceTarget = {
  OutsideRepository: { path: "/other/repository/file.rs", line: 2, reveal_only: false },
};
let follow: (owner: DiscussionOwner, reference: string) => Promise<ReferenceTarget>;
function Harness() {
  const references = useFileReference();
  useEffect(() => {
    follow = references.openReference;
  }, [references.openReference]);
  return references.confirmation;
}

let view: Mounted;
beforeEach(() => {
  open.mockReset();
  view = mount(h(Harness));
});
afterEach(() => {
  view.unmount();
});
async function clickButton(label: string) {
  const button = [...view.container.querySelectorAll("button")].find((item) => item.textContent === label);
  if (button === undefined) throw new Error(`Missing button: ${label}`);
  await act(async () => {
    button.click();
    await Promise.resolve();
  });
}
async function clickCitation(target = outside) {
  open.mockResolvedValueOnce(target);
  await act(async () => {
    await follow(owner, "../file.rs#L2");
  });
}

describe("outside file references", () => {
  it("shows the checked path and opens only after the explicit native-app choice", async () => {
    await clickCitation();
    expect(view.container.textContent).toContain("/other/repository/file.rs");
    expect(open.mock.calls).toEqual([[owner, "../file.rs#L2"]]);
    open.mockResolvedValueOnce({ OpenInEditor: { path: "/other/repository/file.rs", line: 2 } });
    await clickButton("Open in native app");
    expect(open).toHaveBeenLastCalledWith(owner, "../file.rs#L2", "/other/repository/file.rs");
    expect(view.container.querySelector("dialog")).toBeNull();
    // A later click asks again: confirmation does not establish a persistent permission.
    await clickCitation();
    expect(view.container.querySelector("dialog")).not.toBeNull();
  });

  it("Cancel and Escape dismiss without making a launch request", async () => {
    await clickCitation();
    await clickButton("Cancel");
    expect(open).toHaveBeenCalledTimes(1);
    await clickCitation();
    pressKey(query(view.container, "dialog button"), "Escape");
    expect(view.container.querySelector("dialog")).toBeNull();
    expect(open).toHaveBeenCalledTimes(2);
  });

  it("keeps a failed confirmation visible and prevents duplicate clicks while opening", async () => {
    await clickCitation();
    let fail!: (error: Error) => void;
    open.mockImplementationOnce(
      () =>
        new Promise((_resolve, reject) => {
          fail = reject;
        }),
    );
    await clickButton("Open in native app");
    expect([...view.container.querySelectorAll("button")].every((button) => button.disabled)).toBe(true);
    pressKey(query(view.container, "dialog button"), "Escape");
    expect(view.container.querySelector("dialog")).not.toBeNull();
    await act(async () => {
      fail(new Error("Referenced file not found."));
      await Promise.resolve();
    });
    expect(view.container.textContent).toContain("Referenced file not found.");
    await clickButton("Cancel");
  });

  it("offers only reveal for a launcher and leaves in-repository targets unchanged", async () => {
    await clickCitation({ OutsideRepository: { path: "/other/launch.command", line: 1, reveal_only: true } });
    expect(view.container.textContent).not.toContain("Open in native app");
    expect(view.container.textContent).toContain("Reveal in");
    await clickButton("Cancel");
    const target: ReferenceTarget = { OpenInEditor: { path: "/repo/file.rs", line: 2 } };
    open.mockResolvedValueOnce(target);
    await act(async () => {
      expect(await follow(owner, "file.rs#L2")).toEqual(target);
    });
    expect(view.container.querySelector("dialog")).toBeNull();
  });
});
