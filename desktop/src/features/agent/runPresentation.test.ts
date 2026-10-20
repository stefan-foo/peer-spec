import { describe, expect, it } from "vitest";

import type { AgentApprovalRequest, AgentQuestionRequest, AgentRunStatus } from "../../generated/bindings";
import {
  approvalTitle,
  deliveryLabel,
  enforcementLabel,
  isActiveStatus,
  questionTitle,
  statusLabel,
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
    expect(everyStatus.map((status) => statusLabel(status))).toEqual([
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

  it("says an approval is waiting for approval, not an answer", () => {
    const approval: AgentApprovalRequest = {
      kind: "Command",
      command: "glab mr view 7",
      tool: null,
      input: null,
      cwd: null,
      paths: [],
      network_host: null,
      reason: null,
    };
    const request: AgentQuestionRequest = { request_id: "q", questions: [], approval };
    expect(statusLabel("WaitingForAnswers", request)).toBe("Waiting for your approval");
    expect(statusLabel("WaitingForAnswers", { ...request, approval: null })).toBe("Waiting for your answer");
    expect(approvalTitle(approval)).toBe("Allow this command?");
    expect(approvalTitle({ ...approval, kind: "ProviderTool", tool: "WebFetch" })).toBe("Allow WebFetch?");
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

describe("answers", () => {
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

describe("enforcement labels", () => {
  it("names the core's labels without ranking them", () => {
    expect(enforcementLabel("OsEnforced")).toBe("OS-enforced");
    expect(enforcementLabel("NotSandboxed")).toBe("Not sandboxed");
    expect(enforcementLabel("ProviderEnforced")).toBe("Provider-enforced");
  });
});
