import { describe, expect, it } from "vitest";
import type { RunWorkStep, RunWorkStepKind } from "../../generated/bindings";
import { currentActivity, workLineModel } from "./workLineModel";

const start = "2026-10-11T10:00:00Z";
const end = "2026-10-11T10:01:12Z";
const step = (kind: RunWorkStepKind, overrides: Partial<RunWorkStep> = {}): RunWorkStep => ({
  kind,
  label: "Reported label",
  detail: null,
  started_at: start,
  ended_at: end,
  ...overrides,
});

describe("provider work line", () => {
  it("keeps commentary in order during a turn and distinguishes child state from tool completion", () => {
    const model = workLineModel(
      "Running",
      [
        step("Commentary", { detail: "I’ll check the source." }),
        step("Command"),
        step("ToolCall", {
          label: "Spawn subagent",
          subagents: [
            { thread_id: "child-1", status: "Running" },
            { thread_id: "child-2", status: null },
          ],
        }),
        step("Commentary", { detail: "Now checking the tests." }),
      ],
      Date.parse(end),
      "Current message",
    );
    expect(model.steps.map((entry) => entry.kind)).toEqual([
      "Commentary",
      "Command",
      "ToolCall",
      "Commentary",
    ]);
    expect(model.steps[2]?.subagents).toEqual([
      { threadId: "child-1", status: "Last reported: running" },
      { threadId: "child-2", status: "Status not reported" },
    ]);
    expect(model.steps[2]?.completion).toBeNull();
    expect(model.interim).toBe("Current message");
    const settled = workLineModel(
      "Completed",
      [step("ToolCall", { subagents: [{ thread_id: "child-1", status: "Running" }] })],
      Date.parse(end),
    );
    expect(settled.steps[0]?.subagents?.[0]?.status).toBe("Last reported: running");
  });

  it("shows what each subagent does now, then how it ended, with its own steps", () => {
    const child = (status: "Running" | "Errored", ended_at: string | null, steps: RunWorkStep[]) =>
      step("Subagent", {
        id: "child",
        label: "schema review",
        ended_at,
        subagents: [{ thread_id: "child", status, steps, omitted_steps: 2 }],
      });
    const command = step("Command", { id: "own", label: "rg version", ended_at: null });
    const wait = step("ToolCall", {
      label: "Wait for subagents",
      subagents: [{ thread_id: "child", status: "Running" }],
    });
    const now = (steps: RunWorkStep[]) =>
      workLineModel("Running", [child("Running", null, steps)], Date.parse(end)).steps[0]?.subagent?.now;
    const running = workLineModel("Running", [child("Running", null, [command]), wait], Date.parse(end));
    expect(running.steps[0]?.subagent).toMatchObject({
      state: "running",
      now: "Running rg version",
      startedAt: Date.parse(start),
      duration: null,
      omitted: 2,
    });
    expect(running.steps[0]?.subagent?.steps[0]?.id).toBe("child/own");
    expect(running.steps[1]?.subagents).toBeNull();
    expect(now([])).toBe("Starting");
    expect(now([step("FileRead", { label: "design.md" })])).toBe("Read design.md");
    expect(now([step("Commentary", { detail: "Two tasks **cover** it.\n\nMore." })])).toBe(
      "Two tasks cover it.",
    );

    const failed = workLineModel("Completed", [child("Errored", end, [])], 0).steps[0]?.subagent;
    expect(failed).toMatchObject({ state: "failed", now: "Failed", startedAt: null, duration: "1m 12s" });
    const unreported = workLineModel("Stopped", [child("Running", null, [])], 0).steps[0]?.subagent;
    expect(unreported).toMatchObject({ state: "ended", now: "Completion not reported", duration: null });
  });

  it("does not show the provider startup placeholder as an inline message", () => {
    expect(
      workLineModel("Running", [], Date.parse(start), "Preparing response and suggested changes…").interim,
    ).toBeNull();
  });

  it("counts only reported activity and uses its observed duration", () => {
    const model = workLineModel(
      "Completed",
      [
        step("ReasoningSummary"),
        ...Array.from({ length: 4 }, () => step("FileRead")),
        step("Command"),
        step("Command"),
        step("FileEdit"),
        step("Truncated"),
      ],
      Date.parse(end),
    );
    expect(model.summary).toBe("Worked for 1m 12s · 4 files · 2 commands · 1 edit");
    expect(model.active).toBe(false);
  });
  it("states what a settled run did not report and never reads it as a clean success", () => {
    const unreportedStart = workLineModel(
      "Completed",
      [step("Search", { started_at: null })],
      Date.parse(end),
    );
    expect(unreportedStart.summary).toBe("Worked · duration not reported · 1 search");
    const unfinished = workLineModel("Stopped", [step("FileEdit", { ended_at: null })], Date.parse(end));
    expect(unfinished.summary).toBe("Stopped · completion not reported · 1 edit");
    expect(unfinished.steps[0]?.completion).toBe("Completion not reported");
  });
  it("distinguishes an image request from a returned image in settled activity", () => {
    const picture = {
      digest: "stored-image",
      media_type: "image/png",
      bytes: 10,
      screen_path: "PeerSpec window",
      width: 10,
      height: 10,
    };
    const model = workLineModel(
      "Completed",
      [step("ViewedImage"), step("ViewedImage", { picture })],
      Date.parse(end),
    );
    expect(model.steps[0]).toMatchObject({ verb: "Requested an image", picture: null });
    expect(model.steps[1]).toMatchObject({ verb: "Image returned", picture });
  });
  it("shows nothing for a settled run without reported steps, and no placeholder for missing capture", () => {
    expect(workLineModel("Completed", null, Date.parse(end)).visible).toBe(false);
    expect(workLineModel("Completed", [], Date.parse(end)).visible).toBe(false);
    expect(workLineModel(null, null, Date.parse(end)).visible).toBe(false);
    expect(workLineModel("Completed", null, Date.parse(end)).summary).not.toContain("unavailable");
  });
  it("reads Working with the elapsed time when known, without placeholders, while active", () => {
    expect(workLineModel("Running", null, Date.parse(end))).toMatchObject({
      summary: "Working",
      visible: true,
      active: true,
    });
    const model = workLineModel("Running", [step("Command", { ended_at: null })], Date.parse(start) + 5000);
    expect(model.summary).toBe("Working · 0:05");
    expect(model.steps[0]).toMatchObject({ verb: "Running a command", live: true });
    expect(model.steps[0]?.completion).toBe("In progress");
  });
  it("preserves reported reasoning and metadata without inventing missing detail", () => {
    const model = workLineModel(
      "Completed",
      [step("ReasoningSummary", { detail: "Provider summary" }), step("FileRead")],
      Date.parse(end),
    );
    expect(model.steps[0]?.detail).toBe("Provider summary");
    expect(model.steps.map((step) => step.verb)).toEqual(["Thought", "Read"]);
    expect(model.steps.some((step) => step.live)).toBe(false);
    expect(model.steps[1]?.detail).toBeNull();
  });
  it("shows the reported command result once without repeating an identical invocation", () => {
    const model = workLineModel(
      "Completed",
      [
        step("Command", { label: "cargo test", detail: "cargo test\nExit status: 1" }),
        step("Command", { label: "a truncated…", detail: "a truncated command\nExit status: 0" }),
      ],
      Date.parse(end),
    );
    expect(model.steps[0]?.detail).toBe("Exit status: 1");
    expect(model.steps[1]?.detail).toBe("a truncated command\nExit status: 0");
  });
});

