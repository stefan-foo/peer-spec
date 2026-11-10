import { describe, expect, it, vi } from "vitest";

import type { ChangeKind, ChangeNotice } from "../generated/bindings";
import { EntityCache, entityKeys, noticeEffect } from "./entityCache";

let sequence = 0;
function notice(kind: ChangeKind): ChangeNotice {
  sequence += 1;
  return { sequence, kind };
}

const catalogChanged = (generation: number) => notice({ CatalogChanged: { generation } });

it("refreshes pending app captures after permission changes and removals", () => {
  const cache = new EntityCache();
  const changed = vi.fn();
  const other = vi.fn();
  cache.subscribe(entityKeys.appViews, changed);
  cache.subscribe(entityKeys.run("other"), other);
  cache.apply([notice({ AppViewRequested: { request_id: "capture" } })]);
  expect(changed).toHaveBeenCalledOnce();
  expect(other).not.toHaveBeenCalled();
});

describe("a share change", () => {
  it("makes the sharing of that specification stale and no other", () => {
    const cache = new EntityCache();
    const changed = vi.fn();
    const other = vi.fn();
    cache.subscribe(entityKeys.sharing("s1"), changed);
    cache.subscribe(entityKeys.sharing("s2"), other);
    cache.apply([notice({ ShareChanged: { specification_id: "s1" } })]);
    expect(changed).toHaveBeenCalledOnce();
    expect(other).not.toHaveBeenCalled();
  });
});

describe("a presence change", () => {
  it("makes only the presence of that specification stale, not its sharing", () => {
    const cache = new EntityCache();
    const presence = vi.fn();
    const sharing = vi.fn();
    const other = vi.fn();
    cache.subscribe(entityKeys.presence("s1"), presence);
    cache.subscribe(entityKeys.sharing("s1"), sharing);
    cache.subscribe(entityKeys.presence("s2"), other);
    cache.apply([notice({ PresenceChanged: { specification_id: "s1", version: 4 } })]);
    expect(presence).toHaveBeenCalledOnce();
    expect(sharing).not.toHaveBeenCalled();
    expect(other).not.toHaveBeenCalled();
  });

  it("leaves the window's join requests alone, which every share change marks once per batch", () => {
    const cache = new EntityCache();
    const requests = vi.fn();
    cache.subscribe(entityKeys.joinRequests, requests);
    cache.apply([notice({ PresenceChanged: { specification_id: "s1", version: 5 } })]);
    expect(requests).not.toHaveBeenCalled();
    cache.apply([
      notice({ ShareChanged: { specification_id: "s1" } }),
      notice({ ShareChanged: { specification_id: "s2" } }),
    ]);
    expect(requests).toHaveBeenCalledOnce();
  });
});

