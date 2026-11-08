// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";
import { click, fire, mount, query, queryOf } from "../../components/mountForTest";
import type { AgentRun, RunWorkStep } from "../../generated/bindings";
import { WorkLine } from "./WorkLine";

const runAppCommand = vi.hoisted(() => vi.fn());
vi.mock("../../app/appCommands", () => ({ runAppCommand }));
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
  it("keeps an open command and its focused summary when late commentary is inserted before it", () => {
    const command = { ...step("Command", "cargo test", "Exit status: 0"), id: "cmd" };
    evidence.steps = [command];
    const view = mount(h(WorkLine, { run }));
    try {
      const details = queryOf(view.container, ".agent-work-tool", HTMLDetailsElement);
      const row = details.closest("li");
      const summary = query(details, "summary");
      details.open = true;
      fire(details, "toggle");
      summary.focus();

      evidence.steps = [{ ...step("Commentary", "Agent message", "Checking the result."), id: "c" }, command];
      view.rerender(h(WorkLine, { run }));

      expect(view.container.querySelectorAll("li")[0]?.textContent).toBe("Checking the result.");
      expect(view.container.querySelectorAll("li")[1]).toBe(row);
      expect(queryOf(view.container, ".agent-work-tool", HTMLDetailsElement)).toBe(details);
      expect(details.open).toBe(true);
      expect(query(details, "summary")).toBe(summary);
      expect(document.activeElement).toBe(summary);
    } finally {
      view.unmount();
    }
  });

  it("uses the command as its disclosure and displays reported child status inline", () => {
    evidence.steps = [
      step("Commentary", "Agent message", "Checking the source."),
      step("Command", "cargo test", "Exit status: 0"),
      {
        ...step("ToolCall", "Spawn subagent", null),
        subagents: [{ thread_id: "child<1>", status: "Running" }],
      },
    ];
    const view = mount(h(WorkLine, { run }));
    expect(query(view.container, ".agent-work-tool > summary").textContent).toBe("Ran a command");
    expect(query(view.container, ".agent-work-tool pre").textContent).toBe("cargo test\n\nExit status: 0");
    expect(query(view.container, ".agent-work-subagent code").textContent).toBe("child<1>");
    expect(query(view.container, ".agent-work-subagent small").textContent).toBe("Last reported: running");
    expect(query(view.container, ".agent-work-text").textContent).toBe("Checking the source.");
    view.unmount();
  });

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
    expect(query(first, "pre").textContent).toBe("cat /long/path/to/requirements.md\n\nExit status: 0");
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

  it("turns into the failed state, opened on the reason in red text with Open settings under it", () => {
    evidence.steps = [];
    const failed = {
      ...run,
      status: "Failed",
      error: "Codex could not authenticate.",
      failure_kind: "ProviderSetup",
    } as AgentRun;
    const view = mount(h(WorkLine, { run: failed }));
    const line = query(view.container, ".agent-work-line[data-failed]");
    expect(queryOf(line, "details", HTMLDetailsElement).open).toBe(true);
    expect(query(line, "summary").textContent).toBe("Failed");
    // No status icon: the summary's only glyph is its disclosure chevron.
    expect(query(line, "summary").querySelectorAll("svg")).toHaveLength(1);
    const reason = query(line, "li.agent-work-failure");
    expect(query(reason, '[role="alert"]').textContent).toBe("Codex could not authenticate.");
    const buttons = [...reason.querySelectorAll("button")];
    expect(buttons.map((button) => button.textContent)).toEqual(["Open settings"]);
    buttons.forEach((button) => {
      click(button);
    });
    expect(runAppCommand).toHaveBeenCalledExactlyOnceWith("open_settings");
    expect(view.container.textContent).not.toContain("Loading work steps…");
    view.unmount();
  });

  it("offers Open settings only when the provider is not set up", () => {
    evidence.steps = [];
    const failed = {
      ...run,
      status: "Failed",
      error: "Codex ended the turn.",
      failure_kind: "Transient",
    } as AgentRun;
    const view = mount(h(WorkLine, { run: failed }));
    expect(query(view.container, "li.agent-work-failure").querySelectorAll("button")).toHaveLength(0);
    view.unmount();
  });
});
