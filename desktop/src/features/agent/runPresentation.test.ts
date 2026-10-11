import { describe, expect, it } from "vitest";

import type { AgentQuestionRequest, AgentRunStatus, ProposalSummary } from "../../generated/bindings";
import {
  deliveryLabel,
  enforcementLabel,
  isActiveStatus,
  questionTitle,
  showsRunLine,
  statusLabel,
  steeringLabel,
  suggestedNothing,
} from "./runPresentation";

const everyStatus: readonly AgentRunStatus[] = [
  "Preparing",
  "Running",
  "WaitingForAnswers",
  "Completed",
  "Stopped",
  "Failed",
  "Interrupted",
  "Queued",
  "Applying",
];

describe("run status", () => {
  it("names every core state as the native app does", () => {
    expect(everyStatus.map(statusLabel)).toEqual([
      "Preparing the agent",
      "The agent is working",
      "Waiting for your answer",
      "Completed",
      "Stopped",
      "Failed",
      "Interrupted",
      "Queued",
      "Applying changes",
    ]);
  });

  it("treats exactly the states with a provider turn in progress as active", () => {
    const active = everyStatus.filter(isActiveStatus);
    expect(active).toEqual(["Preparing", "Running", "WaitingForAnswers", "Applying"]);
  });

  it("never mistakes a queued or finished run for a working one", () => {
    expect(isActiveStatus("Queued")).toBe(false);
    expect(isActiveStatus("Completed")).toBe(false);
  });
});

describe("steering and answers", () => {
  it("does not call queued or sent steering delivered, and tells uncertainty to check first", () => {
    expect(steeringLabel("Queued")).toBe("Queued");
    expect(steeringLabel("Sending")).toBe("Sending");
    expect(steeringLabel("Delivered")).toBe("Delivered to the agent");
    expect(steeringLabel("Uncertain")).toContain("check before another action");
  });

  it("says where a question's answers went", () => {
    expect(deliveryLabel(null)).toBeNull();
    expect(deliveryLabel("Posted")).toContain("Answers posted");
    expect(deliveryLabel("Uncertain")).toContain("answers retained");
  });

  it("titles a question by what answering does, with the core's defaults for older requests", () => {
    const request = (flags: Partial<AgentQuestionRequest>): AgentQuestionRequest => ({
      request_id: "q",
      questions: [],
      ...flags,
    });
    expect(questionTitle(request({ is_blocking: true }), true)).toBe("The agent is waiting for your answer");
    expect(questionTitle(request({}), true)).toBe("The agent is waiting for your answer");
    expect(questionTitle(request({ is_blocking: false, is_async_message: true }), true)).toBe(
      "Answer when ready · agent is continuing",
    );
    expect(questionTitle(request({ is_blocking: false }), true)).toBe("Answer requested");
    expect(questionTitle(request({ is_blocking: true }), false)).toBe("Retained question");
  });
});

describe("what a completed run produced", () => {
  const proposal = { proposal_id: "p" } as ProposalSummary;

  it("reports no suggestion only for a completed Request edit without one", () => {
    expect(suggestedNothing("RequestEdit", "Completed", null)).toBe(true);
    expect(suggestedNothing("RequestEdit", "Completed", proposal)).toBe(false);
    expect(suggestedNothing("RequestEdit", "Failed", null)).toBe(false);
    expect(suggestedNothing("Answer", "Completed", null)).toBe(false);
  });
});

describe("enforcement labels", () => {
  it("names the core's labels without ranking them", () => {
    expect(enforcementLabel("OsEnforced")).toBe("OS-enforced");
    expect(enforcementLabel("NotSandboxed")).toBe("Not sandboxed");
    expect(enforcementLabel("ProviderEnforced")).toBe("Provider-enforced");
  });
});

describe("showsRunLine", () => {
  it("leaves a completed or working run to the work line until containment is recorded", () => {
    expect(showsRunLine("Completed", false)).toBe(false);
    expect(showsRunLine("Running", false)).toBe(false);
    expect(showsRunLine("Completed", true)).toBe(true);
  });

  it("always states a run that waits, failed, stopped or was interrupted", () => {
    for (const status of ["Preparing", "WaitingForAnswers", "Failed", "Stopped", "Interrupted"] as const) {
      expect(showsRunLine(status, false)).toBe(true);
    }
  });
});
