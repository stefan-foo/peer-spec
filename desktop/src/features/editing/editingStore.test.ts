import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import type { ChangeKind, ChangeNotice, EditingActivity } from "../../generated/bindings";
import { activity, job } from "./editingFixtures";
import { type EditingApi, SpecificationEditing } from "./editingStore";

let sequence = 0;
const notice = (kind: ChangeKind): ChangeNotice => ({ sequence: ++sequence, kind });
const editingChanged = (revision: number) =>
  notice({ EditingChanged: { specification_id: "spec", revision } });
const runChanged = (runId: string) => notice({ RunChanged: { run_id: runId, version: 2 } });

/** The host as a queue the test controls: reads return `current`; commands are recorded. */
function host(initial: EditingActivity) {
  const state = { current: initial, reads: 0, delay: Promise.resolve() };
  const unexpected = () => Promise.reject(new Error("not expected"));
  const api: EditingApi = {
    activity: async () => {
      state.reads += 1;
      await state.delay;
      return state.current;
    },
    dispatchFailure: () => Promise.resolve(null),
    saveOptions: unexpected,
    saveAutoAccept: unexpected,
    selectMode: unexpected,
    pause: vi.fn(unexpected),
    resume: vi.fn(unexpected),
    cancel: unexpected,
    nextContext: unexpected,
    retry: vi.fn(unexpected),
    revise: unexpected,
    stop: unexpected,
  };
  return { state, api };
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("SpecificationEditing", () => {
  it("saves and clears approval through its independent command without saving options", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([], { revision: 4 }));
    api.saveOptions = vi.fn(api.saveOptions);
    api.saveAutoAccept = vi.fn((_id: string, value: boolean | null) => {
      state.current = {
        ...state.current,
        revision: state.current.revision + 1,
        automatically_apply_edits: value ?? false,
        automatically_apply_edits_override: value,
      };
      return Promise.resolve(state.current);
    });
    const model = new SpecificationEditing("spec", cache, api);
    const release = model.attach();
    await settled();
    expect(await model.setAutoAccept(true)).toBe(true);
    expect(api.saveAutoAccept).toHaveBeenCalledWith("spec", true, 4);
    expect(await model.setAutoAccept(null)).toBe(true);
    expect(api.saveAutoAccept).toHaveBeenCalledWith("spec", null, 5);
    expect(api.saveOptions).not.toHaveBeenCalled();
    expect(model.getSnapshot().activity?.uses_app_default).toBe(true);
    release();
  });

  it("reads again when the change feed announces an editing change, and not on its own (SCN-250)", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([job("a")], { revision: 1 }));
    const model = new SpecificationEditing("spec", cache, api);
    const release = model.attach();
    await settled();
    expect(model.getSnapshot().activity?.revision).toBe(1);
    expect(state.reads).toBe(1);

    await settled();
    expect(state.reads).toBe(1);

    state.current = activity([job("a"), job("b")], { revision: 2 });
    cache.apply([editingChanged(2)]);
    await settled();
    expect(model.getSnapshot().activity?.jobs).toHaveLength(2);
    expect(state.reads).toBe(2);
    release();
  });

  it("reads again when a run of one of its requests changes, and ignores other runs", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([job("a")]));
    const model = new SpecificationEditing("spec", cache, api);
    const release = model.attach();
    await settled();

    cache.apply([runChanged("someone-else")]);
    await settled();
    expect(state.reads).toBe(1);

    cache.apply([runChanged("a")]);
    await settled();
    expect(state.reads).toBe(2);
    release();
  });

  it("coalesces notices that arrive during a read into one more read", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([job("a")]));
    const model = new SpecificationEditing("spec", cache, api);
    let finish: () => void = () => undefined;
    state.delay = new Promise<void>((resolve) => {
      finish = resolve;
    });
    const release = model.attach();
    cache.apply([editingChanged(2)]);
    cache.apply([editingChanged(3)]);
    cache.apply([editingChanged(4)]);
    state.delay = Promise.resolve();
    finish();
    await settled();
    await settled();
    expect(state.reads).toBe(2);
    release();
  });

  it("stops following the change feed once nothing shows the specification", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([job("a")]));
    const model = new SpecificationEditing("spec", cache, api);
    const release = model.attach();
    await settled();
    release();
    cache.apply([editingChanged(5)]);
    await settled();
    expect(state.reads).toBe(1);
  });

  it("sends the shown revision with a command, shows the core's answer and reads again", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([job("a")], { revision: 4 }));
    vi.mocked(api.pause).mockImplementation(() => {
      state.current = activity([job("a")], { revision: 5, paused: true });
      return Promise.resolve(state.current);
    });
    const model = new SpecificationEditing("spec", cache, api);
    const release = model.attach();
    await settled();

    expect(await model.pause()).toBe(true);
    expect(api.pause).toHaveBeenCalledWith("spec", 4);
    expect(model.getSnapshot().activity?.paused).toBe(true);
    expect(model.getSnapshot().busy).toBe(false);
    release();
  });

  it("shows the core's refusal of a stale revision and reconciles with a read", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([job("a")], { revision: 4 }));
    vi.mocked(api.retry).mockImplementation(() => {
      state.current = activity([job("a")], { revision: 6 });
      return Promise.reject(new Error("Editing activity changed. Refresh and retry the displayed version."));
    });
    const model = new SpecificationEditing("spec", cache, api);
    const release = model.attach();
    await settled();

    expect(await model.retry(job("a", { state: "Failed", can_retry: true }), "retried")).toBe(false);
    expect(api.retry).toHaveBeenCalledWith("a", 1, "retried");
    const view = model.getSnapshot();
    expect(view.commandFailure).toBe("Editing activity changed. Refresh and retry the displayed version.");
    expect(view.activity?.revision).toBe(6);
    release();
  });

  it("skips one failed request through versioned cancellation without resuming the queue", async () => {
    const failed = job("failed", { state: "Failed", version: 7 });
    const waiting = job("next", { queue_position: 1 });
    const { state, api } = host(
      activity([failed, waiting], { paused: true, pause_reason: "RequestFailed", revision: 4 }),
    );
    api.cancel = vi.fn(() => {
      state.current = activity([job("failed", { state: "Skipped", version: 8 }), waiting], {
        paused: true,
        pause_reason: "User",
        revision: 5,
      });
      return Promise.resolve(null);
    });
    const model = new SpecificationEditing("spec", new EntityCache(), api);
    const release = model.attach();
    await settled();
    expect(await model.remove(failed)).toBe(true);
    expect(api.cancel).toHaveBeenCalledExactlyOnceWith("failed", 7);
    expect(api.resume).not.toHaveBeenCalled();
    expect(api.pause).not.toHaveBeenCalled();
    expect(model.getSnapshot().activity).toMatchObject({ paused: true, pause_reason: "User", revision: 5 });
    expect(model.getSnapshot().activity?.jobs[1]).toBe(waiting);
    release();
  });

  it("runs one command at a time", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([job("a")]));
    let release: () => void = () => undefined;
    vi.mocked(api.resume).mockImplementation(async () => {
      await new Promise<void>((resolve) => {
        release = resolve;
      });
      return state.current;
    });
    const model = new SpecificationEditing("spec", cache, api);
    const detach = model.attach();
    await settled();

    const first = model.resume(true);
    expect(await model.resume(true)).toBe(false);
    expect(model.getSnapshot().busy).toBe(true);
    release();
    expect(await first).toBe(true);
    expect(api.resume).toHaveBeenCalledTimes(1);
    detach();
  });

  it("never replaces a snapshot with an older revision", async () => {
    const cache = new EntityCache();
    const { state, api } = host(activity([job("a")], { revision: 7 }));
    const model = new SpecificationEditing("spec", cache, api);
    const release = model.attach();
    await settled();

    state.current = activity([job("a")], { revision: 6, paused: true });
    await model.refresh();
    expect(model.getSnapshot().activity?.revision).toBe(7);
    release();
  });
});
