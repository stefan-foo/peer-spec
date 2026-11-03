# Specifications

The board of everything specified, proposed or only imagined for Peer Spec, grouped by what it needs next. Statuses
were checked against `main`, the code and the end-to-end scenarios on 2026-10-16 and updated on 2026-10-19.
Each specification keeps `requirements.md`, `design.md`, `tasks.md`, and where needed `adrs/`, `gwt.yaml`,
`design/` (visual proposals) and `evidence/`. Removed history lives in git.

The primary application is the Tauri desktop app (`desktop/`, SPEC-008). The Swift macOS app and
`crates/peer-spec-ffi` are frozen and not updated for core changes. IDs are never reused or renumbered (SPEC-003 to
SPEC-006 were merged or renumbered into SPEC-002 and SPEC-007 to SPEC-010 on 2026-10-05). Next free IDs: REQ-265,
SCN-598.

## Decide next

What is waiting on you, in a suggested order. Each line names the decision, not the work.

| # | Item | What it needs from you |
|---|---|---|
| 1 | [SPEC-022](SPEC-022-extensions/requirements.md) Extensions | First build done 2026-10-26 (install from file, Extensions settings, sandboxed viewers, program extensions). Next: the signed catalog. |
| 2 | [SPEC-017](SPEC-017-code-review/proposal.md) GitLab review | First extension. Answer its section 9 decisions after SPEC-022; then requirements. |
| 3 | [SPEC-020](SPEC-020-agent-conversation-model/requirements.md) T6 | Approve or reject Q1 (merge at apply time, conflict card, retire Agent mode). |
| 4a | [SPEC-028](SPEC-028-remote-reach-and-mobile/requirements.md) Remote reach and mobile | Answer Q1–Q14 (who runs the relay, Android or iOS first, may the phone accept changes, dependencies); then design and tasks; then authorize I1. |
| 4c | [SPEC-029](SPEC-029-git-find-and-check-out/requirements.md) Git, version 1: find and check out | T1 (core read facts) done 2026-10-24. Answer Q1–Q3, then authorize T2. Commit and push and the rest are version 2 (design in `desktop/design/git-final-2026-10-24.md`). |
| 4d | [SPEC-030](SPEC-030-git-save-share-and-review-changes/requirements.md) Git, version 2: save, send and review changes | Drafted 2026-10-24 (requirements, design, tasks, 2 ADRs). After SPEC-029. Answer Q1–Q6 (hooks environment, identity, remote, single-file specifications, reset past pushed commits, hooks for other commands); approve the hooks rule change (ADR-001); then authorize T1. |
| 6 | [SPEC-023](SPEC-023-agent-provider-plugins/requirements.md) ACP providers | Decisions settled (D1–D9). Next: design and tasks; after SPEC-022. |
| 7 | [SPEC-019](SPEC-019-guest-change-cards/requirements.md) Guest change cards | Re-specify on SPEC-020's card format, or drop. |
| 8 | [SPEC-013](SPEC-013-desktop-updater/requirements.md) Installer and updater | Implemented on Windows 2026-11-02 without hosting. Choose a host and set the feed URL (Q1); keep or replace the generated updater key (Q2). |
| 9 | [SPEC-011](SPEC-011-macos-interface-alignment/requirements.md) macOS alignment | Re-scope for Tauri or drop. |

## Open questions

Every question still waiting on you (2026-10-18), with the proposed answer. The specification named first holds the
full text; answering here is enough, the answers are then recorded there.

