// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { fire, mount, pressKey, queryOf } from "../../components/mountForTest";
import type { Draft } from "../../generated/bindings";
import { ComposerSession } from "./composerSession";
import { SkillInput } from "./SkillInput";

const draft: Draft = {
  composer_preferences: { to: { kind: "chat" }, model: null },
  scope: "Global",
  visibility: "Everyone",
  id: "d1",
  specification_id: "s1",
  project_id: null,
  conversation_id: null,
  revision: 1,
  title: "",
  body: "",
};

/** A session that never reaches a host: the text input only edits it. */
function offlineSession(): ComposerSession {
  const never = () => Promise.reject(new Error("no host in this test"));
  return new ComposerSession(
    draft,
    {
      api: {
        submitAndAct: never,
        submissionReceipt: never,
        queueFollowUp: never,
        editFollowUp: never,
        saveDraft: never,
        readDraft: never,
        saveComposerPreferences: never,
        setDraftVisibility: never,
        composerStateForDraft: never,
        conversationSnapshot: never,
        latestHumanMessage: never,
        beginAgentAction: never,
        findAgentRun: never,
        agentAction: never,
        dismissRunFailure: never,
        resetAgentContext: never,
        stopAgent: never,
        locateSkillMentions: never,
        locatePeerTokens: never,
        locateReferences: never,
        validateSkillMentions: never,
        refinePrompt: never,
        cancelOperation: never,
      },
      newId: () => "id",
      later: () => () => undefined,
    },
    { Specification: { specification_id: "s1" } },
  );
}

function mountInput(send: () => void, submitsOnReturn = true, readOnly = false) {
  return mount(
    h(SkillInput, {
      editor: offlineSession(),
      projection: { text: "hello", mentions: [] },
      disabled: false,
      readOnly,
      label: "Comment",
      placeholder: "Add a comment",
      catalog: () => Promise.reject(new Error("no host in this test")),
      focusRequest: 0,
      submitsOnReturn,
      onSend: send,
      onFailure: () => undefined,
    }),
  );
}

describe("SkillInput", () => {
  it("sends on Enter and adds a line on Shift+Enter", () => {
    const send = vi.fn();
    const view = mountInput(send);
    const field = queryOf(view.container, "textarea", HTMLTextAreaElement);
    expect(pressKey(field, "Enter", { shiftKey: true }).defaultPrevented).toBe(false);
    expect(send).not.toHaveBeenCalled();
    expect(pressKey(field, "Enter").defaultPrevented).toBe(true);
    expect(send).toHaveBeenCalledTimes(1);
    view.unmount();
  });

  it("adds a line on Enter when it does not submit, as the refiner's instructions do", () => {
    const send = vi.fn();
    const view = mountInput(send, false);
    const field = queryOf(view.container, "textarea", HTMLTextAreaElement);
    expect(pressKey(field, "Enter").defaultPrevented).toBe(false);
    expect(send).not.toHaveBeenCalled();
    view.unmount();
  });

  it("does not send while an input method is composing, however it reports it", () => {
    const send = vi.fn();
    const view = mountInput(send);
    const field = queryOf(view.container, "textarea", HTMLTextAreaElement);
    // Chromium marks the confirming Enter as composing.
    pressKey(field, "Enter", { isComposing: true });
    pressKey(field, "Enter", { keyCode: 229 });
    // Between compositionstart and compositionend every Enter belongs to the composition.
    fire(field, "compositionstart");
    pressKey(field, "Enter");
    expect(send).not.toHaveBeenCalled();
    fire(field, "compositionend");
    view.unmount();
  });

  it("stays focusable while the message is sent, so focus is not lost with Send", () => {
    const view = mountInput(vi.fn(), true, true);
    const field = queryOf(view.container, "textarea", HTMLTextAreaElement);
    expect(field.readOnly).toBe(true);
    expect(field.disabled).toBe(false);
    view.unmount();
  });

  it("leaves Escape to the composition, so it cannot close the pane or card around the composer", () => {
    const view = mountInput(vi.fn());
    const field = queryOf(view.container, "textarea", HTMLTextAreaElement);
    fire(field, "compositionstart");
    expect(pressKey(field, "Escape").defaultPrevented).toBe(true);
    fire(field, "compositionend");
    view.unmount();
  });
});
