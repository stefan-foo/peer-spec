// @vitest-environment happy-dom
import { createElement as h } from "react";
import { act } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { WorkbenchDataProvider } from "../../app/workbenchData";
import { type Mounted, mount } from "../../components/mountForTest";
import { cancelOperation } from "../../ipc/projects";
import { type RepositoryOperation, useRepositoryOperation } from "./useRepositoryOperation";

vi.mock("../../ipc/projects", () => ({
  cancelOperation: vi.fn(),
  newOperationId: () => "operation-1",
}));

describe("useRepositoryOperation cancel failure", () => {
  let latest: RepositoryOperation;
  let view: Mounted;

  function Probe() {
    latest = useRepositoryOperation();
    return null;
  }

  beforeEach(() => {
    view = mount(h(WorkbenchDataProvider, null, h(Probe)));
  });

  afterEach(() => {
    view.unmount();
    vi.mocked(cancelOperation).mockReset();
  });

  /** Starts a command that settles when the returned function is called. */
  function startCommand(): { settle: () => Promise<void> } {
    let release = () => {};
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    act(() => {
      void latest.run("Fetching branches…", () => gate);
    });
    return {
      settle: async () => {
        await act(async () => {
          release();
          await gate;
        });
      },
    };
  }

  it("is reported while the command runs and cleared by a later cancel that reaches the core", async () => {
    const command = startCommand();
    vi.mocked(cancelOperation).mockRejectedValueOnce(new Error("no connection"));
    await act(async () => {
      latest.cancel();
      await Promise.resolve();
    });
    expect(latest.cancelFailure).toContain("Git could not be stopped");
    expect(latest.running?.cancelling).toBe(false);

    vi.mocked(cancelOperation).mockResolvedValueOnce(null);
    await act(async () => {
      latest.cancel();
      await Promise.resolve();
    });
    expect(latest.cancelFailure).toBeNull();
    expect(latest.running?.cancelling).toBe(true);
    await command.settle();
  });

  it("requests cancellation when navigation removes the owner of a running command", async () => {
    vi.mocked(cancelOperation).mockResolvedValue(null);
    const command = startCommand();
    view.rerender(h("div"));
    expect(cancelOperation).toHaveBeenCalledExactlyOnceWith("operation-1");
    await command.settle();
  });

  it("does not outlive the command it was reported for", async () => {
    const command = startCommand();
    vi.mocked(cancelOperation).mockRejectedValueOnce(new Error("no connection"));
    await act(async () => {
      latest.cancel();
      await Promise.resolve();
    });
    expect(latest.cancelFailure).not.toBeNull();

    await command.settle();
    expect(latest.running).toBeNull();
    expect(latest.cancelFailure).toBeNull();
  });
});
