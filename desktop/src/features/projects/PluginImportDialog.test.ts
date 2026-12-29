// @vitest-environment happy-dom
// @vitest-environment-options {"settings":{"enableIframePageLoading":true}}
import { act, createElement as h } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { type Mounted, click, mount, pressKey, queryOf } from "../../components/mountForTest";
import type {
  CreationPlan,
  DocumentSnapshot,
  PluginImporter,
  ProjectRow,
  SpecificationRow,
} from "../../generated/bindings";
import { importPluginDocument, pluginImportSource, savePluginResource } from "../../ipc/plugins";
import { previewCreation } from "../../ipc/projects";
import { currentImportProject, PluginImportDialog } from "./PluginImportDialog";

vi.mock("../../theme/useResolvedTheme", () => ({ useResolvedTheme: () => "light" }));
vi.mock("../../ipc/plugins", () => ({
  pluginViewerUrl: () => "about:blank",
  importPluginDocument: vi.fn(),
  pluginImportSource: vi.fn(),
  savePluginResource: vi.fn(),
}));
vi.mock("../../ipc/projects", () => ({ previewCreation: vi.fn() }));

const importer: PluginImporter = {
  plugin_id: "cards",
  plugin_name: "Cards",
  checksum: "hash",
  entry: "import.html",
  file: "Deck.cards.json",
  label: "Import cards",
  private_state: true,
};
const spec: SpecificationRow = {
  id: "s",
  project_id: "p",
  title: "First",
  relative_path: "Sets/First",
  path: "/work/Sets/First",
  available: true,
  modified_at: null,
  last_activity_at: null,
};
const project: ProjectRow = {
  id: "p",
  label: "Project",
  path: "/work",
  roots: ["Sets"],
  specifications: [spec],
  warnings: [],
  catalog_generation: 1,
  trust: "Trusted",
  design_system: null,
};
const viewer = {
  plugin_id: importer.plugin_id,
  plugin_name: importer.plugin_name,
  checksum: importer.checksum,
  entry: "read.html",
  requests: false,
  edits: false,
};
const snapshot: DocumentSnapshot = {
  specification_id: spec.id,
  relative_path: importer.file,
  source: "{}",
  html: "",
  revision: "first",
  outline: [],
  source_spans: [],
  viewer,
};
const fileDigest = "3b9c358f36f0a31b6ad3e14f309c7cf198ac9246e8316f9ce543d5b19ac02b80";
const preview = {
  type: "peer-spec/import-preview",
  result: { source: '{"count":1}', summary: "One new card" },
};
const ready = { type: "peer-spec/ready" };
const cancel = { type: "peer-spec/import-cancel" };
const close = vi.fn();
const done = vi.fn();
let view: Mounted;

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(previewCreation).mockResolvedValue({
    plan_id: "plan",
    destination: "/work/Sets/Second",
    parents_to_create: [],
  });
  vi.mocked(pluginImportSource).mockImplementation((_, __, id) =>
    Promise.resolve(id === null ? null : snapshot),
  );
  vi.mocked(importPluginDocument).mockResolvedValue(spec);
});
afterEach(() => {
  view.unmount();
  vi.restoreAllMocks();
});

function button(label: string): HTMLButtonElement {
  const item = Array.from(view.container.querySelectorAll("button")).find(
    (element) => element.textContent === label,
  );
  if (!item) throw new Error("Missing action " + label);
  return item;
}

function post(source: Window, data: unknown) {
  act(() => {
    window.dispatchEvent(new MessageEvent("message", { source, data }));
  });
}

function dialog(initialId: string | null, row = project, active = importer) {
  return h(PluginImportDialog, {
    project: row,
    importer: active,
    initialId,
    onClose: close,
    onImported: done,
  });
}

