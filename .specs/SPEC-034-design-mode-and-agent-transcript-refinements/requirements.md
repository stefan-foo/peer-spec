# SPEC-034 — Design mode and agent transcript refinements

Status: **In progress.** Decisions settled with the user on 2026-11-02. The user answered "All recommended" to the
proposal page [design/proposal.html](design/proposal.html). Tasks: [tasks.md](tasks.md). Evidence: [evidence/](evidence/).

## Outcome

This specification fixes the issues the user reported on 2026-11-02 about design mode, agent output, screenshots
and export. It also adds two capabilities:

- you can point at a spot or a box for the agent;
- the agent can show you options in the chat.

## Settled decisions

| ID | Decision | Tasks |
|---|---|---|
| D1 | The split button's mode label reads "Design". Its menu keeps only Open in browser and Version history…. Reveal and source stay in the document "…" menu and the Read/Source control. | T8 |
| D2 | Selecting an element or area opens Discuss (the request composer) at once. The Discuss button with the agent icon is removed. Every other action moves behind one "…" menu in the selection dialog. | T6 |
| D3 | Escape clears a stuck text selection in the design view. Ctrl+A there does not select the app's own text. The floating design chrome cannot be text-selected. | T4 |
| D4 | OpenCode over ACP ends a reasoning step when the stream moves on or the turn ends. Under Full access it reads and searches anywhere except the denied locations. A refused file or web request answers with the agent's reject option. | T1, T12 |
| D5 (P1 A) | When a turn completes, only the agent's **last** message becomes the posted answer. The earlier text segments are kept as plain (non-italic) rows in the work section, in order between the steps, under "Worked for ‹duration›". While the turn runs, interim text shows as today. Stopped and failed turns stay expanded. This applies to OpenCode (both transports), Claude Code and Codex, whose commentary items become these rows. | T1, T2 |
| D6 (P2 A) | The floating "Applied by your agent" bar is removed. While an applied agent change can still be reverted, the design toolbar shows a compact "Applied" chip. Clicking it opens a popover with Revert and Changes. Revert and Changes also stay on the discussion's change card. | T3 |
| D7 (P3 A, revised 2026-11-02) | Peer Spec stops checking designs automatically. The agent gets a **look at design** tool (screen, optional width and height) and calls it when it judges a change visual, not for text-only or trivial edits. The tool comes from **one MCP server that Peer Spec provides to every provider**, following the established pattern for desktop apps that serve tools to agents (for example Figma's desktop MCP server); there are no per-provider mechanisms. The server is local only, scoped to the agent turn, and authorised by a per-turn token. Claude Code, Codex and OpenCode (both transports) receive it through their standard MCP configuration. A call shows inside the turn as one row, "Viewed an image · ‹screen› at W × H", with a thumbnail that opens the picture preview. No Peer Spec message is posted and no second turn starts. The per-request "look again" switch and its preference are removed (the user, 2026-11-02). The tool is offered on specification-discussion turns. Height defaults to the design request's viewport, otherwise 16:10. | T5 |
| D8 (P4 A) | In design mode, A (as in documents) and R both choose pointing: a click drops a numbered pin and a drag draws a box. You can add several, and each one becomes a chip in Discuss. The agent receives, for each: the point or box in page CSS pixels, the viewport size, the element under it, and a cropped picture. The same applies to Mermaid diagrams in documents: a click or drag sends a point or a box, instead of only the whole diagram. | T7 |
| D9 (P5 A) | The design toolbar's Export PNG… becomes an **Export** menu with PNG…, PDF… and Print…. PDF… saves the full page on A4 pages, with the page's own print styles and its backgrounds kept, through a Save dialog. Print… prints only the page, not the app. Documents get the same PDF… and Print… in the document "…" menu. On macOS, where no rendering path exists yet, these entries are disabled with a tooltip. | T9 |
| D10 (P6 A) | The agent can write an options block in its reply. Peer Spec draws it as 2–4 cards, each with a title, one line of text and a sandboxed HTML preview. You pick one or several, or "Something else…", and the choice is sent back as your next message. For larger sets the agent writes an HTML proposal page, and the chat shows a card that opens it in the design view. The agent note teaches the block format. Every provider can use it, because no tool is involved. | T10 |
| D13 | The starters offered with a design selection (such as "Make more variants") stop being a row of buttons below the request field (user, 2026-11-02). While the field is empty, they show inside it as placeholder-style text: muted, one per line, each clickable. Clicking one puts its text into the field as editable content; it is not sent. Typing hides them, as with a placeholder. They are reachable by keyboard. | T6 |

## Out of scope

- The Swift app.
- A macOS rendering path for PDF and print (D9 disables those entries there).
