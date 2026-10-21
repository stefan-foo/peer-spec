# SPEC-024 — Design canvas for HTML documents: proposal

Status: **Superseded by the specification (2026-10-22):** [requirements.md](requirements.md),
[design.md](design.md), [tasks.md](tasks.md). Q6–Q8 are answered there as D14–D16; D17–D23 were added. This file is
kept as the record of D1–D13. Original status: draft proposal (2026-10-15, brought into the repository on
2026-10-18), not authorized, no code. The proposal was
written as an interactive page in the session "HTML document design spec proposal" (15–16 October 2026) and lived
only as a private artifact; its content is copied
unchanged to [design/proposal.html](design/proposal.html) (open in a browser; the demo is interactive). The page is
the proposal; this file summarises it and adds the questions raised since.

This specification is about **visual design** work only. How agents and providers work is
[SPEC-021](../SPEC-021-provider-settings/requirements.md) and
[SPEC-023](../SPEC-023-agent-provider-plugins/requirements.md); the plugin system is
[SPEC-022](../SPEC-022-extensions/requirements.md).

## Goal

Open an HTML design or mock inside a specification, look at it at desktop, tablet and phone sizes or full screen,
and show the agent what you want: select elements, drag blocks where they belong, retype text, draw, and tune the
design's own CSS variables. The agent edits the HTML through the usual proposals, and you review the result
rendered, before and after, side by side.

## Shape (revised 2026-10-21, see D5–D11)

- **Reader, view only by default:** an `.html` file in a specification opens rendered in a separate sandboxed frame
  (not the Markdown renderer), with no tools, like any other document. At the top right of the document bar a
  **split button** has the main action **Design** (enter design mode); its menu holds **Open in browser**, Save as
  standalone HTML and Show source.
- **Design mode:** adds a **design bar** under the document bar, in the reader column only: Select (S), Text (T),
  Tweaks, sizes and full screen. **Done** or Esc returns to view only; marks and drafts survive the switch.
- **Request bar:** marks collect as numbered entries with a note each and go as one message to Chat (a discussion) or
  Agent (an edit through a proposal), the same two modes as the Markdown pointer (there is no Ask). Nothing changes
  until the agent's proposal is accepted. Ctrl+J toggles it.
- **What the agent gets:** each element's source range, path, box and the viewport size, screenshots taken by the
  app window on send, and the message.
- **Review:** change cards render before and after at the same size (side by side, overlay, source), with changed
  elements outlined.
- **Ownership:** core — HTML as a document kind, element anchors, marks as discussion evidence, serving the design
  and its folder assets pinned to a revision, screenshots as evidence; desktop — the sandboxed frame and probe
  script, design bar, request bar, sizes, change-card views, native window snapshot; providers — image input and a
  design skill.
