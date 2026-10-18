# Specifications

The board of everything specified, proposed or only imagined for Peer Spec, grouped by what it needs next. Statuses
were checked against `main`, the code and the end-to-end scenarios on 2026-10-16 and updated on 2026-10-18.
Each specification keeps `requirements.md`, `design.md`, `tasks.md`, and where needed `adrs/`, `gwt.yaml`,
`design/` (visual proposals) and `evidence/`. Removed history lives in git.

The primary application is the Tauri desktop app (`desktop/`, SPEC-008). The Swift macOS app and
`crates/peer-spec-ffi` are frozen and not updated for core changes. IDs are never reused or renumbered (SPEC-003 to
SPEC-006 were merged or renumbered into SPEC-002 and SPEC-007 to SPEC-010 on 2026-10-05). Next free IDs: REQ-152,
SCN-425.

## Decide next

What is waiting on you, in a suggested order. Each line names the decision, not the work.

| # | Item | What it needs from you |
|---|---|---|
| 1 | [SPEC-021](SPEC-021-provider-settings/requirements.md) Provider settings | **Ready to implement.** Decisions settled; authorize implementation (prompt: [implementation-prompt.md](SPEC-021-provider-settings/implementation-prompt.md)). Q3 is settled by a probe during the work. |
| 2 | [SPEC-026](SPEC-026-agent-harness-revision/requirements.md) Agent harness revision | Answer Q1–Q8 (plain answers instead of forced JSON, instruction updates without restarts, questions, web access, Windows commands default). |
| 3 | [SPEC-022](SPEC-022-extensions/requirements.md) Extensions | Decisions settled (D1–D8). Next: design and tasks, then authorize. |
| 4 | [SPEC-017](SPEC-017-code-review/proposal.md) GitLab review | First extension. Answer its section 9 decisions after SPEC-022; then requirements. |
| 5 | [SPEC-020](SPEC-020-agent-conversation-model/requirements.md) T6 | Approve or reject Q1 (merge at apply time, conflict card, retire Agent mode). |
| 7 | [SPEC-024](SPEC-024-design-canvas/proposal.md) Design canvas | D1–D4 settled; answer Q5 (order of work), then requirements. |
| 8 | [SPEC-023](SPEC-023-agent-provider-plugins/requirements.md) ACP providers | Decisions settled (D1–D9). Next: design and tasks; after SPEC-022. |
| 9 | [SPEC-019](SPEC-019-guest-change-cards/requirements.md) Guest change cards | Re-specify on SPEC-020's card format, or drop. |
| 10 | [SPEC-013](SPEC-013-desktop-updater/requirements.md) Updater | Hosting decision (also gates the SPEC-022 catalog). |
| 11 | [SPEC-011](SPEC-011-macos-interface-alignment/requirements.md) macOS alignment | Re-scope for Tauri or drop. |

## Open questions

Every question still waiting on you (2026-10-18), with the proposed answer. The specification named first holds the
full text; answering here is enough, the answers are then recorded there.

| Where | Question | Proposed answer |
|---|---|---|
| [SPEC-021](SPEC-021-provider-settings/requirements.md) Q3 | Does Claude Code's `initialize` list models and levels without a model call or cost? | Settled by the T5 probe during implementation; not a decision for you. |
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
| [SPEC-024](SPEC-024-design-canvas/proposal.md) Q5 | Where does the design canvas sit in the order of work? | After SPEC-021; independent of SPEC-022 unless its tools become an extension. |
| SPEC-024 (new) | Offer "Save as standalone HTML" that inlines the allowed CDN assets, as Claude Design does? | Yes, in increment 1. |
| [SPEC-026](SPEC-026-agent-harness-revision/requirements.md) Q1–Q8 | Agent harness: drop the forced JSON reply, creation from files, instruction updates without restarts, question tool for Claude Code, web access switch, Windows commands off by default, long-lived process (not now), real-provider validation. | Proposed answers in the specification. |
| [SPEC-019](SPEC-019-guest-change-cards/requirements.md) | Re-specify guest change cards on SPEC-020's card format, or drop them? | Re-specify after SPEC-020 T6. |
| [SPEC-013](SPEC-013-desktop-updater/requirements.md) Q1 | Hosting for updates (and the SPEC-022 catalog): GitHub Releases, another static host or a private origin? | Decide with the first public release. |
| SPEC-013 Q2 | Who generates and holds the updater signing key, and where? | You, outside the repository (hardware token or password manager); decide with Q1. |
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