| Where | Question | Proposed answer |
|---|---|---|
| [SPEC-020](SPEC-020-agent-conversation-model/requirements.md) Q1 | Approve D7: every agent run works on a private copy, finished changes merge with the current version (different places apply as one change, overlaps show a conflict card), and the Agent mode setting is retired or reduced? | Approve. |
| [SPEC-017](SPEC-017-code-review/proposal.md) Q1 | GitLab plugin uses `glab` for login and network access? | Yes. |
| SPEC-017 Q2 | Pending comments stored as GitLab draft notes, with *Comment now* for single comments? | Yes. |
| SPEC-017 Q3 | Merge requests list shows only MRs that change specification files by default, with a switch for all? | Yes. |
| SPEC-017 Q4 | Comment on an unchanged paragraph: post it on the file with the lines quoted, or block it? | Post on the file, with a warning in the composer. |
| SPEC-017 Q5 | Own MR: GitLab threads in the same Discussions panel with a source switch? | Same panel. |
| SPEC-017 Q6 | MR data kept as a refreshable cache, no new tables beyond settings and links? | Yes. |
| SPEC-017 Q7 | Minimum self-managed GitLab version (draft notes availability)? | Which version does your company instance run? |
| SPEC-017 Q8 | Navigator wording *Pull requests* (*Merge requests* when only GitLab is installed)? | Yes. |
| SPEC-017 Q9 | Only signed plugin packages, or any package after showing its checksum? | Answered by SPEC-022 D3: signed catalog plus install from file after a "not verified" confirmation. |
| [SPEC-019](SPEC-019-guest-change-cards/requirements.md) | Re-specify guest change cards on SPEC-020's card format, or drop them? | Re-specify after SPEC-020 T6. |
| [SPEC-013](SPEC-013-desktop-updater/requirements.md) Q1 | Hosting for the update feed (and the SPEC-022 catalog): a public releases-only GitHub repository, object storage or a web server? No longer blocks: the feed URL is a build setting. | Decide with the first public release. |
| SPEC-013 Q2 | Keep the updater key generated on 2026-11-02 in `%USERPROFILE%\.peerspec-release\`, or replace it with a password-protected, backed-up key before the first public release? | Replace before the first public release. |
| SPEC-013 Q3 | Once updates exist, does the 14-day rule for high and critical Chromium fixes apply again? | Yes. |
| [SPEC-011](SPEC-011-macos-interface-alignment/requirements.md) | Re-scope macOS interface alignment for the Tauri app, or drop it? | Drop; fold any still-wanted items into the Tauri app's own specifications. |

## In progress

| ID | Specification | Done | Left |
|---|---|---|---|
| [SPEC-008](SPEC-008-tauri-desktop/requirements.md) | Tauri desktop app | Windows app and unsigned installer. | Linux platform module, signing, macOS and Linux packages, legal review. |
| [SPEC-009](SPEC-009-lan-collaboration/requirements.md) | LAN collaboration | Host, guest, replica, share, trust on `main`. | Physical-computer and five-person validation, macOS and Linux. |
| [SPEC-010](SPEC-010-claude-code-provider/requirements.md) | Claude Code provider | Increments 1–2. | Question forms, skills, refinement, compaction, reconciliation, cross-provider seeding. |
| [SPEC-012](SPEC-012-session-context-provider-usage/requirements.md) | Session context and provider usage | Increment 1 (T1–T12). | Compact now, worker context, real-provider verification (T13). |
| [SPEC-020](SPEC-020-agent-conversation-model/requirements.md) | Agent conversation model | T1–T5, T7. | T6, waiting on Q1. |
| [SPEC-035](SPEC-035-agent-access-and-tools/tasks.md) | Agent access and tools | T1–T14 done and validated 2026-11-03: one Access choice, in-place edits with Undo, change review, one MCP server, simplifications. | Known limits in requirements D5; design-screenshot colour sample; macOS. |
| [SPEC-034](SPEC-034-design-mode-and-agent-transcript-refinements/tasks.md) | Design mode and agent transcript refinements | T1–T4, T6–T14 done and validated 2026-11-03. | T5 moved to SPEC-035; scroll offset of points; design-screenshot colour sample; macOS. |
| [SPEC-013](SPEC-013-desktop-updater/requirements.md) | Desktop installer and updater | Windows: signed update feed from the release script, update checks, Install and restart through the quit flow, uninstall. | Hosting (Q1); macOS and Linux unvalidated. |

## Ready or drafted, not authorized

| ID | Specification | What it delivers | State |
|---|---|---|---|
| [SPEC-022](SPEC-022-extensions/requirements.md) | Extensions | One plugin system: program plugins and view plugins, official catalog and install from file, an Extensions page; only edge features are extensions. | First build implemented 2026-10-26. |
| [SPEC-023](SPEC-023-agent-provider-plugins/requirements.md) | Agent providers as plugins | Any ACP agent (OpenCode, Goose, Gemini CLI, local models through them) as a provider; "Less protected" where no OS sandbox exists; registry install from the start. | Draft; decisions settled 2026-10-18. |
| [SPEC-017](SPEC-017-code-review/proposal.md) | Code review via plugins | Pull and merge request review through code-host plugins, GitLab first. | Proposal; first SPEC-022 extension. |
| [SPEC-028](SPEC-028-remote-reach-and-mobile/requirements.md) | Remote reach and mobile | A stateless relay that forwards SPEC-009's end-to-end encrypted session, so a paired phone reaches your own computer from anywhere (no account, no stored content, computer must be on); a minimal mobile app to browse and read specifications, write prompts to your agent and see it work; later, shared specifications over the same relay. | Draft proposal 2026-10-22; Q1–Q14 open; no design or tasks yet. |
| [SPEC-019](SPEC-019-guest-change-cards/requirements.md) | Guest change cards | Guests see the host's change cards read-only. | Draft; predates SPEC-020's card format. |
| [SPEC-011](SPEC-011-macos-interface-alignment/requirements.md) | macOS interface alignment | Toolbar, menu bar, Settings navigation, VoiceOver for the Swift app. | Draft; targets the frozen Swift app. |

## Implemented

| ID | Specification | What it delivered | Notes |
|---|---|---|---|
| [SPEC-033](SPEC-033-message-reply-and-side-chat/requirements.md) | Reply to an excerpt and side chats | Selecting text in a posted message offers Reply (an excerpt chip with a note in the message box, sent as a quote card linked to its source) and Start a side chat (a saved discussion linked to the excerpt, forking the parent's provider session or starting from its transcript), shown as a floating card, a margin column or stacked; shared over LAN (protocol minor 1). | 2026-11-01 on Windows. Not run: macOS, a real-provider side chat (Codex and Claude Code), resizing the card by drag, the stacked form. |
| [SPEC-002](SPEC-002-agent-editing-coordination/requirements.md) | Agent editing coordination | Editing modes, durable editing queue, clean merge, overlap reconciliation. | 2026-10-03 to 06; Tauri offers a subset. |
| [SPEC-007](SPEC-007-core-foundations/requirements.md) | Core foundations | Baseline store, data directory, execution lanes, change feed, recoverable operations, shared renderer. | Open: T2.10 performance budgets, T6.3 parity ledger. |
| [SPEC-014](SPEC-014-chat-first-discussions/requirements.md) | Chat-first discussions | Home inbox and bell, project discussions, creation proposals. | 2026-10-09; layout superseded by SPEC-015, T11 by SPEC-016. |
| [SPEC-015](SPEC-015-desktop-app-redesign/requirements.md) | Desktop app redesign | Three-pane shell, Discussions panel, comment anywhere, Settings page, overview track. | Not built: contributor auto-accept, some prototype details. Settings structure revised by SPEC-021. |
| [SPEC-016](SPEC-016-agent-workspace/requirements.md) | Agent workspace | Private agent copy, byte-derived proposals, Revert, Claude Code commands, Steer now. | 2026-10-14. |
| [SPEC-018](SPEC-018-people-and-agents/requirements.md) | People and agents | Join requests, presence, private discussions, cooking/typing, requests to another person's agent, change cards, `#` references. | 2026-10-15. Prototype: [desktop/design/people-and-agents](../desktop/design/people-and-agents/index.html). |
| [SPEC-021](SPEC-021-provider-settings/requirements.md) | Provider settings | Settings split into Providers, Models and Agent (with Prompts); sign-in state and method per provider with Codex sign-in in the app; models grouped by provider; a model menu that keeps its size; Claude Code models discovered from the program; protection per provider. | 2026-10-19 on Windows. Not run: macOS, a real Codex browser sign-in end to end. |
| [SPEC-024](SPEC-024-design-canvas/requirements.md) | Design canvas | HTML designs and `.canvas` app boards (JSON Canvas) in the reader, view only by default; Design mode: click anything and the comment box opens there with design tools at its side; several places per request, direct edits applied at once with undo and a limited local history, pictures, results kept, discarded or retried in place, variations, Play through flows, arranging, a project design system (components section); the app shows the agent its result once; rendered review. | 2026-10-26 on Windows. Deferred: standalone HTML export (T1.7), "Screens using it" (T7.3), Start a design system (T7.4); Match, Sketch, Hand, resize and guest direct edits not in this release (D58–D61). Not run: macOS, Linux capture and focus. Variations on canvas results not wired; canvas results outline whole screens. |
| [SPEC-026](SPEC-026-agent-harness-revision/requirements.md) | Agent harness revision | Plain Markdown answers with a short trailer for titles and up to three suggested replies, a `new-specification` folder, instruction updates reaching running conversations, Claude Code questions, web switches with logged searches, only changed input per turn, other agents' answers delivered, Windows commands off by default, one Claude Code process per conversation, plain reasoning, answers rendered as Markdown while they stream, model and provider switch warnings. | 2026-10-19 on Windows. Not run: macOS; the Claude question hook only against fake-claude. |

