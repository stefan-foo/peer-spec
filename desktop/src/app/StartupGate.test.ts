// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mount, pressKey } from "../components/mountForTest";
import type { HostState } from "../ipc/appInfo";
import { StartupGate } from "./StartupGate";

const host = vi.hoisted(() => ({ load: vi.fn<() => Promise<HostState>>() }));
const releaseAndQuit = vi.hoisted(() => vi.fn<() => Promise<null>>());
vi.mock("../ipc/appInfo", () => ({ loadHostState: host.load }));
vi.mock("../ipc/shutdown", () => ({ releaseAndQuit }));
vi.mock("../ipc/appCommands", () => ({ listenAppCommands: () => Promise.resolve(() => undefined) }));

const refused: HostState = {
  kind: "failed",
  failure: {
    code: "store_refused",
    message: "Local data unavailable",
    store_refusal: { InUse: { path: "C:\\data", holder: null } },
  },
};

/** Mounts the gate with `state` as the host's answer (never settling for `loading`). */
async function mountGate(state: HostState) {
  host.load.mockReturnValue(state.kind === "loading" ? new Promise(() => undefined) : Promise.resolve(state));
  const view = mount(h(StartupGate, { children: () => h("main", { className: "application" }) }));
  await act(() => Promise.resolve());
  return view;
}

afterEach(() => {
  releaseAndQuit.mockReset();
});

describe("Quit before the application is shown", () => {
  it("releases and quits on Ctrl+Q while the window loads, once per request", async () => {
    releaseAndQuit.mockReturnValue(new Promise(() => undefined));
    const view = await mountGate({ kind: "loading" });
    expect(view.container.querySelector(".startup-loading")).not.toBeNull();
    pressKey(view.container, "q", { ctrlKey: true });
    pressKey(view.container, "q", { ctrlKey: true });
    expect(releaseAndQuit).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("releases and quits on Ctrl+Q from the store refusal screen", async () => {
    releaseAndQuit.mockReturnValue(new Promise(() => undefined));
    const view = await mountGate(refused);
    expect(view.container.querySelector(".startup")).not.toBeNull();
    pressKey(view.container, "q", { ctrlKey: true });
    expect(releaseAndQuit).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("shows a release failure and lets Quit be asked again", async () => {
    releaseAndQuit.mockRejectedValueOnce(new Error("Agent turns are still stopping."));
    const view = await mountGate({ kind: "loading" });
    pressKey(view.container, "q", { ctrlKey: true });
    await act(() => Promise.resolve());
    expect(view.container.textContent).toContain("could not finish closing its data folder");
    releaseAndQuit.mockReturnValue(new Promise(() => undefined));
    pressKey(view.container, "q", { ctrlKey: true });
    expect(releaseAndQuit).toHaveBeenCalledTimes(2);
    view.unmount();
  });

  it("leaves Quit to the application's own flow once the application is shown", async () => {
    const view = await mountGate({ kind: "no_host" });
    expect(view.container.querySelector("main.application")).not.toBeNull();
    pressKey(view.container, "q", { ctrlKey: true });
    expect(releaseAndQuit).not.toHaveBeenCalled();
    view.unmount();
  });
});
