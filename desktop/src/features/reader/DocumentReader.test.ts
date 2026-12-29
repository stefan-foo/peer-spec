// @vitest-environment happy-dom
// The extension viewer is an iframe; happy-dom 21 loads iframe pages only when asked.
// @vitest-environment-options {"settings":{"enableIframePageLoading":true}}
import { act, createElement as h } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { OpenDocumentsProvider } from "../../app/OpenDocuments";
import { mount, pressKey, query } from "../../components/mountForTest";
import type { DocumentSnapshot, Draft, SpecificationRow } from "../../generated/bindings";
import type { ContentDiscussions } from "./ContentSurface";
import { DocumentReader } from "./DocumentReader";
import type { DocumentReveal } from "./ReaderControls";
import { ReadingPositions } from "./readerState";

const mocks = vi.hoisted(() => ({
  read: vi.fn(),
  register: vi.fn().mockResolvedValue(undefined),
  openReference: vi.fn(),
  openExternalLink: vi.fn(),
  list: vi.fn(),
  openDocumentExternally: vi.fn(),
  surface: vi.fn(),
  defaults: vi.fn(),
  resolve: vi.fn(),
  start: vi.fn(),
  release: vi.fn().mockResolvedValue(undefined),
  forgetEmpty: vi.fn(),
  viewerDraft: vi.fn(),
  visibility: vi.fn(),
  save: vi.fn(),
  anchor: vi.fn(),
  begin: vi.fn(),
  openDraft: vi.fn(),
  insertInOpenComposer: vi.fn(),
  passageReference: vi.fn(),
  openId: null as string | null,
  openDiscussion: vi.fn(),
  mode: vi.fn(),
  session: vi.fn(),
  peek: vi.fn(),
  canComment: false,
  shared: false,
  reattach: null,
  documentReveal: null as DocumentReveal | null,
  takeDocumentReveal: vi.fn(),
  findOpen: false,
  closeFind: vi.fn(),
  readerMode: "read",
  pointerMode: null as "chat" | "own_agent" | null,
  canFind: true,
}));
vi.mock("../../ipc/agentSettings", () => ({ effectiveDiagramRepairDefaults: mocks.defaults }));
vi.mock("../../ipc/composer", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../ipc/composer")>()),
  startInlineDiscussionDraft: mocks.start,
  releaseEmptyInlineDraft: mocks.release,
  readDraftAnchor: mocks.anchor,
  passageReference: mocks.passageReference,
  saveComposerPreferences: vi.fn(),
  saveDraft: mocks.save,
  setDraftVisibility: mocks.visibility,
}));
vi.mock("../../ipc/discussions", () => ({
  resolveRenderedSelection: mocks.resolve,
  reattachDiscussion: vi.fn(),
}));
vi.mock("../collaboration/useSharing", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../collaboration/useSharing")>()),
  useSharing: () => ({ sharing: mocks.shared ? { share: { state: "Active" }, replica: null } : null }),
}));
vi.mock("../composer/ComposerSessions", () => ({
  useComposerRegistry: () => ({ session: mocks.session, peek: mocks.peek, isReplaced: () => false }),
}));
const cache = new EntityCache();
const positions = new ReadingPositions();
vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: () => ({ cache }) }));
vi.mock("../../ipc/documents", () => ({
  readDocument: mocks.read,
  setOpenDocuments: mocks.register,
  describeImage: vi.fn(),
  listDocuments: mocks.list,
}));
vi.mock("../../ipc/references", () => ({
  openReference: mocks.openReference,
  openExternalLink: mocks.openExternalLink,
  openDocumentExternally: mocks.openDocumentExternally,
}));
vi.mock("./ContentSurface", () => ({
  ContentSurface: (props: unknown) => {
    mocks.surface(props);
    return null;
  },
}));
vi.mock("../review/useReaderReview", () => ({
  useReaderReview: () => ({ toolbar: null, suggestions: undefined, step: vi.fn(), busy: false }),
}));
vi.mock("../design/DesignMode", () => ({
  useDesignMode: () => ({ fullScreen: false, designMode: false, setFullScreen: vi.fn(), done: vi.fn() }),
}));
vi.mock("./ViewerFullScreen", () => ({
  useViewerFullScreen: () => ({ available: false, fullScreen: false, setFullScreen: vi.fn() }),
}));
vi.mock("./ReaderControls", () => ({
  useReaderControls: () => ({
    mode: mocks.readerMode,
    canFind: mocks.canFind,
    zoom: 1,
    positions,
    find: { open: mocks.findOpen, focusRequest: 0, step: null },
    closeFind: mocks.closeFind,
    pointerMode: mocks.pointerMode,
    setPointerMode: mocks.mode,
    documentReveal: mocks.documentReveal,
    takeDocumentReveal: mocks.takeDocumentReveal,
  }),
}));
vi.mock("../../ipc/plugins", () => ({
  // happy-dom cannot load the app's own scheme, so the frame is a blank page.
  pluginViewerUrl: () => "about:blank",
  pluginPreferences: () => Promise.resolve(null),
  viewerAsks: () => Promise.resolve([]),
  startViewerDraft: mocks.viewerDraft,
}));
vi.mock("./LazySourceView", () => ({
  LazySourceView: (props: { text: string }) => h("pre", { className: "source-view" }, props.text),
}));
vi.mock("./useDocumentDiscussions", () => ({
  useDocumentDiscussions: () => ({
    anchors: { anchors: new Map(), summaries: new Map(), reload: vi.fn() },
    draftAnchors: new Map(),
    unposted: [],
    reattach: mocks.reattach,
    reveal: null,
    openId: mocks.openId,
    canComment: mocks.canComment,
    actions: {
      beginInlineDraft: mocks.begin,
      forgetEmptyDraft: mocks.forgetEmpty,
      openDraft: mocks.openDraft,
      openDiscussion: mocks.openDiscussion,
      insertInOpenComposer: mocks.insertInOpenComposer,
    },
  }),
}));
const specification: SpecificationRow = {
  id: "s1",
  project_id: null,
  title: "Spec",
  path: "C:/spec",
  relative_path: "spec",
  available: true,
  modified_at: null,
  last_activity_at: null,
};
const snapshot = (revision: string): DocumentSnapshot => ({
  specification_id: "s1",
  relative_path: "tasks.md",
  revision,
  source: revision,
  html: `<p>${revision}</p>`,
  outline: [],
  source_spans: [],
  viewer: null,
});