- **Increments (revised, D5–D13):** 1 View (view-only, sizes, full screen, split button, Open in browser, Save as
  standalone HTML), 2 Select (design mode, marks as discussions, Chat/Agent, request bar), 3 Show (Text, Tweaks),
  4 See (screenshots, D9), 5 Review (rendered before/after) with the D12 verification pass, 6 Create ("Design this
  screen"). Move, Draw and state toggles are deferred. The original proposal page still shows the earlier tool set,
  the Comment/Ask/Edit modes and "Open in browser" absent from the file view.

Settled in the proposal: designs may load stylesheets, fonts and scripts from the web and run their own scripts;
only HTML files inside a specification open this way at first; the design bar sits in the reader column left of the
pinned Discussions panel; the request bar can be turned on at any time.

## Decisions recorded with the user (2026-10-18)

| ID | Decision |
|---|---|
| D1 | Every request on a design goes to the agent at first (Q1); direct apply for plain text edits may follow later. |
| D2 | The reusable core parts are built into the app: HTML document kind, element anchors, image evidence, rendered before/after review. Whether the design bar and its tools ship as an official extension is decided after increment 1 (Q4). |
| D3 | Size presets include named devices (Q2). Proposed list, portrait CSS px, from third-party viewport tables (screensize.io, yesviz; vendor sizes not confirmed, re-check before building): iPhone SE 375×667, iPhone 16 393×852, iPhone 17 / 17 Pro / 16 Pro 402×874, iPhone Air 420×912, iPhone 17 Pro Max / 16 Pro Max 440×956, Pixel 10 412×924, Galaxy S26 / S25 360×780, Galaxy S26 Ultra 412×891, iPad mini 744×1133, iPad 11" 820×1180, iPad Pro 11" 834×1210, iPad Pro 13" 1032×1376, Laptop 1280×800, Desktop 1440×900, Full HD 1920×1080; plus Fit width, a custom size and Rotate. Device bezels are not drawn by the size control (in Claude Design, frames are components inside the design). Grouped in a menu so the design bar stays compact. |
| D4 | Network and scripts follow Claude Design and Claude artifacts (Q3; evidence: Anthropic does not document it; an Oct 2024 artifacts CSP capture and community copies of Claude Design's prompt, so treat as best available): the design runs in an opaque-origin frame (scripts allowed, no same-origin, no top navigation, pop-ups or forms) and talks to Peer Spec only through messages; its own inline and project scripts run; external scripts only from pinned CDNs (cdnjs, jsdelivr, unpkg), fonts from Google Fonts, images from the project and `data:`/`blob:`; **no API calls** (`fetch`, XHR, WebSocket, beacons blocked): a design is a mock and shows its loading or empty state against fixtures. Blocked requests show a quiet "N requests blocked" list and are passed to the agent with the next request. This replaces the proposal page's "designs may send data out" suggestion. |

## Decisions recorded with the user (2026-10-21)

| ID | Decision |
|---|---|
| D5 | Entry: view only by default; a top-right split button, main action **Design**, menu with Open in browser, Save as standalone HTML, Show source. Design mode shows the design bar and request bar; Done/Esc leaves it. |
| D6 | First tool set: **Select** (numbered marks with notes), **Text** (retype in place) and **Tweaks** (the design's own CSS variables). Move, Draw and state/theme toggles (dark, hover, reduced motion) are left out of the first release and revisited after real use. Use is simply view only. |
| D7 | **Open in browser** opens the saved file on disk (file://), so only accepted content shows and relative assets work. Outside the app it runs without the D4 sandbox (scripts may call APIs), consistent with the local trust model (SPEC-008 D32); say so in the docs. |
| D8 | The goal is agents inside Peer Spec, so there is no "copy request as prompt". Each mark carries what helps an in-app agent find the rule: element, source range, path, box, viewport and (proposed, confirm) computed styles and accessibility name/role. |
| D9 | Screenshots are supported from design mode's first release: a viewport screenshot with the numbered marks, taken by the app window on send and stored as discussion evidence. Delivery follows what existing apps do: native image input per provider where the provider advertises it (Codex, Claude Code, ACP prompts with image capability), with the evidence file path named in the message as the fallback so every provider behaves the same from the user's view. Re-check each provider's current image support before building. |
| D10 | Marks become anchored discussions (element as the place), listed in the Discussions panel, answerable by the agent. |
| D11 | Request modes are Chat and Agent as in the Markdown pointer (C, A); no Ask. |
| D12 | The agent's result is checked visually. Because the app has no tool channel to agents and providers differ in browser tools, the app does it for all providers alike: after an Agent edit finishes, it renders the workspace copy at the size you were viewing and sends the screenshot back in one bounded follow-up turn ("here is how it looks; fix if wrong"). One pass only, visible in the transcript, switchable off. Review of before/after by the user is unchanged. Confirm whether this is on by default (Q6). |
| D13 | Order (Q5): the whole feature after SPEC-021, view-only included. |

## Open questions

Q1–Q5 are answered by D1–D4 and D13; they stay for the record. Remaining:

| ID | Question | Proposed answer |
|---|---|---|
| Q6 | Is the D12 verification pass on by default, and does it run for every Agent edit or only edits that change style or layout? | On by default for edits to designs only; one pass; a toggle in the request bar. |
| Q7 | Do marks send computed styles and accessibility name/role (D8)? | Yes, only the properties relevant to the element's marked change, to keep requests small. |
| Q8 | "Save as standalone HTML" (inlines the allowed CDN assets, as Claude Design does). | In the first release, from the split-button menu. |

Earlier open items follow.

| ID | Question | Proposed answer |
|---|---|---|
| Q1 | Should small changes (retyped text, a removal) skip the agent and apply directly as a reviewable change? | Not at first; every request goes to the agent, which keeps the markup and CSS clean. Direct apply for text can follow. |
| Q2 | Which sizes are preset? | Desktop 1440 × 900, Tablet 834 × 1194, Mobile 390 × 844, rotate, custom; a design may name its own in a meta tag. |
| Q3 | Can a design's scripts send data out (call an API)? | Allow it, in line with trusting your own repositories (SPEC-008 D32), and say so in the docs. |
| Q4 | (2026-10-18) Built in, or an extension under SPEC-022? It needs deep core support (element anchors, evidence, review cards) but serves a narrower audience than reading and discussions. | Build the core parts (HTML document kind, element anchors, image evidence, rendered review) into the app, since other features reuse them; decide after increment 1 whether the design bar and its tools ship as an official extension. |
| Q5 | (2026-10-18) Where does it sit in the order of work relative to SPEC-021 (provider settings) and SPEC-022 (extensions, GitLab first)? | After SPEC-021; independent of SPEC-022 unless Q4 makes it an extension. |