describe("EntityCache", () => {
  it("refreshes only the changed specification's document list, coalescing a notice batch", () => {
    const cache = new EntityCache();
    const active = vi.fn();
    const other = vi.fn();
    cache.subscribe(entityKeys.documents("s1"), active);
    cache.subscribe(entityKeys.documents("s2"), other);
    cache.apply([
      notice({ DocumentChanged: { specification_id: "s1", relative_path: "tasks.md", revision: "r2" } }),
      notice({ DocumentChanged: { specification_id: "s1", relative_path: "design.md", revision: "r3" } }),
    ]);
    expect(active).toHaveBeenCalledOnce();
    expect(other).not.toHaveBeenCalled();
    cache.apply([notice("Resync")]);
    expect(active).toHaveBeenCalledTimes(2);
    expect(other).toHaveBeenCalledOnce();
  });
  it("marks a snapshot stale when a newer version is announced and notifies its subscribers", () => {
    const cache = new EntityCache();
    cache.store(entityKeys.catalog, "v3", 3, cache.requestToken());
    let calls = 0;
    cache.subscribe(entityKeys.catalog, () => (calls += 1));

    cache.apply([catalogChanged(4)]);

    expect(cache.read(entityKeys.catalog)?.stale).toBe(true);
    expect(calls).toBe(1);
  });

  it("tells discussion lists about any discussion change, including one they hold no entry for", () => {
    const cache = new EntityCache();
    let lists = 0;
    let others = 0;
    cache.subscribe(entityKeys.conversations, () => (lists += 1));
    cache.subscribe(entityKeys.conversation("other"), () => (others += 1));

    cache.apply([notice({ ConversationChanged: { conversation_id: "new", version: 1 } })]);

    expect(lists).toBe(1);
    expect(others).toBe(0);
  });

  it("tells a view that reads its own snapshot and holds no entry when its discussion changed", () => {
    const cache = new EntityCache();
    let transcript = 0;
    let other = 0;
    cache.subscribe(entityKeys.conversation("c1"), () => (transcript += 1));
    cache.subscribe(entityKeys.conversation("c2"), () => (other += 1));

    cache.apply([notice({ ConversationChanged: { conversation_id: "c1", version: 7 } })]);

    expect(transcript).toBe(1);
    expect(other).toBe(0);
  });

  it("ignores a notice for a version the snapshot already includes", () => {
    const cache = new EntityCache();
    cache.store(entityKeys.catalog, "v5", 5, cache.requestToken());
    let calls = 0;
    cache.subscribe(entityKeys.catalog, () => (calls += 1));

    cache.apply([catalogChanged(5), catalogChanged(4)]);

    expect(cache.read(entityKeys.catalog)?.stale).toBe(false);
    expect(calls).toBe(0);
  });

  it("stores a snapshot that arrives after a newer announcement as stale", () => {
    const cache = new EntityCache();
    const token = cache.requestToken();
    cache.apply([catalogChanged(7)]);

    cache.store(entityKeys.catalog, "v6", 6, token);

    expect(cache.read(entityKeys.catalog)?.stale).toBe(true);
  });

  it("keeps the newer snapshot when an older response arrives late", () => {
    const cache = new EntityCache();
    cache.store(entityKeys.catalog, "v8", 8, cache.requestToken());

    expect(cache.store(entityKeys.catalog, "v7", 7, cache.requestToken())).toBe(false);
    expect(cache.read(entityKeys.catalog)?.value).toBe("v8");
  });

  it("makes every entry stale on resync, including loads still in flight", () => {
    const cache = new EntityCache();
    cache.store(entityKeys.catalog, "catalog", 1, cache.requestToken());
    const conversation = entityKeys.conversation("c1");
    cache.store(conversation, "messages", 2, cache.requestToken());
    const inFlight = cache.requestToken();
    const notified: string[] = [];
    cache.subscribe(entityKeys.catalog, () => notified.push("catalog"));
    cache.subscribe(conversation, () => notified.push("conversation"));
    cache.subscribe(entityKeys.run("r1"), () => notified.push("run"));

    cache.apply([notice("Resync")]);

    expect(cache.read(entityKeys.catalog)?.stale).toBe(true);
    expect(cache.read(conversation)?.stale).toBe(true);
    expect(notified.sort()).toEqual(["catalog", "conversation", "run"]);
    cache.store(entityKeys.run("r1"), "run", 1, inFlight);
    expect(cache.read(entityKeys.run("r1"))?.stale).toBe(true);
    cache.store(entityKeys.run("r1"), "run", 1, cache.requestToken());
    expect(cache.read(entityKeys.run("r1"))?.stale).toBe(false);
  });

  it("compares document revisions by equality", () => {
    const cache = new EntityCache();
    const key = entityKeys.document("s1", "requirements.md");
    cache.store(key, "text", "sha-a", cache.requestToken());

    cache.apply([
      notice({
        DocumentChanged: { specification_id: "s1", relative_path: "requirements.md", revision: "sha-a" },
      }),
    ]);
    expect(cache.read(key)?.stale).toBe(false);

    cache.apply([
      notice({
        DocumentChanged: { specification_id: "s1", relative_path: "requirements.md", revision: "sha-b" },
      }),
    ]);
    expect(cache.read(key)?.stale).toBe(true);
  });

  it("invalidates an unversioned entity on every notice", () => {
    const cache = new EntityCache();
    const key = entityKeys.recovery("s1");
    cache.store(key, "blockers", 0, cache.requestToken());

    cache.apply([notice({ RecoveryChanged: { specification_id: "s1" } })]);

    expect(cache.read(key)?.stale).toBe(true);
  });

  it("wakes only the views of the settings area that was saved", () => {
    const cache = new EntityCache();
    const agent = vi.fn();
    const presentation = vi.fn();
    cache.subscribe(entityKeys.settings("Agent"), agent);
    cache.subscribe(entityKeys.settings("Presentation"), presentation);

    cache.apply([notice({ SettingsChanged: { area: "Agent" } })]);

    expect(agent).toHaveBeenCalledTimes(1);
    expect(presentation).not.toHaveBeenCalled();
  });

  it("shows every batch of notices to an observer, until it unsubscribes", () => {
    const cache = new EntityCache();
    const seen: number[] = [];
    const stop = cache.observeNotices((notices) => seen.push(notices.length));

    cache.apply([notice({ RunChanged: { run_id: "r1", version: 2 } }), catalogChanged(1)]);
    stop();
    cache.apply([catalogChanged(2)]);

    expect(seen).toEqual([2]);
  });

  it("stops notifying after unsubscribe", () => {
    const cache = new EntityCache();
    cache.store(entityKeys.catalog, "v1", 1, cache.requestToken());
    let calls = 0;
    const unsubscribe = cache.subscribe(entityKeys.catalog, () => (calls += 1));
    unsubscribe();

    cache.apply([catalogChanged(2)]);

    expect(calls).toBe(0);
  });
});

describe("noticeEffect", () => {
  it("leaves operation settlements to the calls that started them", () => {
    expect(noticeEffect({ OperationSettled: { operation_id: "op", outcome: "Succeeded" } })).toEqual({
      kind: "none",
    });
  });

  it("keeps one entity per provider's account limits", () => {
    expect(noticeEffect({ ProviderLimitsChanged: { provider: "claude" } })).toEqual({
      kind: "entity",
      key: entityKeys.providerLimits("claude"),
      version: null,
    });
    expect(entityKeys.providerLimits("codex")).not.toBe(entityKeys.providerLimits("claude"));
  });

  it("makes the discussion lists re-read when what a discussion needs changed", () => {
    expect(noticeEffect({ DiscussionGroupChanged: { project_id: null, specification_id: "s" } })).toEqual({
      kind: "entity",
      key: entityKeys.conversations,
      version: null,
    });
  });
});
