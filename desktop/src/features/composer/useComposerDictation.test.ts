// @vitest-environment happy-dom
import { act, createElement as h, useSyncExternalStore } from "react";
import { afterEach, expect, it, vi } from "vitest";

import { InlineNotice } from "../../components/InlineNotice";
import { mount, queryOf } from "../../components/mountForTest";
import { DictationSettings } from "../settings/DictationSettings";
import { DictationControls } from "./DictationControls";
import { localDictationSupport } from "./localDictation";
import { type Projection } from "./mentionProjection";
import { useComposerDictation } from "./useComposerDictation";

vi.mock("./localDictation", () => ({ localDictationSupport: vi.fn() }));
afterEach(() => vi.resetAllMocks());

function draft(text: string) {
  let projection: Projection = { text, mentions: [] };
  const listeners = new Set<() => void>();
  return {
    getProjection: () => projection,
    setProjection: (next: Projection) => {
      projection = next;
      for (const notify of listeners) notify();
      return true;
    },
    subscribe: (notify: () => void) => {
      listeners.add(notify);
      return () => listeners.delete(notify);
    },
  };
}

function Editor({ owner }: { owner: ReturnType<typeof draft> }) {
  const projection = useSyncExternalStore(owner.subscribe, owner.getProjection);
  const dictation = useComposerDictation(owner, projection, false);
  return h(
    "div",
    {},
    h("textarea", { ref: dictation.field, value: projection.text, readOnly: true }),
    h(DictationControls, { dictation, disabled: false }),
    dictation.notice
      ? h(InlineNotice, {
          severity: dictation.notice.severity,
          onDismiss: dictation.cancel,
          children: dictation.notice.message,
        })
      : null,
  );
}

function prepare() {
  let complete!: (result: string) => void;
  const result = new Promise<string>((resolve) => {
    complete = resolve;
  });
  const end = vi.fn<(discard: boolean) => Promise<void>>().mockResolvedValue(undefined);
  vi.mocked(localDictationSupport).mockResolvedValue({
    recognizer: { source: "browser", language: navigator.language, start: () => ({ result, end }) },
    pack: "installed",
    windowsFailure: null,
  });
  return { complete, end };
}

async function choose(container: HTMLElement, label: string) {
  await act(async () => {});
  const button = Array.from(container.querySelectorAll("button")).find(
    (candidate) => (candidate.getAttribute("aria-label") ?? candidate.textContent) === label,
  );
  if (!button) throw new Error("No button: " + label);
  await act(() => {
    button.click();
    return Promise.resolve();
  });
}

it("replaces the selected text, restores the caret, and leaves the message editable", async () => {
  const recording = prepare();
  const owner = draft("hello old world");
  const app = mount(h(Editor, { owner }));
  try {
    const field = queryOf(app.container, "textarea", HTMLTextAreaElement);
    const microphone = queryOf(app.container, 'button[aria-label="Dictate"]', HTMLButtonElement);
    expect(microphone.textContent).toBe("");
    expect(microphone.querySelector('svg[aria-hidden="true"]')).not.toBeNull();
    field.setSelectionRange(6, 9);
    await choose(app.container, "Dictate");
    expect(app.container.querySelector('[role="status"]')?.textContent).toBe("Listening");
    await choose(app.container, "Stop dictation");
    expect(app.container.querySelector('[role="status"]')?.textContent).toBe("Finishing…");
    expect(app.container.querySelector('button[aria-label="Stop dictation"]:disabled')).not.toBeNull();
    expect(recording.end).toHaveBeenCalledWith(false);
    await act(() => {
      recording.complete("new");
      return Promise.resolve();
    });
    expect(owner.getProjection().text).toBe("hello new world");
    expect(document.activeElement).toBe(field);
    expect(field.selectionStart).toBe(9);
    expect(field.selectionEnd).toBe(9);
  } finally {
    app.unmount();
  }
});

it.each(["cancel", "edit", "switch", "unmount"])("discards late speech after %s", async (reason) => {
  const recording = prepare();
  const first = draft("first draft");
  const second = draft("second draft");
  const app = mount(h(Editor, { owner: first }));
  let mounted = true;
  try {
    await choose(app.container, "Dictate");
    if (reason === "cancel") await choose(app.container, "Cancel dictation");
    if (reason === "edit")
      act(() => {
        first.setProjection({ text: "manual edit", mentions: [] });
      });
    if (reason === "switch") app.rerender(h(Editor, { owner: second }));
    if (reason === "unmount") {
      app.unmount();
      mounted = false;
    }
    expect(recording.end).toHaveBeenCalledWith(true);
    await act(() => {
      recording.complete("late words");
      return Promise.resolve();
    });
    expect(first.getProjection().text).toBe(reason === "edit" ? "manual edit" : "first draft");
    expect(second.getProjection().text).toBe("second draft");
  } finally {
    if (mounted) app.unmount();
  }
});

