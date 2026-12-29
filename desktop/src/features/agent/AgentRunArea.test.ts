// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Mounted, click, mount, query } from "../../components/mountForTest";
import type { AgentQuestionDraft, AgentRun, AgentRunStatus } from "../../generated/bindings";
import {
  answerAgentQuestions,
  listAgentQuestionDrafts,
  readAgentQuestionDraft,
  saveAgentQuestionDraft,
} from "../../ipc/agentRuns";
import type { ComposerSession, ComposerSnapshot } from "../composer/composerSession";
import { AgentRunArea } from "./AgentRunArea";
import { QuestionSessionsProvider } from "./QuestionSessions";

vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: () => ({ ready: true }) }));
vi.mock("../../ipc/agentRuns", () => ({
  answerAgentQuestions: vi.fn(),
  listAgentQuestionDrafts: vi.fn(),
  readAgentQuestionDraft: vi.fn(),
  saveAgentQuestionDraft: vi.fn(),
}));
vi.mock("./AppViewApproval", () => ({ AppViewApprovals: () => null }));

let stored: AgentQuestionDraft;
let view: Mounted | undefined;
const stopRun = vi.fn();
const session = { stopRun } as unknown as ComposerSession;
const snapshot = {
  state: null,
  continuing: false,
  stopFailure: null,
  runFailureActionFailure: null,
  compactionOperation: null,
  stoppingRunId: null,
} as ComposerSnapshot;

function area(
  status: AgentRunStatus,
  capacityRetry: AgentRun["capacity_retry"] = null,
  workspace: Pick<AgentRun, "excluded_files" | "discarded_files" | "workspace_notes"> = {},
) {
  const run = {
    run_id: "run",
    status,
    error: null,
    capacity_retry: capacityRetry,
    question_request: stored.is_live ? stored.request : null,
    provisional_text: "",
    ...workspace,
  } as AgentRun;
  return h(QuestionSessionsProvider, null, h(AgentRunArea, { session, snapshot, run, readFailure: null }));
}

async function settle() {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  vi.resetAllMocks();
  stored = {
    run_id: "run",
    request: {
      request_id: "async:question",
      is_blocking: false,
      is_async_message: true,
      questions: [
        {
          id: "scope",
          header: "Scope",
          question: "Which scope?",
          options: [{ label: "Narrow", description: "One file" }],
          is_secret: false,
          is_other: true,
        },
      ],
    },
    revision: 0,
    answers: [],
    submitted: false,
    is_live: true,
    delivery: null,
    answer_message_id: null,
  };
  vi.mocked(listAgentQuestionDrafts).mockImplementation(() => Promise.resolve([stored]));
  vi.mocked(readAgentQuestionDraft).mockImplementation(() => Promise.resolve(stored));
  vi.mocked(saveAgentQuestionDraft).mockImplementation((_run, _request, revision, answers) => {
    stored = { ...stored, revision: revision + 1, answers };
    return Promise.resolve(stored);
  });
  vi.mocked(answerAgentQuestions).mockImplementation(() => {
    stored = { ...stored, submitted: true, delivery: "Posted", answer_message_id: "answer" };
    return Promise.resolve(null);
  });
});

afterEach(() => {
  view?.unmount();
  view = undefined;
});

it("omits excluded and discarded files from a completed run while keeping workspace warnings", async () => {
  stored = { ...stored, is_live: false };
  vi.mocked(listAgentQuestionDrafts).mockResolvedValue([]);
  view = mount(
    area("Completed", null, {
      excluded_files: [{ relative_path: "sitemap.xml", reason: "NotText" }],
      discarded_files: ["scratch.md"],
      workspace_notes: [
        { kind: "Recreated" },
        { kind: "NotReapplied", proposal_id: "p1", blocking: ["design.md"], skipped: ["tasks.md"] },
      ],
    }),
  );
  await settle();

  const text = view.container.textContent;
  expect(text).not.toContain("Not included in the suggestion");
  expect(text).not.toContain("sitemap.xml");
  expect(text).not.toContain("scratch.md");
  expect(text).toContain("The agent’s copy was missing and was made again");
  expect(text).toContain("Not carried over: design.md changed in the specification");
  expect(text).toContain("Not carried over because another file could not be: tasks.md");
});

