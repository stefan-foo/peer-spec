// @vitest-environment happy-dom
import { act, createElement as h, useSyncExternalStore } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, fire, mount, pressKey, queryOf } from "../../components/mountForTest";
import type { Draft } from "../../generated/bindings";
import { sourceOf } from "./mentionProjection";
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
  attachments: [],
  excerpt_replies: [],
  side_chat_parent: null,
};

/** A session that never reaches a host: the text input only edits it. */
function offlineSession(): ComposerSession {
  const never = () => Promise.reject(new Error("no host in this test"));
  return new ComposerSession(
    draft,
    {
      api: {
        submitAndAct: never,
        submitDesignScreen: never,
        submissionReceipt: never,
        queueFollowUp: never,
        editFollowUp: never,
        takeBackQueuedEdit: never,
        saveDraft: never,
        addDraftAttachment: never,
        removeDraftAttachment: never,
        addDraftExcerptReply: never,
        updateDraftExcerptReplyNote: never,
        removeDraftExcerptReply: never,
        readDraft: never,
        saveComposerPreferences: never,
        setDraftVisibility: never,
        composerStateForDraft: never,
        conversationSnapshot: never,
        latestHumanMessage: never,
        beginAgentAction: never,
        retryFailedRun: never,
        dismissRunFailure: never,
        resetAgentContext: never,
        compactAgentContext: never,
        stopAgent: never,
        locateSkillMentions: never,
        locateExtensionCommands: never,
        locatePeerTokens: never,
        locateReferences: never,
        prepareSkillMentions: never,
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
  it("inserts an extension command as highlighted text with its canonical source", () => {
    const session = offlineSession();
    session.setProjection({ text: "/ev", mentions: [] });
    const command = {
      plugin_id: "event-demo",
      plugin_name: "Event demo viewer",
      name: "design",
      label: "/event-demo:design",
      description: "Design a sample view",
      source: "[/event-demo:design](peer-command:event-demo/design)",
    };
    const sources = [
      { trigger: "/" as const, items: () => [{ kind: "extensionCommand" as const, command }] },
    ];
    function Input() {
      const snapshot = useSyncExternalStore(session.subscribe, session.getSnapshot);
      return h(SkillInput, {
        editor: session,
        projection: snapshot.projection,
        disabled: false,
        label: "Message",
        placeholder: "Message",
        catalog: () => Promise.resolve({ skills: [], diagnostics: [] }),
        sources,
        focusRequest: 0,
        onSend: vi.fn(),
        onFailure: vi.fn(),
      });
    }
    const view = mount(h(Input));
    const field = queryOf(view.container, "textarea", HTMLTextAreaElement);
    vi.spyOn(field, "getBoundingClientRect").mockReturnValue(new DOMRect(20, 300, 360, 80));
    act(() => {
      field.focus();
      field.setSelectionRange(3, 3);
      document.dispatchEvent(new Event("selectionchange"));
    });
    expect(document.body.textContent).toContain("Event demo viewer");
    pressKey(field, "Enter");
    expect(field.value).toBe("/event-demo:design ");
    expect(view.container.querySelector("mark")?.textContent).toBe(command.label);
    expect(sourceOf(session.getProjection())).toBe(`${command.source} `);
    view.unmount();
  });

  function suggestedInput({
    text = "",
    suggestedPrompt = "Yes, make this change",
    readOnly = false,
    disabled = false,
    focusRequest = 0,
  }: {
    text?: string;
    suggestedPrompt?: string | null;
    readOnly?: boolean;
    disabled?: boolean;
    focusRequest?: number;
  } = {}) {
    const session = offlineSession();
    session.setProjection({ text, mentions: [] });
    const send = vi.fn();
    function Input() {
      const snapshot = useSyncExternalStore(session.subscribe, session.getSnapshot);
      return h(SkillInput, {
        editor: session,
        projection: snapshot.projection,
        disabled,
        readOnly,
        label: "Message",
        placeholder: "Message your agent",
        suggestedPrompt,
        catalog: () => Promise.reject(new Error("no host in this test")),
        focusRequest,
        onSend: send,
        onFailure: () => undefined,
      });
    }
    const view = mount(h(Input));
    return { view, session, send, field: queryOf(view.container, "textarea", HTMLTextAreaElement) };
  }

  it("places typing after a prefilled design command when the composer first takes focus", () => {
    const prefix = '/design Add a screen to the canvas "app.canvas". ';
    const { view, field } = suggestedInput({ text: prefix, focusRequest: 1 });
    expect(document.activeElement).toBe(field);
    field.setRangeText("A confirmation screen");
    expect(field.value).toBe(`${prefix}A confirmation screen`);
    view.unmount();
  });

  it("offers a reply as a placeholder and accepts it as an editable draft with Tab, without sending", () => {
    const { view, session, send, field } = suggestedInput();
    field.focus();
    expect(field.placeholder).toBe("Yes, make this change");
    expect(field.value).toBe("");
    expect(session.getProjection().text).toBe("");
    expect(pressKey(field, "Tab").defaultPrevented).toBe(true);
    expect(field.value).toBe("Yes, make this change");
    expect(field.selectionStart).toBe(field.value.length);
    expect(document.activeElement).toBe(field);
    expect(send).not.toHaveBeenCalled();
    act(() => {
      session.setProjection({ text: `${field.value}, with tests`, mentions: [] });
    });
    expect(field.value).toBe("Yes, make this change, with tests");
    pressKey(field, "Enter");
    expect(send).toHaveBeenCalledOnce();
    view.unmount();
  });

  it.each([
    { shiftKey: true },
    { altKey: true },
    { ctrlKey: true },
    { metaKey: true },
    { isComposing: true },
    { keyCode: 229 },
  ])("does not accept a suggested prompt with modified or composing Tab: %j", (keys) => {
    const { view, field, session } = suggestedInput();
    expect(pressKey(field, "Tab", keys).defaultPrevented).toBe(false);
    expect(session.getProjection().text).toBe("");
    view.unmount();
  });

  it.each([{ readOnly: true }, { disabled: true }, { text: "My draft" }, { suggestedPrompt: null }])(
    "leaves Tab and existing text alone when the suggestion cannot be accepted: %j",
    (options) => {
      const { view, field, session } = suggestedInput(options);
      expect(pressKey(field, "Tab").defaultPrevented).toBe(false);
      expect(session.getProjection().text).toBe("text" in options ? options.text : "");
      if ("suggestedPrompt" in options) expect(field.placeholder).toBe("Message your agent");
      view.unmount();
    },
  );

  it("leaves Tab to an active input-method composition", () => {
    const { view, field, session } = suggestedInput();
    fire(field, "compositionstart");
    expect(pressKey(field, "Tab").defaultPrevented).toBe(false);
    expect(session.getProjection().text).toBe("");
    fire(field, "compositionend");
    view.unmount();
  });

  const starts = ["Tighter spacing", "Clearer hierarchy", "Use the design’s own tokens"];

  function suggestingInput(text = "") {
    const session = offlineSession();
    session.setProjection({ text, mentions: [] });
    const send = vi.fn();
    function Input() {
      const snapshot = useSyncExternalStore(session.subscribe, session.getSnapshot);
      return h(SkillInput, {
        editor: session,
        projection: snapshot.projection,
        disabled: false,
        label: "Message",
        placeholder: "Comment on this element…",
        suggestions: starts,
        catalog: () => Promise.reject(new Error("no host in this test")),
        focusRequest: 0,
        onSend: send,
        onFailure: () => undefined,
      });
    }
    const view = mount(h(Input));
    const options = () =>
      [...view.container.querySelectorAll('[role="option"]')].map((option) => option.textContent);
    return { view, session, send, options, field: queryOf(view.container, "textarea", HTMLTextAreaElement) };
  }

  it("shows suggestions in the empty field below its placeholder, and none once it holds text", () => {
    const { view, session, options, field } = suggestingInput();
    expect(options()).toEqual(starts);
    expect(view.container.querySelector(".composer-suggestions-placeholder")?.textContent).toBe(
      "Comment on this element…",
    );
    expect(field.placeholder).toBe("");
    expect(field.getAttribute("aria-controls")).toBe(view.container.querySelector('[role="listbox"]')?.id);
    act(() => {
      session.setProjection({ text: "Wider", mentions: [] });
    });
    expect(options()).toEqual([]);
    expect(field.getAttribute("aria-controls")).toBeNull();
    act(() => {
      session.setProjection({ text: "", mentions: [] });
    });
    expect(options()).toEqual(starts);
    view.unmount();
  });

  it("puts a clicked suggestion in the field with the caret at its end, without sending", () => {
    const { view, session, send, options, field } = suggestingInput();
    const second = view.container.querySelectorAll<HTMLElement>('[role="option"]')[1];
    if (second === undefined) throw new Error("no second suggestion");
    click(second);
    expect(field.value).toBe("Clearer hierarchy ");
    expect(session.getProjection().text).toBe("Clearer hierarchy ");
    expect(field.selectionStart).toBe(field.value.length);
    expect(document.activeElement).toBe(field);
    expect(options()).toEqual([]);
    expect(send).not.toHaveBeenCalled();
    view.unmount();
  });

  it("chooses a suggestion with Down and Enter, and still sends with Enter when none is active", () => {
    const { view, session, send, field } = suggestingInput();
    const selected = () =>
      [...view.container.querySelectorAll('[role="option"]')].map((option) =>
        option.getAttribute("aria-selected"),
      );
    expect(pressKey(field, "ArrowDown").defaultPrevented).toBe(true);
    pressKey(field, "ArrowDown");
    expect(selected()).toEqual(["false", "true", "false"]);
    expect(field.getAttribute("aria-activedescendant")).toBe(
      view.container.querySelectorAll('[role="option"]')[1]?.id,
    );
    pressKey(field, "ArrowUp");
    pressKey(field, "ArrowUp");
    expect(selected()).toEqual(["false", "false", "false"]);
    expect(field.getAttribute("aria-activedescendant")).toBeNull();
    pressKey(field, "Enter");
    expect(send).toHaveBeenCalledOnce();
    expect(session.getProjection().text).toBe("");
    pressKey(field, "ArrowDown");
    pressKey(field, "Enter");
    expect(send).toHaveBeenCalledOnce();
    expect(session.getProjection().text).toBe("Tighter spacing ");
    view.unmount();
  });

  it("offers no suggestions while the field holds text", () => {
    const { view, options, field } = suggestingInput("My own words");
    expect(options()).toEqual([]);
    expect(pressKey(field, "ArrowDown").defaultPrevented).toBe(false);
    view.unmount();
  });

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