describe("failed state", () => {
  const reason = "Codex could not authenticate.";
  it("opens on the run's error, even without reported steps, and reads Failed", () => {
    expect(workLineModel("Failed", null, Date.parse(end), "", reason)).toMatchObject({
      summary: "Failed",
      failure: reason,
      open: true,
      visible: true,
      active: false,
    });
    const worked = workLineModel("Failed", [step("FileRead")], Date.parse(end), "", reason);
    expect(worked.summary).toBe("Failed for 1m 12s · 1 file");
    expect(worked.failure).toBe(reason);
  });
  it("is not entered for a stopped run, which is told by its status in a neutral line", () => {
    expect(workLineModel("Stopped", null, Date.parse(end), "", "Removed before it started.")).toMatchObject({
      failure: null,
      stopped: "Stopped",
      open: false,
      visible: true,
    });
    expect(workLineModel("Stopped", null, Date.parse(end))).toMatchObject({
      failure: null,
      stopped: "Stopped",
    });
    expect(
      workLineModel("Stopped", [step("FileEdit")], Date.parse(end), "", "Turn cancelled."),
    ).toMatchObject({
      summary: "Stopped after 1m 12s · 1 edit",
      stopped: "Stopped after 1m 12s",
      failure: null,
      open: true,
      visible: true,
    });
    expect(workLineModel("Completed", [step("FileEdit")], Date.parse(end)).stopped).toBeNull();
  });
  it("says Stopped alone under a second and keeps the partial answer a stopped turn streamed", () => {
    const quick = workLineModel(
      "Stopped",
      [step("FileRead", { ended_at: "2026-10-11T10:00:00.400Z" })],
      Date.parse(end),
      "Half an answer",
      null,
      "<p>Half an answer</p>",
    );
    expect(quick.stopped).toBe("Stopped");
    expect(quick.interim).toBe("Half an answer");
    expect(quick.interimHtml).toBe("<p>Half an answer</p>");
    // The core's in-progress placeholder is not the agent's text.
    const placeholder = workLineModel(
      "Stopped",
      null,
      Date.parse(end),
      "Preparing response and suggested changes…",
    );
    expect(placeholder.interim).toBeNull();
    expect(workLineModel("Completed", null, Date.parse(end), "Answer").interim).toBeNull();
  });
  it("is the state of a failed or interrupted run that ended with an error, worded by its status", () => {
    expect(workLineModel("Interrupted", null, Date.parse(end), "", reason)).toMatchObject({
      summary: "Interrupted",
      failure: reason,
      open: true,
    });
  });
  it("is not entered while the run works or for a run that ended without an error", () => {
    expect(workLineModel("Running", null, Date.parse(end), "", reason).failure).toBeNull();
    const stopped = workLineModel("Stopped", [step("FileEdit")], Date.parse(end));
    // A stopped run opens its work, so the person sees how far it got (SPEC-034 D5).
    expect(stopped).toMatchObject({ failure: null, open: true });
    expect(workLineModel("Failed", null, Date.parse(end)).visible).toBe(false);
  });
});

