# SPEC-026 — Agent harness revision

Status: **Authorized (2026-10-19), in progress.** Decisions D1–D11 settled with the user on 2026-10-18. D12–D17 added
on 2026-10-19 from the user's implementation request (reasoning and streamed-answer display, model and provider
switch warnings, suggested replies, discussion titles); the user asked not to be asked, so they were decided during
design and are marked as such. Design: [design.md](design.md). Tasks: [tasks.md](tasks.md). Evidence: [evidence/research.md](evidence/research.md) (real Claude Code sessions, Claude Code
documentation, eight open-source apps that drive Claude Code, how apps and both providers handle instruction
updates, two independent reviews). Builds on SPEC-020 REQ-132, whose aims (freer agents, facts not procedures, short
stable prefix, no repeated per-turn text) stay the acceptance criteria; SPEC-020 is implemented and not edited.

## Outcome and scope

Agents in Peer Spec behave like good collaborators instead of form-fillers: they answer in plain Markdown, ask when a
decision blocks them, use the web, and are told only what is true for the turn. A turn is never thrown away because
the reply missed a JSON shape. New specifications are written as files, not pasted into replies. Instruction
updates reach running conversations with both providers without restarts. Per-turn input carries only what changed.
Claude Code keeps one process per conversation.

In scope (added 2026-10-19): how reasoning and a streaming answer are shown, warnings when the model or provider
changes in a discussion, clickable suggested replies, and automatic discussion titles.

In scope: what Peer Spec tells agents (stable instructions, per-turn context), the reply contract, the new-specification
folder, instruction updates, questions, web access, the instruction/grant mismatches, the Windows Claude Code
command default, message delivery in shared discussions, and a long-lived Claude Code process.

Out of scope: provider settings screens (SPEC-021, which shows the switches added here), ACP providers (SPEC-023),
letting agents edit the real specification files directly (considered and rejected, D2), sandboxing beyond the
existing platform sandbox.

## Findings (2026-10-18, details in the evidence)

| # | Finding |
|---|---|
| F1 | Passing `--append-system-prompt` on every Claude Code turn costs nothing extra: Claude Code records the system prompt in the session on the first turn and reuses it; turn 2 of a real session read all 13,171 tokens of turn 1 from cache. Not measured for Codex. |
| F2 | Neither provider applies changed session-level instructions to a running conversation: Claude Code ignores a changed `--append-system-prompt` on resume; Codex ignores `developerInstructions` on resume of a loaded thread and does not re-render it for a cold one. Peer Spec's Codex boundary therefore refuses the context after any rewording. |
| F3 | The real per-turn cost is the user message: about 7,000 new tokens per turn in builds before SPEC-020, 14,000 characters of it `AGENTS.md` pasted every turn (now sent once). Still repeated every turn: five paths, an inline discussion's selected passage (up to 256 KiB), the review-comments note. |
| F4 | Every turn must return `{answer, proposal}` JSON (Codex output schema; Claude `--json-schema` as a `StructuredOutput` tool call). A mismatch discards the whole turn, including minutes of edits. The proposal is already derived from the private copy. None of the eight surveyed apps forces JSON. |
| F5 | Editing a specification is already cheap in output (agents edit the copy with their own tools; 150–260 output tokens per measured turn). Proposing a *new* specification is not: Claude Code has no writable folder in a project discussion and pastes every file into its reply, again in full for each revision; Codex writes files to the per-run scratch folder and must compute SHA-256 digests with commands. |
| F6 | The instructions say "no network unless the turn context says otherwise", which it never does, even with Codex web search on. Claude Code never gets web tools. |
| F7 | Codex can ask through a question form; Claude Code cannot. "End with exactly 'Make this change?'" is required, and no screen uses it. |
| F8 | Claude Code with edit tools only is told to put helper files in scratch, which its grant does not allow (scratch is not an added directory; unverified on the real binary). |
| F9 | Claude Code on Windows runs commands unsandboxed, on by default; containment rests on one sentence. Messages from other people reach the turn when the owner lets others talk to their agent. |
| F10 | After an agent's first turn it receives only new messages from humans; answers by other people's agents in a shared discussion never reach it. |
| F11 | Zed's adapter, t3code and happy keep one long-lived Claude Code session per conversation (live interrupt, model and permission changes); vibe-kanban does the same over the CLI's stdio control protocol without the SDK. Peer Spec starts one process per turn. |