describe("reader change feed", () => {
  it("registers the displayed revision and refreshes DocumentChanged without replacing saved reading positions", async () => {
    mocks.read.mockResolvedValueOnce(snapshot("r1")).mockResolvedValueOnce(snapshot("r2"));
    const key = { specificationId: "s1", path: "tasks.md" };
    positions.set(key, "read", { x: 0, y: 420 });
    const view = mount(
      h(
        OpenDocumentsProvider,
        null,
        h(DocumentReader, {
          specification,
          documents: [],
          document: {
            relative_path: "tasks.md",
            title: "tasks.md",
            kind: "Markdown",
            size: 10,
            viewer: null,
          },
          onOpenDocument: vi.fn(),
        }),
      ),
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(mocks.register).toHaveBeenLastCalledWith([
      { specification_id: "s1", relative_path: "tasks.md", revision: "r1" },
    ]);
    await act(async () => {
      cache.apply([
        {
          sequence: 1,
          kind: { DocumentChanged: { specification_id: "s1", relative_path: "tasks.md", revision: "r2" } },
        },
      ]);
      await Promise.resolve();
    });
    expect(mocks.read).toHaveBeenCalledTimes(2);
    expect(mocks.surface).toHaveBeenLastCalledWith(
      expect.objectContaining({ content: { document: key, markup: "<p>r2</p>" }, positions }),
    );
    expect(positions.get(key, "read")).toEqual({ x: 0, y: 420 });
    expect(mocks.register).toHaveBeenLastCalledWith([
      { specification_id: "s1", relative_path: "tasks.md", revision: "r2" },
    ]);
    view.unmount();
  });
});

describe("reader heading requests", () => {
  it("scrolls to a heading a # reference chip asked for once its document is shown, and takes the request", async () => {
    mocks.read.mockResolvedValue(snapshot("r1"));
    mocks.takeDocumentReveal.mockClear();
    const element = (path: string) =>
      h(
        OpenDocumentsProvider,
        null,
        h(DocumentReader, {
          specification,
          documents: [],
          document: { relative_path: path, title: path, kind: "Markdown", size: 10, viewer: null },
          onOpenDocument: vi.fn(),
        }),
      );
    // A request for another document of the specification waits for that document.
    mocks.documentReveal = {
      document: { specificationId: "s1", path: "design.md" },
      anchor: "md-retries",
      serial: 4,
    };
    const other = mount(element("tasks.md"));
    await act(async () => {
      await Promise.resolve();
    });
    expect(mocks.takeDocumentReveal).not.toHaveBeenCalled();
    expect(mocks.surface).toHaveBeenLastCalledWith(expect.objectContaining({ reveal: null }));
    other.unmount();
    mocks.documentReveal = {
      document: { specificationId: "s1", path: "tasks.md" },
      anchor: "md-req-012",
      serial: 5,
    };
    const view = mount(element("tasks.md"));
    await act(async () => {
      await Promise.resolve();
    });
    expect(mocks.takeDocumentReveal).toHaveBeenCalledWith(5);
    const shown = mocks.surface.mock.lastCall?.[0] as { reveal: { path: string; anchor: string } | null };
    expect(shown.reveal).toMatchObject({ path: "tasks.md", anchor: "md-req-012" });
    view.unmount();
    mocks.documentReveal = null;
  });
});

describe("reader file citations", () => {
  it("resolves against the displayed specification, opens checked documents, and shows refusals", async () => {
    mocks.read.mockResolvedValue(snapshot("r1"));
    const onOpenDocument = vi.fn();
    const view = mount(
      h(
        OpenDocumentsProvider,
        null,
        h(DocumentReader, {
          specification,
          documents: [],
          document: {
            relative_path: "tasks.md",
            title: "tasks.md",
            kind: "Markdown",
            size: 10,
            viewer: null,
          },
          onOpenDocument,
        }),
      ),
    );
    await act(async () => {
      await Promise.resolve();
    });
    const citation = () => {
      const surface = mocks.surface.mock.calls.at(-1)?.[0] as {
        onOpenFileCitation: (path: string, line: number) => void;
      };
      return surface.onOpenFileCitation;
    };
    mocks.openReference.mockResolvedValueOnce({ OpenInEditor: { path: "/repo/src/app.rs", line: 42 } });
    await act(async () => {
      citation()("src/app.rs", 42);
      await Promise.resolve();
    });
    expect(mocks.openReference).toHaveBeenLastCalledWith(
      { Specification: { specification_id: "s1" } },
      "src/app.rs#L42",
    );
    expect(onOpenDocument).not.toHaveBeenCalled();
    mocks.openReference.mockResolvedValueOnce({
      Specification: {
        specification_id: "s1",
        relative_path: "design.md",
        revision: "r1",
        start_utf8: 0,
        end_utf8: 10,
      },
    });
    await act(async () => {
      citation()("design.md", 1);
      await Promise.resolve();
    });
    expect(onOpenDocument).toHaveBeenLastCalledWith("s1", "design.md");
    onOpenDocument.mockClear();
    mocks.openReference.mockResolvedValueOnce({
      OutsideRepository: { path: "/other/private.rs", line: 1, reveal_only: false },
    });
    await act(async () => {
      citation()("/other/private.rs", 1);
      await Promise.resolve();
    });
    expect(view.container.textContent).toContain("File outside this repository");
    expect(view.container.textContent).toContain("Open in native app");
    expect(onOpenDocument).not.toHaveBeenCalled();
    // The first click forwards only the locator; the dialog holds the separately checked path.
    expect(mocks.openReference).toHaveBeenLastCalledWith(
      { Specification: { specification_id: "s1" } },
      "/other/private.rs#L1",
    );
    view.unmount();
  });
});

describe("reader cited lines", () => {
  const spans = [
    { start_utf8: 0, end_utf8: 10, text: "first line", kind: "Text" as const },
    { start_utf8: 12, end_utf8: 22, text: "cited line", kind: "Text" as const },
  ];
  const cite = (revision: string) => ({
    Specification: {
      specification_id: "s1",
      relative_path: "tasks.md",
      revision,
      start_utf8: 12,
      end_utf8: 22,
    },
  });

  async function followCitation(target: ReturnType<typeof cite>) {
    mocks.read.mockResolvedValue({ ...snapshot("r1"), source_spans: spans });
    mocks.openReference.mockResolvedValueOnce(target);
    const view = mount(
      h(
        OpenDocumentsProvider,
        null,
        h(DocumentReader, {
          specification,
          documents: [],
          document: {
            relative_path: "tasks.md",
            title: "tasks.md",
            kind: "Markdown",
            size: 10,
            viewer: null,
          },
          onOpenDocument: vi.fn(),
        }),
      ),
    );
    await act(async () => {
      await Promise.resolve();
    });
    const surface = mocks.surface.mock.calls.at(-1)?.[0] as {
      onOpenFileCitation: (path: string, line: number) => void;
    };
    await act(async () => {
      surface.onOpenFileCitation("tasks.md", 2);
      await Promise.resolve();
    });
    const shown = mocks.surface.mock.lastCall?.[0] as { reveal: { path: string; span: number } | null };
    view.unmount();
    return shown.reveal;
  }

  it("scrolls to the source span of the line a citation named", async () => {
    expect(await followCitation(cite("r1"))).toMatchObject({ path: "tasks.md", span: 1 });
  });

  it("does not scroll when the document changed after the core checked the line", async () => {
    expect(await followCitation(cite("r0"))).toBeNull();
  });
});

describe("reader document links", () => {
  it("opens a Markdown document in the reader at its heading and any other file in an external application", async () => {
    mocks.read.mockResolvedValue(snapshot("r1"));
    mocks.list.mockResolvedValue([
      { relative_path: "tasks.md", title: "tasks.md", kind: "Markdown", size: 10, viewer: null },
      { relative_path: "adrs/ADR-001.md", title: "ADR-001.md", kind: "Markdown", size: 10, viewer: null },
      { relative_path: "diagrams/flow.png", title: "flow.png", kind: "Image", size: 10, viewer: null },
    ]);
    mocks.openDocumentExternally.mockResolvedValue({
      OpenInEditor: { path: "C:/spec/diagrams/flow.png", line: 1 },
    });
    const onOpenDocument = vi.fn();
    const view = mount(
      h(
        OpenDocumentsProvider,
        null,
        h(DocumentReader, {
          specification,
          documents: [],
          document: {
            relative_path: "tasks.md",
            title: "tasks.md",
            kind: "Markdown",
            size: 10,
            viewer: null,
          },
          onOpenDocument,
        }),
      ),
    );
    await act(async () => {
      await Promise.resolve();
    });
    const follow = (path: string, fragment: string | null) => {
      const surface = mocks.surface.mock.calls.at(-1)?.[0] as {
        onOpenDocument: (path: string, fragment: string | null) => void;
      };
      surface.onOpenDocument(path, fragment);
    };
    await act(async () => {
      follow("adrs/ADR-001.md", "md-decision");
      await Promise.resolve();
    });
    expect(onOpenDocument).toHaveBeenLastCalledWith("s1", "adrs/ADR-001.md");
    expect(mocks.surface.mock.calls.at(-1)?.[0]).toMatchObject({
      reveal: { path: "adrs/ADR-001.md", anchor: "md-decision" },
    });
    expect(mocks.openDocumentExternally).not.toHaveBeenCalled();

    onOpenDocument.mockClear();
    await act(async () => {
      follow("diagrams/flow.png", null);
      await Promise.resolve();
    });
    expect(mocks.openDocumentExternally).toHaveBeenLastCalledWith(
      "s1",
      "diagrams/flow.png",
      "preferred_editor",
    );
    expect(onOpenDocument).not.toHaveBeenCalled();
    view.unmount();
  });
});

describe("reader links opened outside the reader", () => {
  it("opens web links through the host and documents or outside files in an external application", async () => {
    mocks.read.mockResolvedValue(snapshot("r1"));
    mocks.openExternalLink.mockResolvedValue(undefined);
    mocks.openDocumentExternally.mockResolvedValue({ OpenInEditor: { path: "C:/spec/design.md", line: 1 } });
    const view = mount(
      h(
        OpenDocumentsProvider,
        null,
        h(DocumentReader, {
          specification,
          documents: [],
          document: {
            relative_path: "tasks.md",
            title: "tasks.md",
            kind: "Markdown",
            size: 10,
            viewer: null,
          },
          onOpenDocument: vi.fn(),
        }),
      ),
    );
    await act(async () => {
      await Promise.resolve();
    });
    const surface = () =>
      mocks.surface.mock.calls.at(-1)?.[0] as {
        onOpenExternalLink: (url: string) => void;
        onOpenLinkExternally: (link: unknown) => void;
      };
    await act(async () => {
      surface().onOpenExternalLink("https://example.com/a");
      await Promise.resolve();
    });
    expect(mocks.openExternalLink).toHaveBeenLastCalledWith("https://example.com/a");

    await act(async () => {
      surface().onOpenLinkExternally({ kind: "document", path: "design.md", fragment: "md-goals" });
      await Promise.resolve();
    });
    expect(mocks.openDocumentExternally).toHaveBeenLastCalledWith("s1", "design.md", "preferred_editor");

    // A file outside the specification is resolved by the core, which opens it unless it is a
    // document of a specification; then that document opens in the external application.
    mocks.openReference.mockResolvedValueOnce({ OpenInEditor: { path: "/repo/src/A.java", line: 1 } });
    await act(async () => {
      surface().onOpenLinkExternally({ kind: "citation", path: "../src/A.java", line: 1 });
      await Promise.resolve();
    });
    expect(mocks.openReference).toHaveBeenLastCalledWith(
      { Specification: { specification_id: "s1" } },
      "../src/A.java#L1",
    );
    mocks.openDocumentExternally.mockClear();
    mocks.openReference.mockResolvedValueOnce({
      Specification: {
        specification_id: "s2",
        relative_path: "design.md",
        revision: "r",
        start_utf8: 0,
        end_utf8: 1,
      },
    });
    await act(async () => {
      surface().onOpenLinkExternally({ kind: "citation", path: "../other/design.md", line: 1 });
      await Promise.resolve();
    });
    await settle();
    expect(mocks.openDocumentExternally).toHaveBeenLastCalledWith("s2", "design.md", "preferred_editor");

    // A refusal is shown, with the link left unopened.
    mocks.openExternalLink.mockRejectedValueOnce(new Error("This link cannot be opened: no host."));
    await act(async () => {
      surface().onOpenExternalLink("https://");
      await Promise.resolve();
    });
    expect(view.container.textContent).toContain("This link cannot be opened: no host.");
    view.unmount();
  });
});

const repairDraft: Draft = {
  id: "repair-1",
  specification_id: "s1",
  project_id: null,
  conversation_id: null,
  revision: 0,
  title: "",
  body: "",
  scope: "Inline",
  visibility: "Everyone",
  composer_preferences: { to: { kind: "chat" }, model: null },
  attachments: [],
  excerpt_replies: [],
  viewer_contexts: [],
  side_chat_parent: null,
};
const repairModel = { model: { provider: "codex", model_id: "repair-model" }, reasoning_effort: "high" };

function shownRepair(): NonNullable<ContentDiscussions["onRepairDiagram"]> {
  const props = mocks.surface.mock.calls.at(-1)?.[0] as { discussions: ContentDiscussions };
  if (props.discussions.onRepairDiagram === undefined) throw new Error("No repair callback");
  return props.discussions.onRepairDiagram;
}
function repairView() {
  return mount(
    h(
      OpenDocumentsProvider,
      null,
      h(DocumentReader, {
        specification,
        documents: [],
        document: { relative_path: "tasks.md", title: "tasks.md", kind: "Markdown", size: 10, viewer: null },
        onOpenDocument: vi.fn(),
      }),
    ),
  );
}
async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

describe("reader diagram repairs", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.canComment = true;
    mocks.reattach = null;
    mocks.read.mockResolvedValue(snapshot("r1"));
    mocks.defaults.mockResolvedValue(repairModel);
    mocks.resolve.mockResolvedValue({ start_utf16: 10, end_utf16: 40, kind: "Diagram" });
    mocks.start.mockResolvedValue(repairDraft);
    mocks.anchor.mockResolvedValue({ original: { kind: "WholeDiagram" } });
    mocks.peek.mockReturnValue(undefined);
  });
  it("creates a whole-diagram source draft, prepares agent repair with the effective model, and submits once", async () => {
    const state = { draft: repairDraft, failure: null };
    const session = {
      prepareDiagramRepair: vi.fn().mockReturnValue(true),
      submit: vi.fn().mockResolvedValue(undefined),
      save: vi.fn().mockResolvedValue(undefined),
      getSnapshot: () => state,
    };
    mocks.session.mockReturnValue(session);
    const view = repairView();
    await settle();
    act(() => {
      shownRepair()(3, "Unexpected end", () => true);
      shownRepair()(3, "Unexpected end", () => true);
    });
    await settle();
    expect(mocks.resolve).toHaveBeenCalledWith("s1", "tasks.md", "r1", {
      start_span: 3,
      start_offset: 0,
      end_span: 3,
      end_offset: 0,
    });
    expect(mocks.start).toHaveBeenCalledOnce();
    expect(mocks.start).toHaveBeenCalledWith("s1", expect.any(String), "tasks.md", "r1", {
      start_utf16: 10,
      end_utf16: 40,
      kind: "Diagram",
    });
    expect(session.prepareDiagramRepair).toHaveBeenCalledWith("Unexpected end", repairModel);
    expect(session.submit).toHaveBeenCalledOnce();
    mocks.peek.mockReturnValue(state);
    act(() => {
      shownRepair()(3, "Unexpected end", () => true);
    });
    expect(mocks.start).toHaveBeenCalledOnce();
    expect(session.submit).toHaveBeenCalledOnce();
    expect(mocks.openDraft).toHaveBeenLastCalledWith("repair-1");
    state.draft = { ...repairDraft, conversation_id: "posted-1" };
    act(() => {
      shownRepair()(3, "Unexpected end", () => true);
    });
    expect(mocks.openDiscussion).toHaveBeenLastCalledWith("posted-1");
    view.unmount();
  });
  it("requires a configured model and whole-diagram source before creating a draft", async () => {
    const view = repairView();
    await settle();
    mocks.defaults.mockResolvedValue(null);
    act(() => {
      shownRepair()(0, "Error", () => true);
    });
    await settle();
    expect(view.container.textContent).toContain("Settings → Diagram repair");
    expect(mocks.start).not.toHaveBeenCalled();
    mocks.defaults.mockResolvedValue(repairModel);
    mocks.resolve.mockResolvedValue({ start_utf16: 10, end_utf16: 40, kind: "Text" });
    act(() => {
      shownRepair()(0, "Error", () => true);
    });
    await settle();
    expect(view.container.textContent).toContain("not a complete diagram");
    expect(mocks.start).not.toHaveBeenCalled();
    view.unmount();
  });
  it("drops a stale resolved selection before creating or submitting a draft", async () => {
    let resolve!: (range: object) => void;
    mocks.resolve.mockReturnValue(
      new Promise((done) => {
        resolve = done;
      }),
    );
    let current = true;
    const view = repairView();
    await settle();
    act(() => {
      shownRepair()(0, "Error", () => current);
    });
    await settle();
    current = false;
    resolve({ start_utf16: 10, end_utf16: 40, kind: "Diagram" });
    await settle();
    expect(mocks.start).not.toHaveBeenCalled();
    view.unmount();
  });
  it("retains and saves an admitted draft if navigation supersedes it, without starting an agent", async () => {
    let admit!: (draft: Draft) => void;
    mocks.start.mockReturnValue(
      new Promise((done) => {
        admit = done;
      }),
    );
    const session = {
      prepareDiagramRepair: vi.fn().mockReturnValue(true),
      submit: vi.fn(),
      save: vi.fn().mockResolvedValue(undefined),
      getSnapshot: () => ({ draft: repairDraft }),
    };
    mocks.session.mockReturnValue(session);
    let current = true;
    const view = repairView();
    await settle();
    act(() => {
      shownRepair()(0, "Error", () => current);
    });
    await settle();
    current = false;
    admit(repairDraft);
    await settle();
    expect(mocks.begin).toHaveBeenCalledWith(
      repairDraft,
      expect.objectContaining({ original: { kind: "WholeDiagram" } }),
    );
    expect(session.save).toHaveBeenCalledOnce();
    expect(session.submit).not.toHaveBeenCalled();
    view.unmount();
  });
  it("leaves a failed submission in its composer and reopens it on repeat clicks", async () => {
    const state = {
      draft: repairDraft,
      failure: "Transport reply lost; the retained submission can be retried.",
    };
    const session = {
      prepareDiagramRepair: vi.fn().mockReturnValue(true),
      submit: vi.fn().mockResolvedValue(undefined),
      getSnapshot: () => state,
    };
    mocks.session.mockReturnValue(session);
    const view = repairView();
    await settle();
    act(() => {
      shownRepair()(0, "Error", () => true);
    });
    await settle();
    expect(view.container.textContent).toContain("Transport reply lost");
    mocks.peek.mockReturnValue(state);
    act(() => {
      shownRepair()(0, "Error", () => true);
    });
    expect(mocks.openDraft).toHaveBeenLastCalledWith("repair-1");
    expect(session.submit).toHaveBeenCalledOnce();
    view.unmount();
  });
});