describe("retained questions above the composer", () => {
  it("keeps an immutable posted answer actionable when continuation admission failed", async () => {
    stored = {
      ...stored,
      is_live: false,
      submitted: true,
      delivery: "Posted",
      continuation_pending: true,
      answers: [{ question_id: "scope", answers: ["Narrow"] }],
      answer_message_id: "answer",
    };
    vi.mocked(answerAgentQuestions).mockImplementation(() => {
      stored = { ...stored, continuation_pending: false };
      return Promise.resolve(null);
    });
    vi.mocked(answerAgentQuestions).mockRejectedValueOnce(new Error("Provider disabled"));
    view = mount(area("Completed"));
    await settle();
    const retry = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "Retry continuation",
    );
    expect(retry?.disabled).toBe(false);
    expect(query(view.container, ".agent-question-option").hasAttribute("disabled")).toBe(true);
    await act(async () => {
      retry?.click();
      await Promise.resolve();
    });
    expect(view.container.textContent).toContain("Provider disabled");
    expect(view.container.textContent).not.toContain("Retry save");
    expect(retry?.disabled).toBe(false);
    await act(async () => {
      retry?.click();
      await Promise.resolve();
    });
    expect(answerAgentQuestions).toHaveBeenCalledTimes(2);
    expect(answerAgentQuestions).toHaveBeenLastCalledWith("run", "async:question", 0);
    expect(saveAgentQuestionDraft).not.toHaveBeenCalled();
    expect(view.container.querySelector(".agent-question")).toBeNull();
  });

  it("shows the capacity countdown while the run is active and removes it after retry begins", async () => {
    vi.mocked(listAgentQuestionDrafts).mockResolvedValue([]);
    view = mount(area("Running", { message: "Model is at capacity", remaining_seconds: 10 }));
    await settle();
    expect(view.container.textContent).toContain("Model is at capacity");
    expect(view.container.textContent).toContain("Retrying in 10s");
    expect(view.container.textContent).toContain("Retry now");
    view.rerender(area("Running"));
    expect(view.container.textContent).not.toContain("Retrying in");
    expect(view.container.textContent).not.toContain("Retry now");
  });

  it("leaves out the waiting status line while a question form says what the run waits for", async () => {
    view = mount(area("WaitingForAnswers"));
    await settle();
    expect(view.container.textContent).toContain("Which scope?");
    expect(view.container.querySelector(".agent-run-status")).toBeNull();
  });

  it("stops the run that asks, whichever agent the message goes to", async () => {
    stored.request.is_blocking = true;
    view = mount(area("WaitingForAnswers"));
    await settle();
    click(query(view.container, 'button[title="Stop the active agent turn"]'));
    expect(stopRun).toHaveBeenCalledExactlyOnceWith("run");
  });

  it.each<AgentRunStatus>(["Completed", "Failed", "Stopped", "Interrupted"])(
    "keeps typed answers available when the run becomes %s, then hides the submitted form",
    async (status) => {
      view = mount(area("Running"));
      await settle();
      click(query(view.container, ".agent-question-option"));
      stored = { ...stored, is_live: false };
      view.rerender(area(status));
      await settle();

      expect(view.container.textContent).toContain("Which scope?");
      expect(query(view.container, ".agent-question-option").getAttribute("aria-pressed")).toBe("true");
      const post = [...view.container.querySelectorAll("button")].find(
        (button) => button.textContent === "Send answers",
      );
      expect(post?.disabled).toBe(false);
      expect(view.container.textContent).not.toContain("Stop");
      expect(answerAgentQuestions).not.toHaveBeenCalled();
      await act(async () => {
        post?.click();
        await Promise.resolve();
      });

      expect(stored.answers).toEqual([{ question_id: "scope", answers: ["Narrow"] }]);
      expect(answerAgentQuestions).toHaveBeenCalledExactlyOnceWith("run", "async:question", 1);
      expect(view.container.querySelector(".agent-question")).toBeNull();
      expect(stopRun).not.toHaveBeenCalled();
    },
  );

  it("loads an unanswered question when reopening a completed run and permits answering it", async () => {
    stored = { ...stored, is_live: false };
    view = mount(area("Completed"));
    await settle();

    expect(view.container.textContent).toContain("Which scope?");
    expect(query(view.container, ".agent-question-option").hasAttribute("disabled")).toBe(false);
    expect(answerAgentQuestions).not.toHaveBeenCalled();
  });

  it("keeps expired RPC questions hidden", async () => {
    stored = {
      ...stored,
      is_live: false,
      request: { ...stored.request, is_async_message: false, is_blocking: true },
    };
    view = mount(area("Completed"));
    await settle();

    expect(view.container.querySelector(".agent-question")).toBeNull();
  });
});