## Frozen

| ID | Specification | Notes |
|---|---|---|
| [SPEC-001](SPEC-001-local-macos-workbench/requirements.md) | Local macOS workbench | v1 on the shared core; M5 never delivered (replaced by SPEC-016); Swift app frozen. |

## Proposals and prototypes outside specifications

| Document | What it is | State |
|---|---|---|
| [desktop/design/queue-proposal.md](../desktop/design/queue-proposal.md) | Agent request queue improvements. | Open idea (SPEC-020 lists a request queue as later). |
| [desktop/design/ux-ideas-2026-10-08.md](../desktop/design/ux-ideas-2026-10-08.md) | UX brainstorm beyond Swift parity. | Partly adopted by SPEC-015 and later; the rest open. |
| [desktop/design/v1-redesign](../desktop/design/v1-redesign/proposal.md) | V1 product and UI refinement with prototype. | Adopted as SPEC-015. |
| [desktop/design/settings-proposal.md](../desktop/design/settings-proposal.md) | First desktop Settings structure. | Implemented; revised by SPEC-021. |
| [desktop/design/discussions-direction.md](../desktop/design/discussions-direction.md), [experience-direction](../desktop/design/experience-direction-2026-10-08.md) | Chat-first and experience direction research. | Adopted in SPEC-014 and SPEC-015. |

## Ideas (not specified)

| Idea | Source | Notes |
|---|---|---|
| C4 and other diagram viewers | User, 2026-10-18 | A view plugin (SPEC-022 kind); API not specified yet. |
| History for every document | User, 2026-10-25 | SPEC-024 D47/D48: the local history store records every text document; show Version history, Undo and Restore for Markdown and other documents too. Also from SPEC-024 (D59–D61): standalone HTML export, guest direct edits, Turn into component, the "Screens using it" change-card tab and Start a design system. |
| Provider instances and multiple accounts, per-project provider switches, provider environment editor, favourites and recents in the model menu | SPEC-021 research | Deferred from SPEC-021. |
| "Implement this specification" in a Git worktree | SPEC-016 D9 | Later specification. |