describe("pending diagram repair anchor", () => {
  it.each(["edited", "submitted"])(
    "defers composer exposure and preserves a request %s during the anchor read",
    async (change) => {
      vi.clearAllMocks();
      mocks.canComment = true;
      mocks.reattach = null;
      mocks.read.mockResolvedValue(snapshot("r1"));
      mocks.defaults.mockResolvedValue(repairModel);
      mocks.resolve.mockResolvedValue({ start_utf16: 10, end_utf16: 40, kind: "Diagram" });
      mocks.start.mockResolvedValue(repairDraft);
      mocks.peek.mockReturnValue(undefined);
      let resolveAnchor!: (anchor: object) => void;
      mocks.anchor.mockReturnValue(
        new Promise((done) => {
          resolveAnchor = done;
        }),
      );
      const state = {
        draft: repairDraft,
        projection: { text: "Prepared repair", mentions: [] },
        to: { kind: "own_agent" },
        model: repairModel,
        posting: false,
        submissionPending: false,
        failure: null,
      };
      const session = {
        prepareDiagramRepair: vi.fn().mockReturnValue(true),
        submit: vi.fn().mockResolvedValue(undefined),
        save: vi.fn().mockResolvedValue(undefined),
        getSnapshot: () => state,
      };
      mocks.session.mockReturnValue(session);
      const view = repairView();
      await settle();
      act(() => {
        shownRepair()(0, "Error", () => true);
      });
      await settle();
      expect(mocks.anchor).toHaveBeenCalledOnce();
      expect(mocks.begin).not.toHaveBeenCalled();
      expect(mocks.openDraft).not.toHaveBeenCalled();
      if (change === "edited") {
        state.projection = { text: "My newer request", mentions: [] };
        state.to = { kind: "chat" };
      } else {
        state.draft = { ...repairDraft, conversation_id: "manual-post" };
        state.projection = { text: "", mentions: [] };
      }
      resolveAnchor({ original: { kind: "WholeDiagram" } });
      await settle();
      expect(session.submit).not.toHaveBeenCalled();
      expect(mocks.begin).toHaveBeenCalledWith(
        state.draft,
        expect.objectContaining({ original: { kind: "WholeDiagram" } }),
      );
      if (change === "edited") {
        expect(state.projection.text).toBe("My newer request");
        expect(state.to).toEqual({ kind: "chat" });
        expect(view.container.textContent).toContain("draft changed before repair could start");
        expect(mocks.openDraft).toHaveBeenLastCalledWith("repair-1");
      } else {
        expect(mocks.openDiscussion).toHaveBeenLastCalledWith("manual-post");
      }
      view.unmount();
    },
  );
});

