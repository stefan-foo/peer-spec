// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { formatBytes } from "../../components";
import { click, fire, mount, query } from "../../components/mountForTest";
import type { AgentRun, AgentRunInput } from "../../generated/bindings";
import { agentRunInputEntry } from "../../ipc/agentRuns";
import { RunInput } from "./RunInput";
import { inputTokenLabel, tokenLabel } from "./turnInput";

const read = vi.hoisted(() => ({ input: null as AgentRunInput | null, failure: null as string | null }));
vi.mock("./useRunData", () => ({ useRunInput: () => read }));
vi.mock("../../ipc/agentRuns", () => ({ agentRunInputEntry: vi.fn() }));

const run = { run_id: "run", status: "Completed" } as AgentRun;
const input: AgentRunInput = {
  instructions: "Stable instructions.",
  prompt: "Add a rule.",
  entries: [
    { name: "peerspec_action", kind: "Application", bytes: 40, text: "From Anna to you." },
    { name: "peerspec_discussion", kind: "Untrusted", bytes: 2000, text: null },
  ],
  output_schema: "{}",
};

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

function open(details: Element): void {
  if (!(details instanceof HTMLDetailsElement)) throw new Error("Not a details element");
  details.open = true;
  fire(details, "toggle");
}

function part(container: HTMLElement, label: string): HTMLDetailsElement {
  const found = [...container.querySelectorAll<HTMLDetailsElement>("details.agent-input-part")].find(
    (details) => details.querySelector("summary")?.textContent.startsWith(label) === true,
  );
  if (found === undefined) throw new Error(`No part named ${label}`);
  return found;
}

beforeEach(() => {
  vi.resetAllMocks();
  read.input = input;
  read.failure = null;
});

describe("the instructions sent to a run's agent", () => {
  it("is folded, lists the entries by name and size, and reads no untrusted text until opened", async () => {
    vi.mocked(agentRunInputEntry).mockResolvedValue("Anna: please add a rule.");
    const view = mount(h(RunInput, { run }));
    const disclosure = query(view.container, ".agent-work-line > details");
    expect((disclosure as HTMLDetailsElement).open).toBe(false);
    expect(query(view.container, "summary").textContent).toContain(
      `Instructions sent${inputTokenLabel(input)}`,
    );
    expect(part(view.container, "Instructions").textContent).toContain(tokenLabel(20));
    // Every foldable part shows the disclosure chevron.
    for (const summary of view.container.querySelectorAll("details.agent-input-part > summary")) {
      expect(summary.querySelector(".agent-work-chevron")).not.toBeNull();
    }
    expect(part(view.container, "peerspec_action").querySelector("pre")?.textContent).toBe(
      "From Anna to you.",
    );
    const untrusted = part(view.container, "peerspec_discussion");
    expect(untrusted.querySelector("summary")?.textContent).toContain(formatBytes(2000));
    expect(agentRunInputEntry).not.toHaveBeenCalled();

    open(disclosure);
    open(untrusted);
    await settle();
    expect(agentRunInputEntry).toHaveBeenCalledExactlyOnceWith("run", "peerspec_discussion");
    expect(untrusted.querySelector("pre")?.textContent).toBe("Anna: please add a rule.");
    view.unmount();
  });

  it("reads an untrusted entry again after a failed read and says why it failed", async () => {
    vi.mocked(agentRunInputEntry)
      .mockRejectedValueOnce(new Error("The entry is gone."))
      .mockResolvedValue("text");
    const view = mount(h(RunInput, { run }));
    const untrusted = part(view.container, "peerspec_discussion");
    open(untrusted);
    await settle();
    expect(untrusted.textContent).toContain("The entry is gone.");
    open(untrusted);
    await settle();
    expect(agentRunInputEntry).toHaveBeenCalledTimes(2);
    expect(untrusted.querySelector("pre")?.textContent).toBe("text");
    view.unmount();
  });

  it("copies everything, reading the untrusted entries that were not opened", async () => {
    vi.mocked(agentRunInputEntry).mockResolvedValue("Anna: please add a rule.");
    const writeText = vi.fn<(text: string) => Promise<void>>().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    const view = mount(h(RunInput, { run }));
    const copy = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "Copy",
    );
    if (copy === undefined) throw new Error("Missing Copy");
    click(copy);
    await settle();
    expect(writeText).toHaveBeenCalledExactlyOnceWith(
      [
        "## Instructions\n\nStable instructions.",
        "## Prompt\n\nAdd a rule.",
        "## peerspec_action\n\nFrom Anna to you.",
        "## peerspec_discussion\n\nAnna: please add a rule.",
      ].join("\n\n"),
    );
    view.unmount();
  });

  it("shows nothing for a run without a record", () => {
    read.input = null;
    const view = mount(h(RunInput, { run }));
    expect(view.container.innerHTML).toBe("");
    view.unmount();
  });
});
