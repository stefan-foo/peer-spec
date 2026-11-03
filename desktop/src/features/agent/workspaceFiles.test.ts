import { describe, expect, it } from "vitest";

import type { AgentRun, ExcludedReason } from "../../generated/bindings";
import { discardedText, excludedReasonText, workspaceResult } from "./workspaceFiles";

function run(extra: Partial<AgentRun>): AgentRun {
  return extra as AgentRun;
}

describe("the files a turn left out", () => {
  it("states every reason in the words of the run result", () => {
    const reasons: Record<Exclude<ExcludedReason, { OutsideSpecification: unknown }>, string> = {
      Link: "Left out: links are not collected",
      NotText: "Left out: only text files are collected",
      TooLarge: "Left out: larger than 2 MiB",
      SkippedFolder: "Left out: this folder is never collected",
      InvalidPath: "Left out: this name cannot be used in a specification",
      Unreadable: "Left out: this entry could not be read",
      FileFolderSwap: "Left out: a file and a folder swapped places",
      OutsideCreationFolder: "Left out: outside the specification folder",
    };
    for (const [reason, text] of Object.entries(reasons)) {
      expect(excludedReasonText(reason as keyof typeof reasons)).toBe(text);
    }
  });

  it("lists excluded and discarded files together and shows nothing for a clean turn", () => {
    expect(workspaceResult(run({ excluded_files: [], discarded_files: [], workspace_notes: [] }))).toBeNull();
    expect(workspaceResult(run({}))).toBeNull();
    const result = workspaceResult(
      run({
        excluded_files: [{ relative_path: "photo.png", reason: "NotText" }],
        discarded_files: ["scratch.md"],
        workspace_notes: [{ kind: "Accepted", proposal_id: "p1", paths: ["a.md"] }],
      }),
    );
    expect(result?.files).toEqual([
      { path: "photo.png", reason: "Left out: only text files are collected" },
      { path: "scratch.md", reason: discardedText },
    ]);
    // Notes that only inform the agent's next instructions are not shown.
    expect(result?.notices).toEqual([]);
  });

  it("leaves a file changed outside the specification to its turn change's card", () => {
    expect(
      workspaceResult(
        run({
          excluded_files: [{ relative_path: "src/main.rs", reason: { OutsideSpecification: "Modified" } }],
        }),
      ),
    ).toBeNull();
  });

  it("warns about a recreated copy and about files that were not carried over", () => {
    const result = workspaceResult(
      run({
        workspace_notes: [
          { kind: "Recreated" },
          { kind: "NotReapplied", proposal_id: "p1", blocking: ["design.md"], skipped: ["tasks.md"] },
        ],
      }),
    );
    expect(result?.notices.map((notice) => notice.text)).toEqual([
      "The agent’s copy was missing and was made again; earlier unreviewed edits in it are lost",
      "Not carried over: design.md changed in the specification",
      "Not carried over because another file could not be: tasks.md",
    ]);
  });
});
