// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { click, mount, pressKey, queryOf } from "../components/mountForTest";
import type { ShutdownReport } from "../generated/bindings";
import { WindowFailureBoundary } from "./WindowFailureBoundary";

const prepareShutdown = vi.hoisted(() => vi.fn<() => Promise<ShutdownReport>>());
vi.mock("../ipc/shutdown", () => ({ prepareShutdown, releaseAndQuit: vi.fn(), stopAllAgents: vi.fn() }));
vi.mock("../ipc/appCommands", () => ({ listenAppCommands: () => Promise.resolve(() => undefined) }));

function Broken(): never {
  throw new TypeError("undefined is not an object");
}

beforeEach(() => {
  // React reports every caught render failure to the console.
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  prepareShutdown.mockReturnValue(new Promise(() => undefined));
});

afterEach(() => {
  vi.restoreAllMocks();
  prepareShutdown.mockReset();
});

it("names the failure and reloads the window instead of leaving it empty", () => {
  const reload = vi.spyOn(window.location, "reload").mockImplementation(() => undefined);
  const view = mount(h(WindowFailureBoundary, { main: true, children: h(Broken) }));
  expect(view.container.textContent).toContain("This window could not be shown");
  expect(view.container.textContent).toContain("undefined is not an object");
  click(queryOf(view.container, ".startup-actions button", HTMLButtonElement));
  expect(reload).toHaveBeenCalledOnce();
  view.unmount();
});

it("keeps the main window's Quit asking about work in flight", async () => {
  const view = mount(h(WindowFailureBoundary, { main: true, children: h(Broken) }));
  pressKey(view.container, "q", { ctrlKey: true });
  await act(() => Promise.resolve());
  expect(prepareShutdown).toHaveBeenCalledOnce();
  view.unmount();
});

it("leaves Quit to the main window when a discussion window fails", async () => {
  const view = mount(h(WindowFailureBoundary, { main: false, children: h(Broken) }));
  pressKey(view.container, "q", { ctrlKey: true });
  await act(() => Promise.resolve());
  expect(prepareShutdown).not.toHaveBeenCalled();
  view.unmount();
});
