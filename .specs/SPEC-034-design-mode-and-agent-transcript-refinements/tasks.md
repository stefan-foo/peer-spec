# SPEC-034 tasks

Status: **In progress.** Decisions D1–D12 settled on 2026-11-02 ([requirements.md](requirements.md)); the user approved every recommended proposal.

| Task | Issue reported | Kind | State |
|---|---|---|---|
| T1 | **Agent output from OpenCode looks like thinking.** With Claude through OpenCode, every interim text segment between tool calls shows as an italic "In progress" row in the process section, and the rows stay "In progress". Compare with how T3 Code shows OpenCode output (normal messages, or collapsed behind "Working"), then fix. | Proposal first (display); bug (stuck status) | D4 done on `spec034/core`; D5 in lane fold |
| T2 | **Interim text glued to the final answer.** The final message began "Now check the variant.I refined the living room…": a segment was joined without a break. | Bug | D5, lane fold |
| T3 | **"Applied by your agent · Revert · Changes" pill cannot be dismissed.** It floats over the design page after an applied proposal, and its text can be selected. | Bug (dismissal); proposal first if its placement changes | D3 part in lane ui; D6 lane design-2 (after ui) |
| T4 | **Whole-document selection cannot be cleared** in the design view. | Bug | Lane ui |
| T5 | **Screenshot verification is bloated.** Today Peer Spec posts "How it looks at W × H" as a message and the agent answers it. Instead the agent asks for a screenshot when it needs one (not for every simple change), and the transcript shows a compact "Viewed an image" row with a small thumbnail that opens full size, as Claude Code and Codex do. Research how other frontend harnesses verify UI. | Proposal first | D7, lane look (after fold) |
| T6 | **Selecting an element opens Discuss directly.** Other options move behind a "…" menu; the "discuss with AI" icon button is removed. | Clear | Lane ui |
| T7 | **Point and region picking in the design view, as on Mermaid diagrams.** Press A to select a region or simply click a point; the agent receives where the user clicked so it can change the right place. | Proposal first (interaction details) | D8, lane design-2 (after ui) |
| T8 | **Design view menu cleanup.** The mode is named just "Design"; "Reveal design file" becomes the platform's "Show in File Explorer" (Finder on macOS); "Show source" is removed (Read/Source already exists); no option appears twice (Reveal in Explorer is also behind "…"). | Clear | Lane ui |
| T9 | **Export the page as PDF (and print).** An Export button that saves the rendered design page as a PDF to send to people; printing the HTML page as well. | Proposal first (placement, options) | D9 done on `spec034/export` |
| T10 | **Agents can present proposals.** When asked "give me 3 proposals for a button design", the agent shows the options in the chat (like Claude Code's option previews) instead of file before/after diffs; larger proposals become an HTML page of options. | Proposal first | D10, lane options (after fold) |
| T12 | **The agent could not read a path the user named.** Through OpenCode, reads of an explicitly named project folder were declined. Find why under the access level used and fix (check against commit 83fff127, "Full access reads anywhere"). | Bug | D4 done on `spec034/core` |
| T14 | **Docs, real-window checks, review.** Feature docs for every changed behavior, e2e scenarios, `/csimplify` and `/code-review --fix`, merged and pushed. | Close-out | Last |

## Lanes

Each lane is its own worktree branched from `feature/SPEC-034-design-mode-and-agent-transcript-refinements`. There is
one writer per set of files.

1. **core** (`spec034/core`, done): T1 thought ends, T12.
2. **ui** (`spec034/ui`): T4, T6, T8 and the T3 `user-select` part. Owns `desktop/src/features/design/*` and
   `renderer/design/probe.js` until it merges.
4. **fold** (`spec034/fold`, from `spec034/core`): T1 and T2 under D5. Owns the providers' final-answer selection, the
   work-step kinds and `transcriptMarkup.ts` with the work CSS.
5. **export** (`spec034/export`): T9. Owns the host `design_capture` PDF and print commands, `DesignBar` export and the
   document `ViewMenu` entries.
6. **design-2** (after ui merges): T3 (D6) and T7 (D8), including the Mermaid point and box in `renderer/renderer.js`.
7. **look** (after fold merges): T5 (D7).
8. **options** (after fold merges): T10 (D10).
9. **close-out**: T14.

Before each merge: `/csimplify` and `/code-review --fix` over the combined diff, then the focused checks again.

Working rule (standing, 2026-11-02): for any redesign the report leaves unclear, show proposals first; implement only
the ones approved.

## Close-out (2026-11-03)

| Task | State |
|---|---|
| T1–T4, T6–T13 | Done and merged into the feature branch. |
| T5 | Moved to [SPEC-035](../SPEC-035-agent-access-and-tools/requirements.md) D7: one Peer Spec MCP server with `look_at_design`. The look-again machinery stays until then. |
| T14 | Validation done: see [evidence/validation-2026-11-03.md](evidence/validation-2026-11-03.md). |

**Notes:**

- Thought and commentary rows now render Markdown, which supersedes SPEC-026 D12 ("plain prose"). The separate React
  `WorkLine` view still shows plain text.
- **Open:**
  - Points and areas are kept in frame-viewport CSS pixels, not page pixels as D8 says. If the design scrolls between
    pointing and sending, the pin and close-up refer to the old position, while the reported element stays correct.
  - `design-screenshot` fails with a colour sample of [0,0,0] against [27,28,31]. It was already failing before this
    work.
  - The Export menu has been seen only in the dark theme at a wide window; light theme and compact width are not checked.
  - macOS is not validated.