function openDestination(initialId: string | null, active = importer) {
  view = mount(dialog(initialId, project, active));
  expect(view.container.querySelector("iframe")).toBeNull();
  if (initialId === null) {
    expect(view.container.querySelector('select[aria-label="Location"]')).toBeNull();
    const input = queryOf(view.container, "input", HTMLInputElement);
    act(() => {
      Reflect.set(HTMLInputElement.prototype, "value", "Second", input);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  }
}

async function choose(initialId: string | null, active = importer) {
  openDestination(initialId, active);
  await act(async () => {
    button("Continue").click();
    await Promise.resolve();
  });
  expect(pluginImportSource).not.toHaveBeenCalled();
  const frame = queryOf(view.container, "iframe", HTMLIFrameElement);
  expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
  const sender = frame.contentWindow;
  if (!sender) throw new Error("Missing import page");
  const reply = vi.spyOn(sender, "postMessage");
  const start = async () => {
    const count = reply.mock.calls.length;
    await act(async () => {
      post(sender, ready);
      await Promise.resolve();
    });
    const message: unknown = reply.mock.calls[count]?.[0];
    if (
      typeof message !== "object" ||
      !message ||
      !("session" in message) ||
      typeof message.session !== "string"
    ) {
      throw new Error("No import session started");
    }
    return message.session;
  };
  return { frame, sender, reply, start };
}

function delayedSource() {
  let finish!: (document: DocumentSnapshot) => void;
  const result = new Promise<DocumentSnapshot>((resolve) => {
    finish = resolve;
  });
  vi.mocked(pluginImportSource).mockReturnValueOnce(result);
  return async () => {
    await act(async () => {
      finish({ ...snapshot, source: '{"old":true}' });
      await result;
    });
  };
}

async function confirmImport() {
  await act(async () => {
    button("Import").click();
    await Promise.resolve();
  });
}

it("authorizes a new folder at ready and imports only reviewed bytes after a distinct focus step", async () => {
  const { frame, sender, reply, start } = await choose(null);
  expect(previewCreation).toHaveBeenCalledWith("p", "Sets", "Second");
  post(window, ready);
  post(sender, preview);
  expect(button("Review import").disabled).toBe(true);
  expect(pluginImportSource).not.toHaveBeenCalled();
  const session = await start();
  expect(pluginImportSource).toHaveBeenCalledExactlyOnceWith("p", importer, null);
  expect(reply).toHaveBeenCalledWith(
    {
      type: "peer-spec/import",
      version: 1,
      appearance: "light",
      title: "Second",
      source: null,
      maxBytes: 2097152,
      session,
    },
    "*",
  );
  post(window, { ...preview, session });
  post(sender, preview);
  post(sender, { ...preview, session: "wrong" });
  expect(button("Review import").disabled).toBe(true);
  post(sender, { ...preview, session });
  const review = button("Review import");
  review.focus();
  click(review);
  expect(review.isConnected).toBe(false);
  const summary = queryOf(view.container, ".import-summary", HTMLDivElement);
  expect(document.activeElement).toBe(summary);
  expect(pressKey(summary, "Enter", { repeat: true }).defaultPrevented).toBe(true);
  expect(importPluginDocument).not.toHaveBeenCalled();
  post(sender, { ...preview, session, result: { source: "{}", summary: "Different document" } });
  post(sender, { ...cancel, session });
  expect(close).not.toHaveBeenCalled();
  expect(summary.textContent).toBe("One new card");
  expect(frame.isConnected).toBe(true);
  await confirmImport();
  expect(importPluginDocument).toHaveBeenCalledExactlyOnceWith({
    project_id: "p",
    importer,
    source: preview.result.source,
    destination: { kind: "New", root: "Sets", folder: "Second", plan_id: "plan" },
  });
  expect(done).toHaveBeenCalledWith(spec);
});

it("freezes a reviewed update and its revision even if the page reloads behind it", async () => {
  const { sender, reply, start } = await choose(spec.id);
  const session = await start();
  expect(pluginImportSource).toHaveBeenCalledExactlyOnceWith("p", importer, spec.id);
  expect(reply).toHaveBeenCalledWith(expect.objectContaining({ title: "First", source: "{}", session }), "*");
  post(sender, { ...preview, session });
  click(button("Review import"));
  vi.mocked(pluginImportSource).mockResolvedValueOnce({ ...snapshot, revision: "second" });
  const next = await start();
  expect(next).not.toBe(session);
  post(sender, { ...preview, session: next, result: { source: "{}", summary: "A different version" } });
  await confirmImport();
  expect(importPluginDocument).toHaveBeenCalledExactlyOnceWith({
    project_id: project.id,
    importer,
    source: preview.result.source,
    destination: { kind: "Existing", specification_id: spec.id, revision: "first" },
  });
});

it("drops a superseded source read and rejects stale previews and cancellation after Back", async () => {
  const { frame, sender, reply, start } = await choose(spec.id);
  const original = await start();
  post(sender, { ...preview, session: original });
  click(button("Review import"));
  const finish = delayedSource();
  post(sender, ready);
  click(button("Back"));
  expect(document.activeElement).toBe(frame);
  expect(button("Review import").disabled).toBe(true);
  vi.mocked(pluginImportSource).mockResolvedValueOnce({ ...snapshot, revision: "current" });
  const current = await start();
  await finish();
  expect(reply).toHaveBeenCalledTimes(2);
  post(sender, { ...preview, session: original });
  post(sender, { ...cancel, session: original });
  expect(close).not.toHaveBeenCalled();
  expect(button("Review import").disabled).toBe(true);
  post(sender, { ...preview, session: current });
  click(button("Review import"));
  await confirmImport();
  expect(importPluginDocument).toHaveBeenCalledWith(
    expect.objectContaining({
      destination: { kind: "Existing", specification_id: spec.id, revision: "current" },
    }),
  );
});

it("does not post a late document to a closed or abandoned import page", async () => {
  const { sender, reply } = await choose(spec.id);
  const finish = delayedSource();
  post(sender, ready);
  click(button("Back"));
  expect(view.container.querySelector("iframe")).toBeNull();
  expect(document.activeElement).toBe(view.container.querySelector('select[aria-label="Destination"]'));
  await finish();
  expect(reply).not.toHaveBeenCalled();
  expect(importPluginDocument).not.toHaveBeenCalled();
});

it("drops a late folder plan if the original project root disappears", async () => {
  openDestination(null);
  let finish!: (plan: CreationPlan) => void;
  const plan = new Promise<CreationPlan>((resolve) => {
    finish = resolve;
  });
  vi.mocked(previewCreation).mockReturnValueOnce(plan);
  click(button("Continue"));
  view.rerender(dialog(null, { ...project, roots: ["Other"] }));
  await act(async () => {
    finish({ plan_id: "old", destination: "/work/Sets/Second", parents_to_create: [] });
    await plan;
  });
  expect(view.container.querySelector("iframe")).toBeNull();
  expect(view.container.textContent).toContain("no longer available");
  expect(pluginImportSource).not.toHaveBeenCalled();
});

it("ignores a removed target while authorizing the import frame", async () => {
  const { sender, reply } = await choose(spec.id);
  const finish = delayedSource();
  post(sender, ready);
  view.rerender(dialog(spec.id, { ...project, specifications: [] }));
  await finish();
  expect(reply).not.toHaveBeenCalled();
  expect(view.container.querySelector("iframe")).toBeNull();
  expect(view.container.textContent).toContain("no longer available");
});

it("withdraws invalid and cleared results and honors Escape from the current visible page only", async () => {
  const { sender, start } = await choose(null);
  const session = await start();
  for (const result of [
    null,
    { summary: "Invalid", source: "[]" },
    { summary: "", source: "{}" },
    { summary: "Too large", source: JSON.stringify({ text: "č".repeat(1_050_000) }) },
  ]) {
    post(sender, { ...preview, session });
    expect(button("Review import").disabled).toBe(false);
    post(sender, { ...preview, session, result });
    expect(button("Review import").disabled).toBe(true);
  }
  post(window, { ...cancel, session });
  post(sender, cancel);
  expect(close).not.toHaveBeenCalled();
  post(sender, { ...cancel, session });
  expect(close).toHaveBeenCalledOnce();
  expect(importPluginDocument).not.toHaveBeenCalled();
});

it("cancels host review with Escape without importing", async () => {
  const { sender, start } = await choose(null);
  post(sender, { ...preview, session: await start() });
  click(button("Review import"));
  pressKey(button("Import"), "Escape");
  expect(close).toHaveBeenCalledOnce();
  expect(importPluginDocument).not.toHaveBeenCalled();
});

it.each([
  { viewer: null },
  { viewer: { ...viewer, checksum: "other" } },
  { viewer: { ...viewer, plugin_id: "other" } },
  { relative_path: "Other.cards.json" },
  { specification_id: "other" },
  { revision: "" },
])("withholds an existing document if the active grant or target mismatches %o", async (change) => {
  const { sender, reply } = await choose(spec.id);
  vi.mocked(pluginImportSource).mockResolvedValueOnce({ ...snapshot, ...change });
  await act(async () => {
    post(sender, ready);
    await Promise.resolve();
  });
  expect(reply).not.toHaveBeenCalled();
  expect(view.container.textContent).toContain("Choose a folder");
  expect(button("Review import").disabled).toBe(true);
});

it("rejects a document returned for a new folder and reports revoked permission after reload", async () => {
  const { sender, reply } = await choose(null);
  vi.mocked(pluginImportSource).mockResolvedValueOnce(snapshot);
  await act(async () => {
    post(sender, ready);
    await Promise.resolve();
  });
  expect(view.container.textContent).toContain("destination changed");
  vi.mocked(pluginImportSource).mockRejectedValueOnce(new Error("The project is no longer trusted."));
  await act(async () => {
    post(sender, ready);
    await Promise.resolve();
  });
  expect(reply).not.toHaveBeenCalled();
  expect(view.container.textContent).toContain("no longer trusted");
  expect(button("Review import").disabled).toBe(true);
});

it("keeps an unchanged grant through refresh and removes an untrusted project or replaced importer", async () => {
  const { sender, start } = await choose(spec.id);
  const session = await start();
  const refreshed = { ...project, label: "Renamed" };
  expect(currentImportProject([refreshed], [{ ...importer }], project.id, importer)).toBe(refreshed);
  view.rerender(dialog(spec.id, refreshed));
  post(sender, { ...preview, session });
  expect(button("Review import").disabled).toBe(false);
  expect(pluginImportSource).toHaveBeenCalledTimes(1);
  expect(
    currentImportProject([{ ...project, trust: "Untrusted" }], [importer], project.id, importer),
  ).toBeUndefined();
  expect(currentImportProject([project], [], project.id, importer)).toBeUndefined();
  expect(
    currentImportProject([project], [{ ...importer, checksum: "replacement" }], project.id, importer),
  ).toBeUndefined();
  expect(
    currentImportProject([project], [{ ...importer, entry: "different.html" }], project.id, importer),
  ).toBeUndefined();
  expect(
    currentImportProject([project], [{ ...importer, private_installation: "next" }], project.id, importer),
  ).toBeUndefined();
  expect(currentImportProject([], [importer], project.id, importer)).toBeUndefined();
});

it("requires a complete digest string before publishing a document with local copies", async () => {
  const { sender, start } = await choose(null);
  const session = await start();
  const files = [{ digest: fileDigest, bytes: new Blob(["file"]) }];
  const label = '"' + fileDigest;
  for (const [source, accepted] of [
    [JSON.stringify({ label }), false],
    [JSON.stringify({ label, hash: fileDigest }), true],
  ] as const) {
    post(sender, { ...preview, session, result: { ...preview.result, source, files } });
    expect(button("Review import").disabled).toBe(!accepted);
  }
  expect(importPluginDocument).not.toHaveBeenCalled();
});

it("keeps verified file copies local and retries only those after a failure", async () => {
  const { sender, start } = await choose(null);
  const session = await start();
  const digest = fileDigest;
  const source = JSON.stringify({ hash: digest });
  const bytes = new Blob(["file"]);
  const result = { ...preview.result, source, files: [{ digest, bytes }] };
  post(sender, { ...preview, session, result: { ...result, source: "{}" } });
  expect(button("Review import").disabled).toBe(true);
  post(sender, { ...preview, session, result });
  click(button("Review import"));
  expect(view.container.textContent).toContain("on this device only");
  vi.mocked(pluginImportSource).mockResolvedValue({
    ...snapshot,
    source,
    viewer: { ...viewer, private_state: true },
  });
  vi.mocked(savePluginResource)
    .mockRejectedValueOnce(new Error("Local quota reached"))
    .mockResolvedValue(undefined);
  await confirmImport();
  expect(view.container.textContent).toContain("Document imported");
  expect(done).not.toHaveBeenCalled();
  expect(savePluginResource).toHaveBeenCalledExactlyOnceWith(
    {
      specification_id: spec.id,
      path: importer.file,
      revision: "first",
      plugin_id: importer.plugin_id,
      checksum: importer.checksum,
    },
    digest,
    bytes,
  );
  await act(async () => {
    button("Retry local files").click();
    await Promise.resolve();
  });
  expect(importPluginDocument).toHaveBeenCalledTimes(1);
  expect(savePluginResource).toHaveBeenCalledTimes(2);
  expect(done).toHaveBeenCalledExactlyOnceWith(spec);
});

it("refuses to carry originals into a new installation of the same package", async () => {
  const { sender, start } = await choose(null);
  const session = await start();
  const source = JSON.stringify({ digest: fileDigest });
  const files = [{ digest: fileDigest, bytes: new Blob(["file"]) }];
  post(sender, { ...preview, session, result: { ...preview.result, source, files } });
  click(button("Review import"));
  vi.mocked(pluginImportSource).mockResolvedValueOnce({
    ...snapshot,
    source,
    viewer: { ...viewer, private_state: true, private_installation: "next" },
  });
  await confirmImport();
  await vi.waitFor(() => {
    expect(view.container.textContent).toContain("local file permissions changed");
  });
  expect(savePluginResource).not.toHaveBeenCalled();
  expect(done).not.toHaveBeenCalled();
});

it("abandons copies when the dialog closes while the document is being published", async () => {
  const { sender, start } = await choose(null);
  const session = await start();
  const source = JSON.stringify({ digest: fileDigest });
  const files = [{ digest: fileDigest, bytes: new Blob(["file"]) }];
  post(sender, { ...preview, session, result: { ...preview.result, source, files } });
  click(button("Review import"));
  let finish!: (row: SpecificationRow) => void;
  const published = new Promise<SpecificationRow>((resolve) => {
    finish = resolve;
  });
  vi.mocked(importPluginDocument).mockReturnValueOnce(published);
  await confirmImport();
  await vi.waitFor(() => {
    expect(importPluginDocument).toHaveBeenCalledOnce();
  });
  view.rerender(h("div"));
  finish(spec);
  await published;
  expect(pluginImportSource).toHaveBeenCalledTimes(1);
  expect(savePluginResource).not.toHaveBeenCalled();
  expect(done).not.toHaveBeenCalled();
});

it("refuses a resource copy if the published document already changed", async () => {
  const { sender, start } = await choose(null);
  const session = await start();
  const digest = fileDigest;
  const result = {
    ...preview.result,
    source: JSON.stringify({ digest }),
    files: [{ digest, bytes: new Blob(["file"]) }],
  };
  post(sender, { ...preview, session, result });
  click(button("Review import"));
  await confirmImport();
  expect(savePluginResource).not.toHaveBeenCalled();
  expect(view.container.textContent).toContain("Document imported");
  click(button("Open document"));
  expect(done).toHaveBeenCalledExactlyOnceWith(spec);
});

it("prevents a document-only importer from promising local files", async () => {
  const current = { ...importer, private_state: false };
  const { sender, start } = await choose(null, current);
  const session = await start();
  const result = {
    ...preview.result,
    source: JSON.stringify({ hash: fileDigest }),
    files: [{ digest: fileDigest, bytes: new Blob(["file"]) }],
  };
  post(sender, { ...preview, session, result });
  expect(button("Review import").disabled).toBe(true);
  expect(importPluginDocument).not.toHaveBeenCalled();
  post(sender, { ...preview, session });
  expect(button("Review import").disabled).toBe(false);
  expect(currentImportProject([project], [current], project.id, importer)).toBeUndefined();
});

it("rejects mismatched bytes before publishing anything", async () => {
  const { sender, start } = await choose(null);
  const session = await start();
  const result = {
    ...preview.result,
    source: JSON.stringify({ hash: fileDigest }),
    files: [{ digest: fileDigest, bytes: new Blob(["wrong"]) }],
  };
  post(sender, { ...preview, session, result });
  click(button("Review import"));
  await confirmImport();
  await vi.waitFor(() => {
    expect(view.container.textContent).toContain("does not match");
  });
  expect(importPluginDocument).not.toHaveBeenCalled();
  expect(savePluginResource).not.toHaveBeenCalled();
});

it.each(["while copying files", "after a copy failure"])(
  "recognizes the loss of a newly catalogued folder %s",
  async (when) => {
    const { sender, start } = await choose(null);
    const session = await start();
    const created = {
      ...spec,
      id: "second",
      title: "Second",
      path: "/work/Sets/Second",
      relative_path: "Sets/Second",
    };
    const source = JSON.stringify({ digest: fileDigest });
    const files = [{ digest: fileDigest, bytes: new Blob(["file"]) }];
    post(sender, { ...preview, session, result: { ...preview.result, source, files } });
    click(button("Review import"));
    vi.mocked(importPluginDocument).mockResolvedValueOnce(created);
    vi.mocked(pluginImportSource).mockResolvedValueOnce({
      ...snapshot,
      specification_id: created.id,
      source,
      viewer: { ...viewer, private_state: true },
    });
    let release!: () => void;
    const copying = new Promise<void>((resolve) => {
      release = resolve;
    });
    vi.mocked(savePluginResource).mockImplementationOnce(async () => {
      await copying;
      throw new Error("File unavailable");
    });
    await confirmImport();
    await vi.waitFor(() => {
      expect(savePluginResource).toHaveBeenCalledOnce();
    });
    const finish = async () => {
      await act(async () => {
        release();
        await copying;
      });
    };
    if (when === "after a copy failure") {
      await finish();
      expect(button("Retry local files").disabled).toBe(false);
    }
    view.rerender(dialog(null, { ...project, specifications: [spec, created] }));
    view.rerender(dialog(null, project));
    if (when === "while copying files") await finish();
    expect(view.container.textContent).toContain("no longer available");
    expect(button("Retry local files").disabled).toBe(true);
    click(button("Close"));
    expect(close).toHaveBeenCalledOnce();
    expect(done).not.toHaveBeenCalled();
    expect(importPluginDocument).toHaveBeenCalledOnce();
  },
);

it("does not offer another destination or open a stale row after partial publication", async () => {
  const { sender, start } = await choose(spec.id);
  const session = await start();
  const result = {
    ...preview.result,
    source: JSON.stringify({ hash: fileDigest }),
    files: [{ digest: fileDigest, bytes: new Blob(["file"]) }],
  };
  post(sender, { ...preview, session, result });
  click(button("Review import"));
  await confirmImport();
  await vi.waitFor(() => {
    expect(view.container.textContent).toContain("Document imported");
  });
  view.rerender(dialog(spec.id, { ...project, specifications: [] }));
  expect(button("Retry local files").disabled).toBe(true);
  expect(view.container.textContent).toContain("no longer available");
  expect(view.container.textContent).not.toContain("Continue");
  click(button("Close"));
  expect(close).toHaveBeenCalledOnce();
  expect(done).not.toHaveBeenCalled();
  expect(importPluginDocument).toHaveBeenCalledOnce();
});