## Decisions (settled with the user, 2026-10-18)

| ID | Decision |
|---|---|
| D1 | **Plain answers.** Ordinary and project-discussion turns reply in plain Markdown; no output schema and no `--json-schema`. The proposal is what changed in the private copy (as today). Its one-line rationale is the answer's first line when that is a plain sentence, else its first paragraph, shortened. A reply with no text is a typed failure that keeps the copy's changes for the next turn. Reconciliation keeps its small enum schema. **Gate:** the SPEC-020 42-message replay is re-run without the schema first; adopted only if decisions stay at least 40 of 42 correct with no wrong edits. |
| D2 | **Private copies stay; new specifications get a `new-specification` folder.** Agents keep editing private copies, never the real files: review, revert, collaboration and concurrent changes depend on it (the user asked; considered and rejected direct editing). Each project discussion's agent context gets a `new-specification` folder beside its other workspaces that survives across turns; both providers edit it with their own tools (Claude Code gets the edit-tools grant there, Codex a write entry). Files at `new-specification/<root>/<folder>/…` are the creation proposal: the root is one of the configured specification roots and the folder the new specification's folder, read from the path. A pending creation is restored into it before a revision, so a revision changes only what it edits. No digests or pasted sources. |
| D3 | **Scratch is for scripts and temporary files only**, never part of a proposal. It is writable under every grant (Claude Code: added directory and allow rule) and remains where `TMPDIR`/`TEMP` point. |
| D4 | **Instruction updates reach running conversations, without restarts.** Both providers keep the stable instructions as session instructions at session start. Peer Spec records the digest of the instructions each context last received. **Codex:** the instructions are sent with every turn through the turn's collaboration-mode developer instructions (as t3code does); Codex adds an update to the conversation only when they changed. **Claude Code:** when the digest differs, the next turn's message carries the current text once, in a marked application section stated as facts ("Peer Spec's instructions for this discussion are now: …"), and the delivered digest is recorded; after compaction the session picks up the new text from the system prompt. A rewording never refuses a context; only a security change (permissions, repository, policy version) does. Improvements over t3code: digest-gated so nothing is resent unchanged, recorded per run in "Instructions sent", and proven by a real two-turn probe for each provider before it is relied on. |
| D5 | **Asking.** Both agents are told they may ask one question when a decision blocks them. Claude Code gets `AskUserQuestion`, shown in the same question form as Codex, the turn held open until answered. The "Make this change?" rule is removed; an offer to change something becomes a suggested reply (D15). |
| D6 | **Web access on by default.** Claude Code gets `WebSearch` and `WebFetch` (allowed explicitly under `dontAsk`); Codex web search is set by Peer Spec rather than inherited, and changing it is not a security change of the context. A switch per provider turns it off (SPEC-021 Providers details). The turn context states whether the web is available. Every search query and fetched URL is listed in the run's details. Shell commands get no network from this switch. |
| D7 | **Per-turn input carries only what changed.** Constant paths (copy, specification, repository) are stated on a context's first turn, when they change and after the provider reports a compaction; the per-run turn-context path stays. An inline discussion's selected passage is sent when it is new or changed, like repository instructions. The review-comments note is sent once per context. |
| D8 | **Shared discussions deliver every unseen message** the agent may read, including other people's agents' answers (marked untrusted), except its own. |
| D9 | **Windows Claude Code commands are off by default.** When on, the composer shows "Not sandboxed" before sending. |
| D10 | **Long-lived Claude Code process**, one per agent context, as a separate increment after D1–D9. A turn is one message on stdin; `result` ends it; the process stays. It restarts with `--resume` when the grant, the deny rules or Claude Code's version change, or after a failure; model and permission changes use the control protocol. The pending fence clears on the message's lifecycle evidence, not on process start. Idle processes stop after a few minutes and at most a few live at once (least recently used first). Stop interrupts the turn and keeps the process. Probed first (see Q-list in the evidence). |
| D11 | **Real provider calls once**, deliberately, during implementation: the D1 replay and the probes listed in the evidence (instruction updates for both providers, `AskUserQuestion` and web tools under `dontAsk`, scratch writes, a two-turn stream-json process). |

### Added during implementation (2026-10-19, decided in design at the user's request)

