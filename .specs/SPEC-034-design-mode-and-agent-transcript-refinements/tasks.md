# SPEC-034 tasks

Status: **Intake (2026-11-02).** Every issue the user reported on 2026-11-02, recorded so that all of them are fixed
before this specification closes. Investigation is done (see `evidence/`). The open decisions are on the proposal page, [design/proposal.html](design/proposal.html) (P1–P8). Items
marked **Proposal first** change the app's design in a way the report does not settle: they get options on the
proposal page and are implemented only after the user approves them. The other items are fixed directly.

| Task | Issue reported | Kind | State |
|---|---|---|---|
| T1 | **Agent output from OpenCode looks like thinking.** With Claude through OpenCode, every interim text segment between tool calls shows as an italic "In progress" row in the process section, and the rows stay "In progress". Compare with how T3 Code shows OpenCode output (normal messages, or collapsed behind "Working"), then fix. | Proposal first (display); bug (stuck status) | Thought rows ending: in progress (lane core). Display: waiting on P1 |
| T2 | **Interim text glued to the final answer.** The final message began "Now check the variant.I refined the living room…": a segment was joined without a break. | Bug | Waiting on P1 |
| T3 | **"Applied by your agent · Revert · Changes" pill cannot be dismissed.** It floats over the design page after an applied proposal, and its text can be selected. | Bug (dismissal); proposal first if its placement changes | `user-select: none`: in progress (lane ui). Bar: waiting on P2 |
| T4 | **Whole-document selection cannot be cleared** in the design view. | Bug | In progress (lane ui) |
| T5 | **Screenshot verification is bloated.** Today Peer Spec posts "How it looks at W × H" as a message and the agent answers it. Instead the agent asks for a screenshot when it needs one (not for every simple change), and the transcript shows a compact "Viewed an image" row with a small thumbnail that opens full size, as Claude Code and Codex do. Research how other frontend harnesses verify UI. | Proposal first | Waiting on P3 |
| T6 | **Selecting an element opens Discuss directly.** Other options move behind a "…" menu; the "discuss with AI" icon button is removed. | Clear | In progress (lane ui) |
| T7 | **Point and region picking in the design view, as on Mermaid diagrams.** Press A to select a region or simply click a point; the agent receives where the user clicked so it can change the right place. | Proposal first (interaction details) | Waiting on P4 |
| T8 | **Design view menu cleanup.** The mode is named just "Design"; "Reveal design file" becomes the platform's "Show in File Explorer" (Finder on macOS); "Show source" is removed (Read/Source already exists); no option appears twice (Reveal in Explorer is also behind "…"). | Clear | In progress (lane ui) |
| T9 | **Export the page as PDF (and print).** An Export button that saves the rendered design page as a PDF to send to people; printing the HTML page as well. | Proposal first (placement, options) | Waiting on P5 |
| T10 | **Agents can present proposals.** When asked "give me 3 proposals for a button design", the agent shows the options in the chat (like Claude Code's option previews) instead of file before/after diffs; larger proposals become an HTML page of options. | Proposal first | Waiting on P6 |
| T12 | **The agent could not read a path the user named.** Through OpenCode, reads of an explicitly named project folder were declined. Find why under the access level used and fix (check against commit 83fff127, "Full access reads anywhere"). | Bug | In progress (lane core) |
| T14 | **Docs, real-window checks, review.** Feature docs for every changed behavior, e2e scenarios, `/csimplify` and `/code-review --fix`, merged and pushed. | Close-out | Open |

Working rule (standing, 2026-11-02): for any redesign the report leaves unclear, show proposals first; implement only
the ones approved.
