// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";
import { fire, mount, query } from "../../components/mountForTest";
import type { AgentRun, RunWorkStep } from "../../generated/bindings";
import { WorkLine } from "./WorkLine";

const evidence = vi.hoisted(() => ({ steps: [] as RunWorkStep[], failure: null, loaded: true }));
vi.mock("./useRunWork", () => ({ useRunWork: () => (evidence.loaded ? evidence : null) }));

const run = { run_id: "run", status: "Running" } as AgentRun;
const step = (kind: RunWorkStep["kind"], label: string, detail: string | null): RunWorkStep => ({
  kind,
  label,
  detail,
  started_at: "2026-10-13T12:00:00Z",
  ended_at: "2026-10-13T12:00:01Z",
});

describe("work evidence disclosure", () => {
  it("interleaves reasoning with commands and keeps each response folded until chosen", () => {
    evidence.steps = [
      step("ReasoningSummary", "Reasoning summary", "I’ll inspect the requirements."),
      step("Command", "cat /long/path/to/requirements.md", "Exit status: 0"),
      step("ReasoningSummary", "Reasoning summary", "The requirements confirm the next step."),
      step("Command", "rg invariant", "Exit status: 1"),
    ];
    const view = mount(h(WorkLine, { run }));
    const rows = view.container.querySelectorAll("li");
    expect(rows).toHaveLength(4);
    expect(rows[0]?.textContent).toBe("I’ll inspect the requirements.");
    expect(rows[2]?.textContent).toBe("The requirements confirm the next step.");
    const responses = view.container.querySelectorAll<HTMLDetailsElement>(".agent-work-response");
    expect(responses).toHaveLength(2);
    expect([...responses].map((response) => response.open)).toEqual([false, false]);
    const first = responses[0];
    if (first === undefined) throw new Error("Missing first command response");
    first.open = true;
    fire(first, "toggle");
    expect(first.open).toBe(true);
    expect(responses[1]?.open).toBe(false);
    expect(query(first, "pre").textContent).toBe("Exit status: 0");
    view.unmount();
  });

  it("shows the interim message below the steps while the turn runs, folded or not, and before they are read", () => {
    evidence.steps = [step("Command", "rg invariant", "Exit status: 0")];
    const interim = { ...run, provisional_text: "I’ll inspect the repository." };
    const view = mount(h(WorkLine, { run: interim }));
    expect(view.container.querySelectorAll("li")).toHaveLength(1);
    const text = query(view.container, ".agent-work-interim");
    expect(text.textContent).toBe("I’ll inspect the repository.");
    expect(text.closest("details")).toBeNull();
    expect(view.container.querySelector(".agent-run-provisional")).toBeNull();
    view.unmount();

    evidence.loaded = false;
    const loading = mount(h(WorkLine, { run: interim }));
    expect(loading.container.textContent).toContain("Loading work steps…");
    expect(query(loading.container, ".agent-work-interim").textContent).toBe("I’ll inspect the repository.");
    loading.unmount();
    evidence.loaded = true;
  });
});
