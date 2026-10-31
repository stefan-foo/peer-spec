// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, pressKey, query } from "../../components/mountForTest";
import { chat, ownAgent, recipientChoices } from "./recipient";
import { ToChip } from "./ToChip";
import { VisibilityChoice } from "./VisibilityChoice";

describe("compact composer choices", () => {
  it("names chat visibility on hover and for accessibility, and still changes the audience", () => {
    const onChange = vi.fn();
    const view = mount(h(VisibilityChoice, { value: "Everyone", disabled: false, onChange }));
    const trigger = query(view.container, "button");
    expect(trigger.getAttribute("aria-label")).toBe("Chat visibility: Everyone");
    expect(trigger.getAttribute("title")).toBe("Chat visibility");
    expect(view.container.textContent).not.toContain("Visible to");
    pressKey(trigger, "ArrowDown");
    const checked = query(document.body, '[role="menuitemradio"][aria-checked="true"]');
    expect(checked.textContent).toBe("Everyone");
    const onlyMe = [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')].find(
      (item) => item.textContent === "Only me",
    );
    if (onlyMe === undefined) throw new Error("Only me is missing");
    click(onlyMe);
    expect(onChange).toHaveBeenCalledExactlyOnceWith("OnlyMe");
    expect(document.activeElement).toBe(trigger);
    view.unmount();
  });

  it("keeps the recipient and answer-only choice usable through the compact menu", () => {
    const onChoose = vi.fn();
    const onAnswerOnly = vi.fn();
    const view = mount(
      h(ToChip, {
        to: ownAgent,
        name: "Your agent",
        choices: recipientChoices("Shared", [], false),
        tint: null,
        answerOnly: true,
        disabled: false,
        onChoose,
        onAnswerOnly,
      }),
    );
    const trigger = query(view.container, "button");
    expect(trigger.getAttribute("aria-label")).toBe("To: Your agent, answer only");
    pressKey(trigger, "ArrowDown");
    const answerOnly = query(document.body, '[role="menuitemcheckbox"]');
    expect(answerOnly.getAttribute("aria-checked")).toBe("true");
    click(answerOnly);
    expect(onAnswerOnly).toHaveBeenCalledExactlyOnceWith(false);
    expect(document.activeElement).toBe(trigger);
    pressKey(trigger, "ArrowDown");
    const chatOption = [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')].find(
      (item) => item.textContent === "Chat",
    );
    if (chatOption === undefined) throw new Error("Chat recipient is missing");
    click(chatOption);
    expect(onChoose).toHaveBeenCalledExactlyOnceWith(chat);
    expect(document.activeElement).toBe(trigger);
    view.unmount();
  });
});
