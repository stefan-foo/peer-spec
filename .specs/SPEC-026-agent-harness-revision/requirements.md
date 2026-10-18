# SPEC-026 — Agent harness revision

Status: **Draft (2026-10-18). Not authorized; nothing built.** Decisions D1–D8 are proposed and wait on the user
(Q1–Q8). Evidence: [evidence/research.md](evidence/research.md) (real Claude Code sessions, Claude Code documentation,
eight open-source apps that drive Claude Code, an independent second review). Builds on SPEC-020 REQ-132, whose aims
(freer agents, facts not procedures, short stable prefix, no repeated per-turn text) stay the acceptance criteria;
SPEC-020 is implemented and not edited.

## Outcome and scope

Agents in Peer Spec behave like good collaborators instead of form-fillers: they answer in plain Markdown, ask when a
decision blocks them, use the web when the user allows it, and are told only what is true for the turn. A turn is
never thrown away because the reply missed a JSON shape. The instructions can be improved in an app update without
users restarting their agent contexts, and an update reaches Claude Code sessions as well as Codex.

In scope: what Peer Spec tells agents (stable instructions, per-turn context), the reply contract, how Claude Code
is started per turn, questions and web access, the instruction/grant mismatches, and the Windows Claude Code
command default.

Out of scope: provider settings screens (SPEC-021), ACP providers (SPEC-023), sandboxing beyond the existing
platform sandbox.

## Findings (2026-10-18, details in the evidence)