describe("reader find bar and Escape", () => {
  it.each([true, false])(
    "closes an open find bar on Escape in the document (find open: %s)",
    async (open) => {
      mocks.read.mockResolvedValue(snapshot("r1"));
      mocks.findOpen = open;
      mocks.closeFind.mockClear();
      mocks.surface.mockClear();
      const view = mount(
        h(
          OpenDocumentsProvider,
          null,
          h(DocumentReader, {
            specification,
            documents: [],
            document: {
              relative_path: "tasks.md",
              title: "tasks.md",
              kind: "Markdown",
              size: 10,
              viewer: null,
            },
            onOpenDocument: vi.fn(),
          }),
        ),
      );
      await act(async () => {
        await Promise.resolve();
      });
      // Escape in the sandboxed frame reaches the surface's onEscape; the same key in the page reaches the section.
      const { onEscape } = mocks.surface.mock.lastCall?.[0] as { onEscape?: () => void };
      expect(onEscape === undefined).toBe(!open);
      onEscape?.();
      expect(mocks.closeFind).toHaveBeenCalledTimes(open ? 1 : 0);
      mocks.closeFind.mockClear();
      const pressed = pressKey(query(view.container, ".document-reader"), "Escape");
      expect(pressed.defaultPrevented).toBe(open);
      expect(mocks.closeFind).toHaveBeenCalledTimes(open ? 1 : 0);
      mocks.findOpen = false;
      view.unmount();
    },
  );
});