it("removes the entire reference chip when dictated text replaces a partial selection", async () => {
  const recording = prepare();
  const owner = draft("");
  owner.setProjection({
    text: "See #chapter now",
    mentions: [{ start: 4, end: 12, reference: "heading", path: "guide.md", source: "#chapter" }],
  });
  const app = mount(h(Editor, { owner }));
  try {
    const field = queryOf(app.container, "textarea", HTMLTextAreaElement);
    field.setSelectionRange(6, 10);
    await choose(app.container, "Dictate");
    await act(() => {
      recording.complete("notes");
      return Promise.resolve();
    });
    expect(owner.getProjection()).toEqual({ text: "See notes now", mentions: [] });
    expect(field.selectionStart).toBe(9);
  } finally {
    app.unmount();
  }
});

it("keeps setup in Settings and enables the mounted microphone after the installation is verified", async () => {
  const recording = prepare();
  const install = vi.fn<() => Promise<boolean>>().mockResolvedValue(true);
  vi.mocked(localDictationSupport).mockResolvedValueOnce({
    recognizer: null,
    pack: { install },
    windowsFailure: null,
  });
  const owner = draft("untouched draft");
  const app = mount(h(Editor, { owner }));
  try {
    await act(async () => {});
    const mic = queryOf(app.container, 'button[aria-label="Dictate"]', HTMLButtonElement);
    expect(mic.getAttribute("aria-disabled")).toBe("true");
    expect(mic.getAttribute("aria-description")).toContain("Settings → General → Dictation");
    expect(app.container.querySelector('[role="status"], [role="alert"]')).toBeNull();
    expect(app.container.querySelectorAll("button")).toHaveLength(1);
    await choose(app.container, "Dictate");
    expect(install).not.toHaveBeenCalled();
    const settings = mount(h(DictationSettings));
    try {
      await choose(settings.container, "Install speech pack");
      expect(install).toHaveBeenCalledOnce();
      expect(mic.hasAttribute("aria-disabled")).toBe(false);
      expect(settings.container.textContent).toContain("On-device speech pack installed");
      expect(owner.getProjection().text).toBe("untouched draft");
      expect(recording.end).not.toHaveBeenCalled();
    } finally {
      settings.unmount();
    }
  } finally {
    app.unmount();
  }
});

it("shows an optional pack install separately from the ready Windows recognizer and restores retry on failure", async () => {
  let finish!: (ok: boolean) => void;
  const install = () =>
    new Promise<boolean>((resolve) => {
      finish = resolve;
    });
  vi.mocked(localDictationSupport).mockResolvedValue({
    recognizer: { source: "windows", language: "en-US", start: vi.fn() },
    pack: { install },
    windowsFailure: null,
  });
  const settings = mount(h(DictationSettings));
  try {
    await act(async () => {});
    const label = settings.container.querySelector("button")?.textContent;
    if (!label) throw new Error("Missing optional pack button");
    await choose(settings.container, label);
    const status = settings.container.querySelector('[role="status"]')?.textContent;
    expect(status).toContain("Installing the");
    expect(status).toContain("Windows speech recognition now");
    expect(settings.container.querySelector('[role="progressbar"]')).not.toBeNull();
    expect(settings.container.querySelector('[role="timer"]')?.textContent).toContain("elapsed");
    await act(async () => finish(false));
    expect(settings.container.querySelector('[role="progressbar"], [role="timer"]')).toBeNull();
    expect(settings.container.textContent).toContain("The speech pack could not be installed.");
    expect(settings.container.textContent).toContain(label);
  } finally {
    settings.unmount();
  }
});

it("announces microphone failures and keeps the draft available", async () => {
  vi.mocked(localDictationSupport).mockResolvedValue({
    recognizer: {
      source: "browser",
      language: navigator.language,
      start: () => {
        throw new Error("Microphone access denied.");
      },
    },
    pack: "installed",
    windowsFailure: null,
  });
  const owner = draft("unsent");
  const app = mount(h(Editor, { owner }));
  try {
    await choose(app.container, "Dictate");
    expect(app.container.querySelector('[role="alert"]')?.textContent).toContain("Microphone access denied.");
    expect(owner.getProjection().text).toBe("unsent");
  } finally {
    app.unmount();
  }
});

it("shows a failed Windows discovery in Settings and offers another check before suggesting installation", async () => {
  vi.mocked(localDictationSupport)
    .mockResolvedValueOnce({
      recognizer: null,
      pack: "unavailable",
      windowsFailure: "The recognizer list could not be read.",
    })
    .mockResolvedValueOnce({
      recognizer: { source: "windows", language: "en-US", start: vi.fn() },
      pack: "unavailable",
      windowsFailure: null,
    });
  const settings = mount(h(DictationSettings));
  try {
    await act(async () => {});
    expect(settings.container.textContent).toContain("Couldn’t check installed Windows speech languages.");
    expect(settings.container.textContent).toContain("The recognizer list could not be read.");
    expect(settings.container.textContent).not.toContain("Language options");
    await choose(settings.container, "Check again");
    expect(settings.container.textContent).toContain(
      "Dictation uses the installed Windows speech recognizer",
    );
  } finally {
    settings.unmount();
  }
});
