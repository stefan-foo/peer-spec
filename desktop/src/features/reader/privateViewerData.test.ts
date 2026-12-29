import { beforeEach, expect, it, vi } from "vitest";
import { pluginPrivateState, savePluginPrivateState } from "../../ipc/plugins";
import { PrivateViewerData } from "./privateViewerData";
import { readViewerPrivateState } from "./pluginViewerMessages";

vi.mock("../../ipc/plugins", () => ({ pluginPrivateState: vi.fn(), savePluginPrivateState: vi.fn() }));

const identity = {
  plugin_id: "deck",
  checksum: "installed",
  specification_id: "one",
  path: "work.json",
  revision: "r1",
};
const first = { version: "initial", value: null };

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(pluginPrivateState).mockResolvedValue(first);
});

it("coalesces snapshots against the original record while another document opens", async () => {
  let release!: () => void;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  const original = new PrivateViewerData("scope", identity);
  const writes = vi.mocked(savePluginPrivateState);
  writes
    .mockImplementationOnce(async (_target, _expected, value) => {
      await held;
      return { version: "v2", value };
    })
    .mockResolvedValue({ version: "v3", value: '{"text":"abc"}' });
  await original.read();
  const a = original.autosave('{"text":"a"}');
  const b = original.autosave('{"text":"ab"}');
  const c = original.autosave('{"text":"abc"}');
  expect(writes).toHaveBeenCalledTimes(1);
  const other = new PrivateViewerData("new", { ...identity, specification_id: "two" });
  expect(await other.read()).toEqual(first);
  vi.mocked(pluginPrivateState).mockResolvedValue({ version: "v3", value: '{"text":"abc"}' });
  const reopened = new PrivateViewerData("reopened", identity).read();
  expect(pluginPrivateState).toHaveBeenCalledTimes(2);
  release();
  for (const pending of [a, b, c]) await expect(pending).resolves.toEqual({ version: "v3" });
  expect(writes).toHaveBeenCalledTimes(2);
  expect(writes).toHaveBeenNthCalledWith(1, identity, "initial", '{"text":"a"}');
  expect(writes).toHaveBeenNthCalledWith(2, identity, "v2", '{"text":"abc"}');
  expect((await reopened).value).toBe('{"text":"abc"}');
});

it("requires a successful read after a conflict and never silently switches versions", async () => {
  const handle = new PrivateViewerData("s", identity);
  await expect(handle.autosave("{}")).rejects.toThrow(/Read/);
  await handle.read();
  vi.mocked(savePluginPrivateState)
    .mockRejectedValueOnce(new Error("Newer copy"))
    .mockResolvedValue({ version: "ok", value: "{}" });
  await expect(handle.autosave("{}")).rejects.toThrow(/Newer/);
  await expect(handle.autosave("{}")).rejects.toThrow(/Read/);
  expect(savePluginPrivateState).toHaveBeenCalledTimes(1);
  vi.mocked(pluginPrivateState).mockResolvedValue({ version: "other", value: null });
  await handle.read();
  await handle.autosave("{}");
  expect(savePluginPrivateState).toHaveBeenLastCalledWith(identity, "other", "{}");
});

it("keeps failed saves available on navigation but isolated after reinstalling the same bytes", async () => {
  const old = { ...identity, path: "attempts.json" };
  const original = new PrivateViewerData("old", old);
  await original.read();
  vi.mocked(savePluginPrivateState).mockRejectedValueOnce(new Error("Could not save"));
  await expect(original.autosave('{"work":"private"}')).rejects.toThrow("Could not save");
  const reopened = await new PrivateViewerData("same", old).read();
  expect(reopened.unsaved).toBe('{"work":"private"}');
  const fresh = new PrivateViewerData("new", { ...old, private_installation: "2" });
  expect(await fresh.read()).toEqual(first);
});

it("never accepts a path, guessed version, non-JSON data or a clear as an autosave", () => {
  const request = {
    type: "peer-spec/private-state",
    id: "i",
    scope: "s",
    action: "autosave",
    value: { answer: "x" },
  };
  expect(readViewerPrivateState(request)).toEqual({
    action: "autosave",
    id: "i",
    scope: "s",
    value: '{"answer":"x"}',
  });
  for (const change of [
    { value: [] },
    { value: null },
    { value: { a: undefined } },
    { path: "other" },
    { expected: "other" },
  ]) {
    expect(readViewerPrivateState({ ...request, ...change })).toHaveProperty("error");
  }
});

it.each(["during", "after"])("retains the newest failed edit when reopening %s the save", async (when) => {
  const target = { ...identity, path: when + ".json" };
  const firstHandle = new PrivateViewerData("original", target);
  await firstHandle.read();
  let fail!: (error: Error) => void;
  const held = new Promise<never>((_, reject) => {
    fail = reject;
  });
  vi.mocked(savePluginPrivateState).mockReturnValueOnce(held);
  const pending = firstHandle.autosave('{"text":"A"}');
  expect(firstHandle.autosave('{"text":"AB"}')).toBe(pending);
  const stored = { version: "second", value: '{"text":"other window"}' };
  vi.mocked(pluginPrivateState).mockResolvedValue(stored);
  const other = new PrivateViewerData("new", target);
  const reopening = when === "during" ? other.read() : undefined;
  fail(new Error("Conflict"));
  await expect(pending).rejects.toThrow("Conflict");
  expect(await (reopening ?? other.read())).toEqual({ ...stored, unsaved: '{"text":"AB"}' });
  expect(savePluginPrivateState).toHaveBeenCalledTimes(1);
  for (const change of [{ revision: "r2" }, { checksum: "replacement" }, { specification_id: "elsewhere" }]) {
    const separate = new PrivateViewerData("other", { ...target, ...change });
    expect(await separate.read()).toEqual(stored);
  }
  vi.mocked(pluginPrivateState).mockRejectedValueOnce(new Error("Viewer no longer available"));
  await expect(new PrivateViewerData("revoked", target).read()).rejects.toThrow(/no longer/);
  vi.mocked(savePluginPrivateState).mockResolvedValueOnce({ version: "merged", value: '{"text":"AB"}' });
  await other.autosave('{"text":"AB"}');
  expect(savePluginPrivateState).toHaveBeenLastCalledWith(target, stored.version, '{"text":"AB"}');
  expect(await new PrivateViewerData("next", target).read()).not.toHaveProperty("unsaved");
});