| # | Finding | Evidence |
|---|---|---|
| F1 | Passing `--append-system-prompt` on every Claude Code turn costs nothing extra: Claude Code records the system prompt in the session on the first turn and reuses it; turn 2 of a real session read all 13,171 tokens of turn 1 from cache. | Session `7c8c5555…` usage; Claude Code CLI reference "System prompt flags in resumed conversations". |
| F2 | **Side effect of F1:** a changed `--append-system-prompt` is silently ignored on resume. After an app update that rewords the instructions, existing Claude Code discussions keep the old text (Codex instead refuses the context). | CLI reference; `--system-prompt-snapshot`. |
| F3 | The real per-turn cost is the user message: about 7,000 new tokens per turn in builds before SPEC-020, 14,000 characters of it the repository's `AGENTS.md` pasted every turn. SPEC-020 now sends it once and a reference afterwards; not yet measured on the current build. | Session sections; `capture.rs` `InstructionDelivery`. |
| F4 | Every turn must return `{answer, proposal}` JSON (Codex output schema; Claude `--json-schema`, delivered as a `StructuredOutput` tool call). A mismatch discards the whole turn, including minutes of edits. The proposal is already derived from the private copy and the rationale already falls back to the answer. None of the eight surveyed apps forces JSON. | `output.rs`; survey table. |
| F5 | The instructions say "no network unless the turn context says otherwise", but the turn context never says otherwise, even when the user enabled web search in Codex. Claude Code never gets web tools. | `continuity.rs`, `codex/policy.rs`, `claude/invocation.rs`. |
| F6 | Codex may ask the user through a question form; Claude Code gets no question tool. The instructions require ending with exactly "Make this change?", which no screen uses. | `codex/session.rs`, `claude/turn.rs`, `continuity.rs`. |
| F7 | Claude Code with edit tools only is told to put helper files in scratch, but scratch is neither an added directory nor allowed for Edit/Write, so the write is probably refused (unverified on the real binary). | `invocation.rs` grant and `--add-dir`. |
| F8 | Any rewording of the stable instructions makes every Codex context refuse to continue ("Peer Spec's agent instructions changed. Start a new agent context"). | `codex/boundary.rs` `verify_requested`. |
| F9 | Claude Code on Windows runs commands unsandboxed by default; containment rests on one sentence, while discussion messages from LAN peers flow into the same turn. | `invocation.rs` `Grant::Commands{sandbox:None}`; `docs/features/agent-and-proposals.md`. |
| F10 | The project discussion's creation contract asks for staged files plus SHA-256 digests or inline sources: the edit-list style SPEC-016 removed for specifications. | `instructions.rs` `project_context`, `output.rs` `creation_schema`. |
| F11 | Mature apps (Zed's adapter, t3code, happy) keep one long-lived Claude Code session with live interrupt, model and permission changes; simple ones (vibe-kanban, Crystal, opcode) start one process per turn with `--resume`, as Peer Spec does. vibe-kanban keeps the CLI but speaks its stdio control protocol (initialize, set permission mode, hooks) without the SDK. | Survey. |

## Decisions (proposed; Q1–Q8 below)

| ID | Decision |
|---|---|
| D1 | **Plain answers.** Ordinary and project-discussion turns reply in plain Markdown; no output schema and no `--json-schema`. The proposal is what changed in the private copy (as today); its one-line rationale is the answer's first sentence. Reconciliation keeps its small enum schema. |
| D2 | **Creation from files.** A project discussion proposes a new specification by writing it under `scratch/proposals/<folder>`; the core derives the creation from those bytes like a workspace. No digests or inline sources in the reply. |
| D3 | **Instruction updates without restarts.** Rewording the stable instructions no longer refuses a Codex context; only a security change (permissions, repository, policy version) does. Claude Code turns pass `--system-prompt-snapshot off` only when the recorded instructions differ from the current ones — or the text moves out of the system prompt (Q3). The run's details keep showing exactly what was sent. |
| D4 | **Asking.** Both agents are told they may ask one question when a decision blocks them. Claude Code gets `AskUserQuestion`, shown in the same question form as Codex. The literal "Make this change?" rule is removed. |
| D5 | **Web access by setting.** The network sentence states what is true for the turn. Claude Code gets `WebSearch` and `WebFetch` when the user turns on a "Web access" switch (mirroring Codex's own web search setting, SPEC-021); off by default. |
| D6 | **Instructions match grants.** Every path the agent is told to write to is writable under its grant (scratch added for Claude Code edit tools, or the sentence removed); a test checks each grant against the turn context. |
| D7 | **Paths once per context.** Constant paths (copy, specification, repository) are stated on a context's first turn and when they change; later turns carry only the people line, auto-accept, `/ask` and what changed. |
| D8 | **Windows Claude Code commands.** Running commands without a sandbox stays possible but is off by default, and when on, the composer shows "Not sandboxed" before sending. |

### Considered and not proposed

- **Long-lived Claude Code process** (F11). Faster follow-ups and live interrupt/model changes, but a long-lived
  child per discussion, the control protocol to own, and a rewrite of the turn lifecycle (pending fence, stop,
  recovery). Per-turn processes cost no extra tokens (F1). Revisit if start-up latency becomes a complaint.
- **Replacing Claude Code's system prompt** (`--system-prompt`). Loses its tool guidance and safety text; the
  documentation recommends append for coding agents.

## Open questions

| ID | Question | Proposed answer |
|---|---|---|
| Q1 | Drop the forced JSON reply (D1)? | Yes. Re-run the SPEC-020 42-message replay without the schema first; adopt only if decisions stay at least 40 of 42 correct with no wrong edits. |
| Q2 | Creation from files (D2)? | Yes, with D1. |
| Q3 | How do instruction updates reach resumed Claude Code sessions: `--system-prompt-snapshot off` when the text changed, or move the stable instructions into the first user message (as Crystal does) and a short "instructions changed" note when they do? | Snapshot off only when changed: keeps them as system instructions, one cache miss per update. |
| Q4 | Give Claude Code a question tool and drop "Make this change?" (D4)? | Yes. |
| Q5 | Web access for agents (D5)? | A switch per provider, off by default; Codex follows its own setting as today. |
| Q6 | Windows Claude Code commands default (D8)? | Off by default; "Not sandboxed" shown in the composer when on. |
| Q7 | Long-lived Claude Code process? | Not now (see above). |
| Q8 | Real provider calls for validation (replay against Codex and Claude Code)? | Yes, once, deliberately: the replay for Q1 and a two-turn resume probe for Q3 and F7. |

## Requirements

### REQ-149: Reply contract

1. An ordinary turn's answer SHALL be the agent's final Markdown message; no output schema SHALL be required of it.
2. The proposal SHALL be derived from the private copy as today; its rationale SHALL be the answer's first sentence.
3. A turn whose reply is empty SHALL fail with a typed error; any other reply SHALL never discard the copy's changes.
4. A project discussion's creation SHALL be derived from the files the agent wrote under its staging folder.

### REQ-150: Instructions and updates

1. Rewording the stable instructions SHALL NOT refuse a context; a security change SHALL, as today.
2. A resumed Claude Code session SHALL receive the current instructions after an update (Q3).
3. Constant paths SHALL be stated on a context's first turn and when they change, not on every turn.
4. Every write location the instructions or turn context name SHALL be writable under the turn's grant.

### REQ-151: Questions, web and commands

1. Both providers SHALL be able to ask the user a question through the same question form.
2. The turn context SHALL state network access as it is for the turn; Claude Code web tools SHALL be granted only
   when the user's switch is on.
3. Unsandboxed Claude Code commands on Windows SHALL be off by default and SHALL be labelled at send time when on.

## Scenarios

| ID | Scenario |
|---|---|
| SCN-418 | An agent edits two files and replies with a Markdown answer of any shape; the change card appears with the answer's first sentence as its rationale. |
| SCN-419 | After an update that rewords the instructions, a Codex discussion continues without "Start a new agent context"; a Claude Code discussion's next run details show the new text was used. |
| SCN-420 | A second turn in the same context carries no copy, specification or repository path; the run details show them on the first turn only. |
| SCN-421 | Claude Code asks "Which of the two retry rules should stay?"; the question form appears as it does for Codex, and the answer continues the turn. |
| SCN-422 | With web access off, Claude Code has no web tools and is told so; with it on, it searches and cites a page. |
| SCN-423 | A fresh install on Windows has Claude Code commands off; turning them on shows "Not sandboxed" in the composer. |
| SCN-424 | Claude Code with edit tools only writes a helper file to scratch successfully. |
