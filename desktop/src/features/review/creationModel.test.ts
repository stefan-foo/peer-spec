import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import type {
  CreationProposalDetail,
  CreationProposalFile,
  CreationProposalStatus,
  CreationProposalSummary,
  DocumentEntry,
} from "../../generated/bindings";
import {
  createdSpecificationDocument,
  creationFileItems,
  creationProposer,
  revisionNumbers,
} from "./creationModel";
import { type CreationApi, CreationStore } from "./creationStore";

function summary(
  proposalId: string,
  predecessorId: string | null,
  status: CreationProposalStatus = "Pending",
): CreationProposalSummary {
  return {
    ordinal: 1,
    proposal_id: proposalId,
    predecessor_id: predecessorId,
    conversation_id: "c1",
    project_id: "project",
    run_id: `run-${proposalId}`,
    rationale: "Specify exports",
    title: "Exports",
    root: "specs",
    folder: "Exports",
    group_digest: "digest",
    after_message_id: null,
    status,
    specification_id: status === "Created" ? "spec" : null,
    decided_at: null,
  };
}

function file(relativePath: string, markdown = true): CreationProposalFile {
  return {
    relative_path: relativePath,
    source: "# Text\n",
    html: markdown ? "<h1>Text</h1>" : null,
    revision: "r",
  };
}

function detail(row: CreationProposalSummary): CreationProposalDetail {
  return { summary: row, status: row.status, files: [file("requirements.md")], plan: null, diagnostic: null };
}

describe("creation proposal presentation", () => {
  it("numbers revisions along their predecessors and starts again after a decided chain", () => {
    const rows = [summary("a", null, "Superseded"), summary("b", "a", "Rejected"), summary("c", null)];
    expect([...revisionNumbers(rows)]).toEqual([
      ["a", 1],
      ["b", 2],
      ["c", 1],
    ]);
  });

  it("groups proposed files like the document switcher: conventional first, folders as sections, other files last", () => {
    const items = creationFileItems([
      file("adrs/ADR-001.md"),
      file("design.md"),
      file("notes.txt", false),
      file("requirements.md"),
      file("adrs/ADR-002.md"),
    ]);
    expect(items).toEqual([
      { path: "requirements.md", label: "requirements.md", heading: null },
      { path: "design.md", label: "design.md", heading: null },
      { path: "adrs/ADR-001.md", label: "ADR-001.md", heading: "adrs/" },
      { path: "adrs/ADR-002.md", label: "ADR-002.md", heading: null },
      { path: "notes.txt", label: "notes.txt", heading: "Other files" },
    ]);
  });

  it("opens requirements.md after creation, else the first Markdown file of the inventory", () => {
    const entry = (relativePath: string, kind: DocumentEntry["kind"] = "Markdown"): DocumentEntry => ({
      relative_path: relativePath,
      title: relativePath,
      kind,
      size: 1,
      viewer: null,
    });
    expect(createdSpecificationDocument([entry("design.md"), entry("requirements.md")])).toBe(
      "requirements.md",
    );
    expect(createdSpecificationDocument([entry("notes.txt", "SourceText"), entry("adrs/ADR-001.md")])).toBe(
      "adrs/ADR-001.md",
    );
    expect(createdSpecificationDocument([entry("notes.txt", "SourceText")])).toBeNull();
  });
});

describe("a discussion's creation proposals", () => {
  it("follows only its own CreationProposalChanged notices and reads a detail again when its status changed", async () => {
    let rows = [summary("a", null)];
    const api: CreationApi = {
      list: vi.fn(() => Promise.resolve(rows)),
      read: vi.fn((id: string) => {
        const row = rows.find((candidate) => candidate.proposal_id === id);
        return row === undefined ? Promise.reject(new Error("gone")) : Promise.resolve(detail(row));
      }),
    };
    const cache = new EntityCache();
    const store = new CreationStore(cache, api).of("c1");
    const release = store.attach();
    await vi.waitFor(() => {
      expect(store.getSnapshot().rows).toHaveLength(1);
    });
    store.want("a");
    await vi.waitFor(() => {
      expect(store.getSnapshot().details.get("a")?.status).toBe("Pending");
    });

    // Another discussion's notice reads nothing.
    cache.apply([
      { sequence: 1, kind: { CreationProposalChanged: { conversation_id: "c2", proposal_id: "x" } } },
    ]);
    expect(api.list).toHaveBeenCalledTimes(1);

    // A revision supersedes the first proposal: the list and the superseded detail are read again.
    rows = [summary("a", null, "Superseded"), summary("b", "a")];
    cache.apply([
      { sequence: 2, kind: { CreationProposalChanged: { conversation_id: "c1", proposal_id: "b" } } },
    ]);
    await vi.waitFor(() => {
      expect(store.getSnapshot().details.get("a")?.status).toBe("Superseded");
    });
    expect(store.getSnapshot().rows.map((row) => row.proposal_id)).toEqual(["a", "b"]);
    expect(api.read).toHaveBeenCalledTimes(2);
    release();
  });

  it("keeps a failed list read visible instead of an empty list", async () => {
    const api: CreationApi = {
      list: vi.fn(() => Promise.reject(new Error("Storage is unavailable."))),
      read: vi.fn(),
    };
    const store = new CreationStore(new EntityCache(), api).of("c1");
    const release = store.attach();
    await vi.waitFor(() => {
      expect(store.getSnapshot().loadFailure).toBe("Storage is unavailable.");
    });
    release();
  });
});

describe("creationProposer", () => {
  it("names another person's agent and leaves this person's own run unnamed", () => {
    expect(creationProposer(summary("a", null))).toBeNull();
    const local = summary("b", null);
    const published: CreationProposalSummary = {
      ordinal: local.ordinal,
      proposal_id: local.proposal_id,
      predecessor_id: local.predecessor_id,
      conversation_id: local.conversation_id,
      project_id: local.project_id,
      rationale: local.rationale,
      title: local.title,
      root: local.root,
      folder: local.folder,
      group_digest: local.group_digest,
      after_message_id: local.after_message_id,
      status: local.status,
      specification_id: local.specification_id,
      decided_at: local.decided_at,
      publication: {
        person_id: "ana",
        person_label: "Ana",
        agent_provider: "claude",
        agent_model: "sonnet",
        session: "session",
        operation: "operation",
      },
    };
    expect(creationProposer(published)).toBe("Agent · Ana's agent");
  });
});
