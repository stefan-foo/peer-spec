// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { OpenDocumentsProvider } from "../../app/OpenDocuments";
import { mount } from "../../components/mountForTest";
import type { DocumentSnapshot, SpecificationRow } from "../../generated/bindings";
import { DocumentReader } from "./DocumentReader";
import { ReadingPositions } from "./readerState";

const mocks = vi.hoisted(() => ({
  read: vi.fn(),
  register: vi.fn().mockResolvedValue(undefined),
  surface: vi.fn(),
}));
const cache = new EntityCache();
const positions = new ReadingPositions();
vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: () => ({ cache }) }));
vi.mock("../../ipc/documents", () => ({
  readDocument: mocks.read,
  setOpenDocuments: mocks.register,
  describeImage: vi.fn(),
  listDocuments: vi.fn(),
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
vi.mock("./ReaderControls", () => ({
  useReaderControls: () => ({ mode: "read", zoom: 1, positions, find: { open: false }, closeFind: vi.fn() }),
}));
vi.mock("./useDocumentDiscussions", () => ({
  useDocumentDiscussions: () => ({
    anchors: { anchors: new Map(), summaries: new Map(), reload: vi.fn() },
    draftAnchors: new Map(),
    unposted: [],
    reattach: null,
    reveal: null,
    openId: null,
    canComment: false,
    actions: {},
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
          document: { relative_path: "tasks.md", title: "tasks.md", kind: "Markdown", size: 10 },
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
