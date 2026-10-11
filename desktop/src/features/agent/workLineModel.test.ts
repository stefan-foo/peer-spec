import { describe, expect, it } from "vitest";
import type { RunWorkStep, RunWorkStepKind } from "../../generated/bindings";
import { workLineModel } from "./workLineModel";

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
    expect(model.summary).toBe("Worked for 1m 12s · 4 reads · 2 commands · 1 edit");
    expect(model.active).toBe(false);
  });
  it("keeps absent capture, absent starts and unreported completion explicit", () => {
    expect(workLineModel("Completed", null, Date.parse(end)).summary).toContain("Steps unavailable");
    expect(
      workLineModel("Completed", [step("Search", { started_at: null })], Date.parse(end)).summary,
    ).toContain("duration unavailable");
    const model = workLineModel("Stopped", [step("FileEdit", { ended_at: null })], Date.parse(end));
    expect(model.summary).toContain("duration unavailable");
    expect(model.steps[0]?.completion).toBe("Completion not reported");
  });
  it("updates elapsed time while active without marking a step completed", () => {
    const model = workLineModel("Running", [step("Command", { ended_at: null })], Date.parse(start) + 5000);
    expect(model.summary).toBe("Working for 5s · 1 command");
    expect(model.steps[0]?.completion).toBe("In progress");
  });
  it("preserves reported reasoning and metadata without inventing missing detail", () => {
    const model = workLineModel(
      "Completed",
      [step("ReasoningSummary", { detail: "Provider summary" }), step("FileRead")],
      Date.parse(end),
    );
    expect(model.steps[0]?.detail).toBe("Provider summary");
    expect(model.steps[1]?.detail).toBeNull();
  });
});
