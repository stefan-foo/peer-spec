// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { click, mount, queryOf, type Mounted } from "../../components/mountForTest";
import type { Draft } from "../../generated/bindings";
import { discardInlineDraft } from "../../ipc/composer";
import { UnpostedDiscussion } from "./UnpostedDiscussion";

const session = vi.hoisted(() => ({ getSnapshot: vi.fn() }));
vi.mock("../../ipc/composer", () => ({ discardInlineDraft: vi.fn() }));
vi.mock("../composer/Composer", () => ({ Composer: () => null }));
vi.mock("../composer/ComposerSessions", () => ({
  useComposerSession: () => session,
  useComposerSnapshot: session.getSnapshot,
}));
vi.mock("./DiscussionsContext", () => ({
  useDiscussionActions: () => ({}),
  useDraftAnchors: () => new Map(),
}));
vi.mock("./useThreadColumnStyle", () => ({ useThreadColumnStyle: () => ({}) }));
vi.mock("./DiscussionThread", () => ({ sideChatChrome: () => ({}) }));

const draft: Draft = {
  id: "passage",
  specification_id: "spec",
  project_id: null,
  conversation_id: null,
  revision: 3,
  title: "",
  body: "Explain the choice",
  scope: "Inline",
  visibility: "OnlyMe",
  composer_preferences: { to: { kind: "own_agent" }, model: null },
  attachments: [],
  excerpt_replies: [],
  viewer_contexts: [{ label: "Selection", relative_path: "board.cards.json" }],
  side_chat_parent: null,
};
const saved = {
  draft,
  loaded: true,
  pendingAttachments: [],
  saveFailure: null,
  refinement: { kind: "idle" },
};
let view: Mounted;
const render = () => h(UnpostedDiscussion, { draft, panel: undefined });
const action = () => queryOf(view.container, '[aria-label="Discard draft"]', HTMLButtonElement);
const confirm = () => queryOf(view.container, ".dialog-actions button:last-child", HTMLButtonElement);

beforeEach(() => {
  vi.resetAllMocks();
  session.getSnapshot.mockReturnValue(saved);
  vi.mocked(discardInlineDraft).mockResolvedValue(undefined);
  view = mount(render());
});
afterEach(() => {
  view.unmount();
});

it("preserves a cancelled draft and discards only its confirmed revision", async () => {
  click(action());
  click(queryOf(view.container, ".dialog-actions button:first-child", HTMLButtonElement));
  expect(discardInlineDraft).not.toHaveBeenCalled();
  click(action());
  await act(async () => {
    confirm().click();
    await Promise.resolve();
  });
  expect(discardInlineDraft).toHaveBeenCalledExactlyOnceWith(draft.id, draft.revision);
});

it("requires a new confirmation if a different revision arrives while the dialog is open", () => {
  click(action());
  session.getSnapshot.mockReturnValue({ ...saved, draft: { ...draft, revision: 4 } });
  view.rerender(render());
  expect(confirm().disabled).toBe(true);
  expect(view.container.textContent).toContain("The draft changed");
  expect(discardInlineDraft).not.toHaveBeenCalled();
});

it.each([{ unsaved: true }, { submissionPending: true }, { posting: true }, { pendingAttachments: [{}] }])(
  "protects work in progress %o",
  (progress) => {
    session.getSnapshot.mockReturnValue({ ...saved, ...progress });
    view.rerender(render());
    expect(action().disabled).toBe(true);
    expect(discardInlineDraft).not.toHaveBeenCalled();
  },
);