| ID | Decision |
|---|---|
| D12 | **Reasoning reads as plain text.** Reasoning shown while an agent cooks (Codex reasoning summaries, and Claude Code's thinking, which is now shown too) is plain prose: Markdown markers (`#` headings, `**`/`__` emphasis, backticks, list bullets) are removed, line breaks kept, nothing rendered as Markdown. A Codex summary's bold title line becomes the step's short label. |
| D13 | **The streaming answer is Markdown as it arrives.** The answer preview of a running turn is rendered by the same renderer as the posted message, at the existing preview cadence (at most one persisted snapshot per 250 ms), so headings, lists, code and tables appear while the answer streams and the posted message replaces the preview without a visible jump. An unfinished construct (an open code fence or table) renders as far as it has arrived. |
| D14 | **Changing the model or provider mid-discussion warns before sending.** When the composer's choice differs from the model the discussion's agent context last used, the composer shows one line before Send. Same provider, other model: "Other model: the next reply re-reads this discussion without the provider's cache, so it uses more of your limits." Other provider: "Switching to Claude Code starts a new agent session. It reads the whole discussion again and cannot reuse Codex's session, so the first reply uses noticeably more of your limits." (provider names as chosen). A reasoning-level change shows nothing. Sending with another provider closes the old agent context and opens a new one (today the turn is refused with no way out); the new context's first turn receives the discussion as every first turn does, and starts from the current specification. Changes waiting for review stay in their change cards. The core reports the difference; the interface only words it. |
| D15 | **Suggested replies.** The agent may end its answer with a hidden trailer listing up to three short replies the person is likely to send next (for example "Yes, make this change"), used when it offers to do something or asks a yes/no question. Peer Spec removes the trailer from the answer, stores the replies with the message and shows them as buttons under the agent's latest answer, to the agent's owner only, until someone writes in the discussion. A click sends that text to the agent as the person's message. A malformed trailer is removed and ignored, recorded in the run's details; the answer is kept. |
| D16 | **Discussion titles from the agent's first reply.** While a discussion's title is still the provisional one taken from its first message, the turn context asks the agent for a title of at most six words in the same trailer; Peer Spec adopts it as the provider title (Codex's own thread name keeps working the same way). A title the person set is never replaced. No separate model call or process is started (see [evidence/naming-research.md](evidence/naming-research.md)). |
| D17 | **Fewer unit tests for simple things.** Frontend unit tests that only check rendering or wiring are removed where an end-to-end scenario covers the behaviour; new interface behaviour is verified by end-to-end scenarios. Rust core tests stay for providers, collaboration, persistence and contracts. |

### Considered and not chosen

- **Agents editing the real specification files directly** (D2): changes would land without review, collaborators
  and the reader would see half-finished edits, concurrent edits would overwrite each other, and undo would depend on
  git. Auto-accept already applies changes at once while keeping review and revert.
- **Naming the folder `tmp`**: temporary variables already point at scratch, and agents may treat `tmp` as disposable.
- **`--system-prompt-snapshot off`** for Claude Code updates: its effect on later resumes is undocumented and it gives up
  the cached prompt; Claude Code's documentation recommends the next-message approach.
- **Web guardrails beyond logging** (a composer badge when other people's messages are included, an instruction line
  against putting content in URLs, switching the web off automatically with peers): offered; the user chose logging.
- **Replacing Claude Code's system prompt** (`--system-prompt`): loses its tool guidance.

## Requirements

### REQ-149: Reply contract and new specifications

1. An ordinary turn's answer SHALL be the agent's final Markdown message; no output schema SHALL be required of it.
2. The proposal SHALL be derived from the private copy as today; its rationale SHALL follow D1.
3. A reply with no text SHALL fail with a typed error and SHALL NOT discard the copy's changes.
4. A project discussion's creation SHALL be derived from the files under its `new-specification` folder (D2);
   revisions SHALL start from the pending creation's files.
5. Files in scratch SHALL never be part of a proposal.

### REQ-150: Instructions, updates and per-turn input

1. Rewording the stable instructions SHALL NOT refuse a context; a security change SHALL, as today.
2. A running conversation SHALL receive changed instructions on its next turn, once, with both providers (D4); the
   run's details SHALL show what was sent.
3. Per-turn input SHALL follow D7; nothing unchanged SHALL be resent except the per-run turn-context path.
4. Every write location the instructions or turn context name SHALL be writable under the turn's grant.
5. Shared discussions SHALL deliver messages as D8 states.

### REQ-151: Questions, web and commands

1. Both providers SHALL be able to ask the user a question through the same question form.
2. Web access SHALL follow D6, and every search query and fetched URL SHALL be listed in the run's details.
3. Unsandboxed Claude Code commands on Windows SHALL be off by default and SHALL be labelled at send time when on.

### REQ-152: Claude Code process

1. A Claude Code agent context SHALL keep one process across turns (D10) and SHALL restart it with `--resume` only
   for the reasons D10 names.
2. A turn's acceptance by the process SHALL be established from its lifecycle evidence, never from timing.
3. Idle processes SHALL stop; Stop SHALL interrupt the turn without losing the session.

### REQ-153: Reasoning and streaming answers

1. Reasoning shown during a turn SHALL be plain text without Markdown markers (D12).
2. A running turn's answer preview SHALL be rendered as Markdown with the posted message's renderer (D13).

### REQ-154: Model and provider changes

1. Before sending with a model other than the one the discussion's agent context last used, the composer SHALL show
   the D14 warning for that kind of change; a reasoning-level change SHALL show none.
2. Sending with another provider SHALL open a new agent context for the discussion instead of refusing the turn.

### REQ-155: Suggested replies

1. An answer's trailer SHALL be removed from the shown answer and from its streaming preview.
2. Up to three suggested replies SHALL be shown under the latest agent answer to its owner until the discussion gets
   another message; a click SHALL send the reply to the agent.

### REQ-156: Discussion titles

1. While a discussion's title is provisional, the agent's reply SHALL be able to set it (D16); a title set by a person
   SHALL never be replaced.

## Scenarios

| ID | Scenario |
|---|---|
| SCN-418 | An agent edits two files and replies in Markdown that starts with "Tightened the retry rules."; the change card shows that line as its reason. |
| SCN-419 | After an update that rewords the instructions, a Codex and a Claude Code discussion each continue without "Start a new agent context"; the next run's "Instructions sent" shows the new text, the run after it does not repeat it. |
| SCN-420 | A second turn carries no copy, specification or repository path and no selected passage; the first turn's details show them. |
| SCN-421 | Claude Code asks "Which of the two retry rules should stay?"; the question form appears as for Codex, and the answer continues the turn. |
| SCN-422 | With web access on (the default), Claude Code searches and cites a page; the run's details list the query and the URL. With it off, no web tool is offered and the agent is told so. |
| SCN-423 | A fresh install on Windows has Claude Code commands off; turning them on shows "Not sandboxed" in the composer. |
| SCN-424 | Claude Code with edit tools only writes a helper file to scratch; the file is not part of the proposal. |
| SCN-425 | In a project discussion, Claude Code writes `new-specification/.specs/SPEC-030-retries/requirements.md`; the creation card proposes `.specs/SPEC-030-retries`. Asked to rename a heading, the revision changes only that line. |
| SCN-426 | Anna's agent answers in a shared discussion; Alex's agent's next turn receives that answer, marked untrusted. |
| SCN-427 | Two turns in a Claude Code discussion run in the same process; turning commands on restarts it with `--resume` before the next turn; after a few idle minutes the process stops and the next turn resumes the session. |
| SCN-428 | A Codex turn streams a reasoning summary "**Checking the retry rules**" and a body with backticks; the work line shows "Checking the retry rules" and the body without markers. |
| SCN-429 | An answer streams "## Findings" and a two-item list; while the turn runs the preview shows a heading and a list; when it posts, the message looks the same. |
| SCN-430 | A Codex discussion's composer switched to another Codex model shows the cache warning; switched to Claude Code it shows the new-session warning; sending opens a Claude Code context and the reply arrives. |
| SCN-431 | An answer ends with a trailer offering "Yes, make this change"; the button appears under the answer, the trailer text does not; a click sends "Yes, make this change" to the agent. |
| SCN-432 | A new discussion titled from its first message ("can you check the retry rules? they seem…") is retitled "Retry rules review" after the first reply; after the person renames it, a later reply's title is ignored. |


## Implementation notes (2026-10-19)

- A reply with no text (REQ-149.3) still turns the files the agent changed into a change card (a creation card in a
  project discussion) with the reason "The agent changed files but its reply had no text."; no answer is posted, the
  run fails with the empty-reply error and the next turn starts from those changes. Such a change is never applied
  automatically.
- A suggested reply (D15) is sent with the discussion composer's current choice (its saved model and reasoning level,
  else the Settings defaults), as the composer's Send would.