describe("interim message of a running turn", () => {
  it("is the newest row of the stream while the run is active, after every reported step", () => {
    const model = workLineModel(
      "Running",
      [step("Command", { ended_at: null })],
      Date.parse(start) + 5000,
      "I’ll inspect the repository instructions.",
    );
    expect(model.interim).toBe("I’ll inspect the repository instructions.");
    expect(model.steps[0]).toMatchObject({ verb: "Running a command", live: true });
  });
  it("is shown before the first step is reported, and never as blank text", () => {
    expect(workLineModel("Running", null, Date.parse(start), "Starting.").interim).toBe("Starting.");
    expect(workLineModel("Running", [], Date.parse(start), "  \n").interim).toBeNull();
    expect(workLineModel("Running", [], Date.parse(start)).interim).toBeNull();
  });
  it("is left to the transcript once the run settles", () => {
    expect(
      workLineModel("Completed", [step("Command")], Date.parse(end), "Final answer.").interim,
    ).toBeNull();
  });
});

describe("reasoning text", () => {
  it("is plain prose without Markdown markers, keeping lines and words (SCN-428)", () => {
    const [thought] = workLineModel(
      "Running",
      [
        step("ReasoningSummary", {
          detail:
            "**Checking the retry rules**\n\nThe `timeout` rule is *not* __applied__ to:\n- every _attempt_\n> note\n## Next\n**Unfinished",
        }),
      ],
      Date.parse(start),
    ).steps;
    expect(thought?.detail).toBe(
      "Checking the retry rules\n\nThe timeout rule is not applied to:\nevery attempt\nnote\nNext\nUnfinished",
    );
  });
});

describe("current activity", () => {
  it("names the latest reported step in the present tense, and nothing without one", () => {
    expect(currentActivity([step("FileRead", { label: "storage.rs" })])).toBe("reading storage.rs");
    expect(currentActivity([step("FileRead"), step("ReasoningSummary")])).toBe("thinking");
    expect(currentActivity([step("Truncated")])).toBeNull();
    expect(currentActivity([])).toBeNull();
    expect(currentActivity(null)).toBeNull();
  });
});