## Ready or drafted, not authorized

| ID | Specification | What it delivers | State |
|---|---|---|---|
| [SPEC-021](SPEC-021-provider-settings/requirements.md) | Provider settings | Settings split into Providers, Models and Agent (with Prompts); sign-in state per provider; models grouped by provider; a model menu that keeps its size; Claude Code model discovery; protection per provider. Mockups: [design/proposal.html](SPEC-021-provider-settings/design/proposal.html). | Decisions settled 2026-10-18. |
| [SPEC-022](SPEC-022-extensions/requirements.md) | Extensions | One plugin system: program plugins and view plugins, official catalog and install from file, an Extensions page; only edge features are extensions. | Draft; decisions settled 2026-10-18. |
| [SPEC-023](SPEC-023-agent-provider-plugins/requirements.md) | Agent providers as plugins | Any ACP agent (OpenCode, Goose, Gemini CLI, local models through them) as a provider; "Less protected" where no OS sandbox exists; registry install from the start. | Draft; decisions settled 2026-10-18. |
| [SPEC-017](SPEC-017-code-review/proposal.md) | Code review via plugins | Pull and merge request review through code-host plugins, GitLab first. | Proposal; first SPEC-022 extension. |
| [SPEC-024](SPEC-024-design-canvas/proposal.md) | Design canvas | HTML designs in the reader: point, move, retype, draw and tweak, then review rendered before and after. Interactive proposal: [design/proposal.html](SPEC-024-design-canvas/design/proposal.html). | Proposal; D1–D4 settled 2026-10-18 (named device sizes, Claude Design-like network rules). |
| [SPEC-026](SPEC-026-agent-harness-revision/requirements.md) | Agent harness revision | Plain Markdown answers (no forced JSON), creation from files, instruction updates reach Codex and Claude Code without restarts, agents may ask, web access by setting, instructions that match grants, paths once per context. Evidence: real sessions, Claude Code docs, eight open-source apps, second review. | Draft 2026-10-18; Q1–Q8 open. |
| [SPEC-019](SPEC-019-guest-change-cards/requirements.md) | Guest change cards | Guests see the host's change cards read-only. | Draft; predates SPEC-020's card format. |
| [SPEC-013](SPEC-013-desktop-updater/requirements.md) | Desktop updater | Signed in-app updates from a pinned release origin, with postpone and disable. | Draft; waits on hosting. |
| [SPEC-011](SPEC-011-macos-interface-alignment/requirements.md) | macOS interface alignment | Toolbar, menu bar, Settings navigation, VoiceOver for the Swift app. | Draft; targets the frozen Swift app. |

## Implemented

| ID | Specification | What it delivered | Notes |
|---|---|---|---|
| [SPEC-002](SPEC-002-agent-editing-coordination/requirements.md) | Agent editing coordination | Editing modes, durable editing queue, clean merge, overlap reconciliation. | 2026-10-03 to 06; Tauri offers a subset. |
| [SPEC-007](SPEC-007-core-foundations/requirements.md) | Core foundations | Baseline store, data directory, execution lanes, change feed, recoverable operations, shared renderer. | Open: T2.10 performance budgets, T6.3 parity ledger. |
| [SPEC-014](SPEC-014-chat-first-discussions/requirements.md) | Chat-first discussions | Home inbox and bell, project discussions, creation proposals. | 2026-10-09; layout superseded by SPEC-015, T11 by SPEC-016. |
| [SPEC-015](SPEC-015-desktop-app-redesign/requirements.md) | Desktop app redesign | Three-pane shell, Discussions panel, comment anywhere, Settings page, overview track. | Not built: contributor auto-accept, some prototype details. Settings structure revised by SPEC-021. |
| [SPEC-016](SPEC-016-agent-workspace/requirements.md) | Agent workspace | Private agent copy, byte-derived proposals, Revert, Claude Code commands, Steer now. | 2026-10-14. |
| [SPEC-018](SPEC-018-people-and-agents/requirements.md) | People and agents | Join requests, presence, private discussions, cooking/typing, requests to another person's agent, change cards, `#` references. | 2026-10-15. Prototype: [desktop/design/people-and-agents](../desktop/design/people-and-agents/index.html). |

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
| Provider instances and multiple accounts, per-project provider switches, provider environment editor, favourites and recents in the model menu | SPEC-021 research | Deferred from SPEC-021. |
| "Implement this specification" in a Git worktree | SPEC-016 D9 | Later specification. |