describe("reader extension viewer", () => {
  const viewerSnapshot: DocumentSnapshot = {
    ...snapshot("v1"),
    relative_path: "card.hello.json",
    source: '{"hello":"world"}',
    html: "",
    viewer: {
      plugin_id: "hello-viewer",
      plugin_name: "Hello viewer",
      entry: "viewer.html",
      requests: false,
      edits: false,
      request_snapshots: false,
      reveal_artifacts: false,
    },
  };
  const element = () =>
    h(
      OpenDocumentsProvider,
      null,
      h(DocumentReader, {
        specification,
        documents: [],
        document: {
          relative_path: "card.hello.json",
          title: "card.hello.json",
          kind: "SourceText",
          size: 10,
          viewer: viewerSnapshot.viewer,
        },
        onOpenDocument: vi.fn(),
      }),
    );

  afterEach(() => {
    mocks.readerMode = "read";
    mocks.shared = false;
    mocks.pointerMode = null;
    mocks.openId = null;
  });

  beforeEach(() => {
    vi.clearAllMocks();
    mocks.canComment = true;
    mocks.reattach = null;
    mocks.openId = null;
    mocks.start.mockResolvedValue(repairDraft);
    mocks.anchor.mockResolvedValue(null);
    mocks.insertInOpenComposer.mockResolvedValue(undefined);
  });

  const sendSelection = async (
    container: HTMLElement,
    action: "reference" | "refine" | "compose",
    revision = "v1",
    context?: { label: string; instructions: string },
    recipient: "agent" | "peers" = "agent",
  ) => {
    const frame = query(container, "iframe.plugin-viewer-frame") as HTMLIFrameElement;
    await act(async () => {
      window.dispatchEvent(
        new MessageEvent("message", {
          source: frame.contentWindow,
          data: {
            type: "peer-spec/selection",
            id: "select-1",
            action,
            ...(action === "compose"
              ? {
                  draft: { recipient, message: "Check the units.", images: [] },
                  ...(recipient === "agent"
                    ? { context: { label: "Check", instructions: "Review the units." } }
                    : {}),
                }
              : {}),
            path: "card.hello.json",
            revision,
            selection: { start_utf16: 0, end_utf16: 5 },
            ...(context === undefined ? {} : { context }),
          },
        }),
      );
      await Promise.resolve();
    });
    await settle();
  };

  it("reviews only literal HTTPS addresses from the current source before opening the browser", async () => {
    const address = "https://example.org/lesson?q=math";
    const source = [
      address,
      "http://example.org/",
      "https://name:pass@example.org/",
      "file:///home/local",
    ].join(" ");
    mocks.read.mockResolvedValue({ ...viewerSnapshot, source });
    mocks.openExternalLink.mockResolvedValue(undefined);
    const view = mount(element());
    await settle();
    const frame = query(view.container, "iframe.plugin-viewer-frame") as HTMLIFrameElement;
    const request = async (literal: string, revision = "v1") => {
      const start = source.indexOf(literal);
      await act(async () => {
        window.dispatchEvent(
          new MessageEvent("message", {
            source: frame.contentWindow,
            data: {
              type: "peer-spec/selection",
              id: "link",
              action: "openLink",
              revision,
              path: "card.hello.json",
              url: "https://other.example.org/",
              selection: { start_utf16: start, end_utf16: start + literal.length },
            },
          }),
        );
        await Promise.resolve();
      });
      await settle();
    };
    await request(address, "old");
    for (const bad of source.split(" ").slice(1)) await request(bad);
    expect(view.container.querySelector(".viewer-link-dialog")).toBeNull();
    await request(address);
    const dialog = query(view.container, ".viewer-link-dialog");
    expect(dialog.textContent).toContain(address);
    expect(mocks.openExternalLink).not.toHaveBeenCalled();
    act(() => {
      query(dialog, ".dialog-actions button").click();
    });
    expect(mocks.openExternalLink).not.toHaveBeenCalled();
    await request(address);
    act(() => {
      query(view.container, ".viewer-link-dialog .dialog-actions button:last-child").click();
    });
    expect(mocks.openExternalLink).toHaveBeenCalledExactlyOnceWith(address);
    view.unmount();
  });

  it("revokes the frame and its pending draft on disable even when the source revision is unchanged", async () => {
    mocks.read.mockResolvedValueOnce(viewerSnapshot).mockResolvedValue({ ...viewerSnapshot, viewer: null });
    const view = mount(element());
    await settle();
    await sendSelection(view.container, "compose");
    expect(view.container.querySelector(".viewer-draft-dialog")).not.toBeNull();
    await act(async () => {
      cache.apply([{ sequence: 2, kind: { SettingsChanged: { area: "Plugins" } } }]);
      await Promise.resolve();
    });
    await settle();
    expect(view.container.querySelector("iframe.plugin-viewer-frame")).toBeNull();
    expect(view.container.querySelector(".viewer-draft-dialog")).toBeNull();
    expect(mocks.viewerDraft).not.toHaveBeenCalled();
    expect(mocks.start).not.toHaveBeenCalled();
    view.unmount();
  });

  it.each(["agent", "peers"] as const)(
    "publishes a reviewed %s draft once with its audience and message",
    async (recipient) => {
      mocks.shared = true;
      mocks.read.mockResolvedValue(viewerSnapshot);
      const personal = recipient === "agent";
      const prepared: Draft = {
        ...repairDraft,
        revision: 1,
        visibility: personal ? "OnlyMe" : "Everyone",
        body: personal ? "/ask Check the units." : "Check the units.",
        composer_preferences: {
          ...repairDraft.composer_preferences,
          to: personal ? { kind: "own_agent" } : { kind: "chat" },
        },
      };
      mocks.viewerDraft.mockResolvedValue(prepared);
      const view = mount(element());
      await settle();
      await sendSelection(view.container, "compose", "v1", undefined, recipient);
      expect(mocks.viewerDraft).not.toHaveBeenCalled();
      const dialog = query(view.container, ".viewer-draft-dialog");
      expect(dialog.textContent).toContain("Check the units.");
      expect(dialog.textContent).toContain("Hello viewer");
      expect(dialog.textContent).toContain("card.hello.json");
      act(() => {
        query(dialog, ".dialog-actions button:last-child").click();
      });
      await settle();
      expect(mocks.viewerDraft).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({
          owner_only: personal,
          reviewed_body: "Check the units.",
          context: personal ? { label: "Check", instructions: "Review the units." } : null,
        }),
      );
      expect(mocks.start).not.toHaveBeenCalled();
      expect(mocks.visibility).not.toHaveBeenCalled();
      expect(mocks.save).not.toHaveBeenCalled();
      expect(mocks.begin).toHaveBeenCalledWith(prepared, null);
      expect(mocks.openDraft).toHaveBeenCalledWith(prepared.id);
      view.unmount();
    },
  );

  it("keeps the current composer when a different window already has an unsent draft", async () => {
    mocks.read.mockResolvedValue(viewerSnapshot);
    const reason = "Finish or discard your current draft first.";
    mocks.viewerDraft.mockRejectedValueOnce(new Error(reason));
    const view = mount(element());
    await settle();
    const frame = query(view.container, "iframe.plugin-viewer-frame") as HTMLIFrameElement;
    if (!frame.contentWindow) throw new Error("The viewer has no window.");
    const reply = vi.spyOn(frame.contentWindow, "postMessage");
    await sendSelection(view.container, "compose");
    act(() => {
      query(view.container, ".viewer-draft-dialog .dialog-actions button:last-child").click();
    });
    await settle();
    expect(reply).toHaveBeenCalledWith(
      expect.objectContaining({ id: "select-1", error: { message: reason } }),
      "*",
    );
    expect(mocks.start).not.toHaveBeenCalled();
    expect(mocks.save).not.toHaveBeenCalled();
    expect(mocks.begin).not.toHaveBeenCalled();
    expect(mocks.openDraft).not.toHaveBeenCalled();
    view.unmount();
  });

  it("discards an unconfirmed suggestion on cancellation or leaving the reader", async () => {
    mocks.read.mockResolvedValue(viewerSnapshot);
    const view = mount(element());
    await settle();
    await sendSelection(view.container, "compose");
    await act(async () => {
      query(view.container, ".viewer-draft-dialog button").click();
      await Promise.resolve();
    });
    expect(view.container.querySelector(".viewer-draft-dialog")).toBeNull();
    await sendSelection(view.container, "compose");
    mocks.readerMode = "source";
    act(() => {
      view.rerender(element());
    });
    await settle();
    expect(view.container.querySelector(".viewer-draft-dialog")).toBeNull();
    expect(mocks.start).not.toHaveBeenCalled();
    expect(mocks.viewerDraft).not.toHaveBeenCalled();
    expect(mocks.save).not.toHaveBeenCalled();
    view.unmount();
  });

  it("opens an unsent agent draft anchored to the selected source without renderer span resolution", async () => {
    mocks.read.mockResolvedValue(viewerSnapshot);
    const view = mount(element());
    await settle();
    await sendSelection(view.container, "refine");
    expect(mocks.start).toHaveBeenCalledWith("s1", expect.any(String), "card.hello.json", "v1", {
      start_utf16: 0,
      end_utf16: 5,
      kind: "Text",
    });
    expect(mocks.begin).toHaveBeenCalledWith(
      {
        ...repairDraft,
        composer_preferences: { ...repairDraft.composer_preferences, to: { kind: "own_agent" } },
      },
      null,
    );
    expect(mocks.openDraft).toHaveBeenCalledWith(repairDraft.id);
    expect(mocks.resolve).not.toHaveBeenCalled();
    expect(mocks.session).not.toHaveBeenCalled();
    view.unmount();
  });

  it("opens a pointed viewer draft through the core context operation without sending human text", async () => {
    const context = {
      label: "Item · Stock shelf",
      instructions: '[sel=L17 view=list at=120,140 box={"pad":60}]',
    };
    const draft = {
      ...repairDraft,
      body: "",
      viewer_contexts: [{ label: context.label, relative_path: "card.hello.json" }],
      composer_preferences: { ...repairDraft.composer_preferences, to: { kind: "own_agent" } as const },
    };
    mocks.viewerDraft.mockResolvedValue(draft);
    mocks.read.mockResolvedValue(viewerSnapshot);
    const view = mount(element());
    await settle();
    await sendSelection(view.container, "refine", "v1", context);
    expect(mocks.viewerDraft.mock.calls[0]?.[0]).toHaveProperty("draft_id", expect.any(String));
    expect(mocks.viewerDraft).toHaveBeenCalledWith(
      expect.objectContaining({
        specification_id: "s1",
        plugin_id: "hello-viewer",
        relative_path: "card.hello.json",
        expected_revision: "v1",
        selection: { start_utf16: 0, end_utf16: 5, kind: "Text" },
        context,
      }),
    );
    expect(mocks.start).not.toHaveBeenCalled();
    expect(mocks.begin).toHaveBeenCalledWith(draft, null);
    expect(mocks.openDraft).toHaveBeenCalledWith(draft.id);
    expect(draft.body).toBe("");
    view.unmount();
  });

  it("passes the toolbar's agent mode to the viewer without enabling it for read-only documents", async () => {
    mocks.read.mockResolvedValue(viewerSnapshot);
    mocks.pointerMode = "own_agent";
    const view = mount(element());
    await settle();
    const frame = query(view.container, "iframe.plugin-viewer-frame") as HTMLIFrameElement;
    const target = frame.contentWindow;
    if (target === null) throw new Error("The viewer has no window.");
    const reply = vi.spyOn(target, "postMessage");
    act(() => {
      window.dispatchEvent(
        new MessageEvent("message", { source: target, data: { type: "peer-spec/ready" } }),
      );
    });
    expect(reply).toHaveBeenLastCalledWith(expect.objectContaining({ pointerMode: "own_agent" }), "*");
    act(() => {
      window.dispatchEvent(
        new MessageEvent("message", {
          source: target,
          data: {
            type: "peer-spec/pointer-mode",
            path: "card.hello.json",
            revision: "v1",
            mode: null,
          },
        }),
      );
    });
    expect(mocks.mode).toHaveBeenLastCalledWith(null);
    mocks.canComment = false;
    view.rerender(element());
    expect(reply).toHaveBeenLastCalledWith(expect.objectContaining({ pointerMode: null }), "*");
    view.unmount();
  });

  it("inserts a core-created passage reference into the open composer", async () => {
    mocks.openId = "discussion-1";
    mocks.read.mockResolvedValue(viewerSnapshot);
    mocks.passageReference.mockResolvedValue({
      kind: "passage",
      source: "[selected source](peerspec:passage)",
      label: "#selected source",
      name: "selected source",
      title: "selected YAML source",
      path: "card.hello.json",
    });
    const view = mount(element());
    await settle();
    await sendSelection(view.container, "reference");
    expect(mocks.passageReference).toHaveBeenCalledWith("s1", "card.hello.json", "v1", {
      start_utf16: 0,
      end_utf16: 5,
      kind: "Text",
    });
    expect(mocks.insertInOpenComposer).toHaveBeenCalledOnce();
    expect(mocks.start).not.toHaveBeenCalled();
    view.unmount();
  });

  it("refuses stale selections and actions in a read-only reader", async () => {
    mocks.read.mockResolvedValue(viewerSnapshot);
    const view = mount(element());
    await settle();
    await sendSelection(view.container, "refine", "v0");
    expect(mocks.start).not.toHaveBeenCalled();
    view.unmount();
    mocks.canComment = false;
    const readonly = mount(element());
    await settle();
    await sendSelection(readonly.container, "refine");
    expect(mocks.start).not.toHaveBeenCalled();
    readonly.unmount();
  });

  it("does not open an agent draft if commenting becomes unavailable while its anchor is loading", async () => {
    let finishAnchor: ((anchor: null) => void) | undefined;
    mocks.anchor.mockReturnValueOnce(
      new Promise<null>((resolve) => {
        finishAnchor = resolve;
      }),
    );
    mocks.read.mockResolvedValue(viewerSnapshot);
    const view = mount(element());
    await settle();
    await sendSelection(view.container, "refine");
    expect(mocks.start).toHaveBeenCalledOnce();
    expect(mocks.begin).not.toHaveBeenCalled();
    mocks.canComment = false;
    view.rerender(element());
    await act(async () => {
      finishAnchor?.(null);
      await Promise.resolve();
    });
    expect(mocks.begin).not.toHaveBeenCalled();
    expect(mocks.openDraft).not.toHaveBeenCalled();
    expect(mocks.release).toHaveBeenCalledExactlyOnceWith(repairDraft.id, repairDraft.revision);
    view.unmount();
  });

  it("draws the inventory entry's viewer in Read and shows the source in Source", async () => {
    mocks.read.mockResolvedValue(viewerSnapshot);
    const view = mount(element());
    await act(async () => {
      await Promise.resolve();
    });
    expect(view.container.querySelector("iframe.plugin-viewer-frame")).not.toBeNull();
    expect(view.container.querySelector(".source-view")).toBeNull();
    view.unmount();

    mocks.readerMode = "source";
    const source = mount(element());
    await act(async () => {
      await Promise.resolve();
    });
    expect(source.container.querySelector("iframe")).toBeNull();
    expect(source.container.querySelector(".source-view")?.textContent).toBe('{"hello":"world"}');
    source.unmount();
  });
});
