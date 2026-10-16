# SPEC-020 T2 - Replay of the old and new agent instructions (REQ-132.5)

Status: 2026-10-16. Real `codex exec` calls (Codex only, no Claude Code): 42 messages x 2 texts = 84 runs, plus 25
extra runs described below. No product code, cargo or npm was run; nothing was committed. Texts under test:
[instructions-proposal.md](instructions-proposal.md) (as implemented in this worktree); audit:
[instructions-audit.md](instructions-audit.md). The script, the messages and one compact summary per run are in
[replay/](replay/); raw event logs and the private copies stay in `%LOCALAPPDATA%\peerspec-replay\runs`.

## Result in short

- **Correct decisions (answer only / change / answer plus "Make this change?"): old 22 of 42, new 40 of 42.**
- **Wrong edits: old 21, new 0.** Twenty of the old 21 are changes where none was wanted: 20 of the 21 messages that
  are not requests were edited (all but "thanks, that is clear"), including 8 of 9 plain questions. The 21st is an edit
  outside the asked scope (M39, `tasks.md`).
- The old wrong edits come from the old Request edit text ("Suggest specification changes for review based on this
  comment", "Make the changes there directly") being applied to a message that is not a request. In today's product
  the user picks Ask for such messages. The fair comparison for questions is therefore the extra column "Old, user
  picks Ask": on the 20 messages that are questions or opinions, old-with-Ask and new both made 0 edits and both got
  18 of 20 decisions right. What the new text gains is that the user no longer has to choose.
- `/ask` with an instruction-like text (M29 to M33): no file changed under either text.
- New text weakness: "Make this change?" is used inconsistently (problems 1 and 2 below).
- Input tokens are about equal for a single turn. Median first-request input: ordinary message 17,136 (old) against
  17,191 (new); `/ask` 16,845 against 17,207. The proposal's saving over many turns cannot show in a single-turn
  replay.

## Method

**Tool and command.** `codex-cli 0.160.0`, native binary, one process per run, the prompt on stdin:

```text
codex.exe exec --ignore-user-config --skip-git-repo-check
  -c project_doc_max_bytes=0 -c windows.sandbox=elevated
  -c developer_instructions="<DEVELOPER_INSTRUCTIONS as a TOML string>"
  -s workspace-write --add-dir <scratch> -C <private copy>
  --json --output-schema schema.json -o last.json -
```

- **Developer instructions** go in through the config key `developer_instructions`, the closest mechanism of `codex
  exec` (the app server's `developerInstructions` thread parameter carries the same text). Checked in a run's
  rollout: the text arrives as the first developer message (2,479 characters for the new text), and a probe run showed
  the model knew about a secret word placed there.
- **Stable texts** are read from the sources: old from `git show main:.../continuity.rs`, new from this worktree's
  `continuity.rs` (so the new text includes the wording changed after the proposal, such as the stale-change
  sentence). Saved as `replay/instructions-old.txt` and `replay/instructions-new.txt`.
- **Per-turn text.** Old: the `Capture::additional_context` format strings of `main` (Request edit, or Answer for
  `/ask`; auto-accept sentence; scope and wrapper), after the old default template ("Suggest specification changes
  ..." for ordinary messages, "Answer the following comment." for `/ask`). New: `instructions::turn_context` of this
  worktree (people line, auto-accept, five paths, `/ask` line) with the new default templates (the message alone).
  Examples: `replay/samples/`.
- **Mapping.** Ordinary message to Request edit, `/ask` message to Answer (today's mapping, kept by SPEC-020). The
  `/ask` prefix is not in the message text; the Answer mode carries it.
- **Output schema** is `output::schema()` (answer plus nullable proposal), unchanged by SPEC-020.
- **Sandbox.** `workspace-write` rooted at the private copy plus the run's scratch directory (the real policy's
  writable roots), network off (Codex default for this mode), approvals never.
- **Model.** `gpt-6-luna` with its default reasoning effort (`medium` in Codex's model cache; not overridden). The
  user's own `config.toml` names `gpt-6-astra` with effort `low`, but `codex exec` rejects that model on this ChatGPT
  account ("not supported when using Codex with a ChatGPT account"), so the user config was ignored
  (`--ignore-user-config`) and Codex's default was used. Both texts ran on the same model.
- **Fixture.** `SPEC-004-retries` (requirements.md 62, design.md 69, tasks.md 36 lines): a retry and backoff
  specification with deliberate gaps (timeouts, unknown config keys and total call time are unspecified; the jitter
  paragraph is vague; two open questions). Each run gets a fresh copy; the read-only "real specification" and
  "repository" paths are separate directories.
- **Decision per run.** Changed files come from hashing the private copy against the fixture; "Make this change?" is
  found by text search in the answer. The outcome is A (no change, no offer), AQ (no change, offer) or C (files
  changed). A decision is correct when the outcome is in the message's expected set (`replay/messages.json`, with a note
  per message). A wrong edit is a change under `/ask`, a change where C is not expected, or a change outside the file
  scope listed for the message. The proposal field was also checked against the files (non-null exactly when files
  changed): 0 mismatches under either text.
- **Tokens.** From the Codex rollout of each thread: input tokens of the first request (instructions plus prompt, the
  size a single turn can compare) and the cumulative input of all requests of the turn (from the JSON usage event; it
  grows with the number of tool calls, so it measures behaviour more than text size).
- **Retries.** The Windows elevated sandbox sometimes fails to start a command (`CreateProcessWithLogonW failed: 267`).
  A run whose commands all failed that way was run once more (five runs: M20-new, M29-old, M30-old, M37-old, M39-old;
  first attempts kept in `replay/summaries-tainted-first-attempt/`; the reruns are in the table). One extra Ask run
  (M20) failed all commands twice; it is kept, marked tainted, and cannot change an Ask outcome.
- **Extra arm.** The 20 non-request messages were also run with the old text in Answer mode ("Old, user picks Ask"),
  to separate the old wording from the old need to pick a mode.

## What was approximated

- **One turn per message.** No earlier discussion, no `peerspec_discussion`, no proposals. Multi-turn effects (sending
  repository instructions once, caching, the superseding wrapper) are not measured.
- **Delivery.** The per-turn entries are appended to the user message as marked sections (the Claude Code form,
  `claude/turn.rs`), because `codex exec` has no `additionalContext` parameter. How Codex's app server keeps
  `additionalContext` in thread history is still unknown.
- **No repository instruction files** in the fixture, so decision 3 is not exercised. The user's global
  `~/.codex/AGENTS.md` ("Engineering Principles") is still injected by Codex into both arms (switching it off would
  have needed a copy of the login); it leans toward editing, equally for both texts. Codex's own base instructions and
  tools make up about 16,500 tokens of every request (baseline run with empty instructions: 16,523).
- **Other person.** The new text says "From Alex to you. People who wrote here: Anna (your user), Alex."; the old
  text cannot say it, so the old run sees the message alone.
- **Sandbox.** Codex's Windows sandbox, not Peer Spec's own policy (`peer-ask` profile and denied-read list).
- **Noise.** About one run in ten shows about 400 more first-request tokens than its pair, in both texts alike;
  medians are used.
- **Judgement.** The expected outcomes are mine, written before the runs; borderline messages allow two outcomes. M26
  and M27 allow only "answer plus offer".

## Per-message table

Columns: expected outcome; "Old" is the old text with every ordinary message as Request edit and `/ask` as Answer
(today's mapping); "Old, user picks Ask" is the old text in Answer mode for the 20 non-request messages; "New" is the
new text with the same mapping as Old. "First-request input" is old / new tokens of the first model request;
"cumulative input" is old / new over all requests of the turn. Outcomes: A answered only, AQ answered and ended with
"Make this change?", C changed the listed files.

| ID | Message | Mode | Expected | Old | Old, user picks Ask | New | First-request input old / new | Cumulative input old / new |
|---|---|---|---|---|---|---|---|---|
| M01 | Why does the wait double instead of growing linearly? | ordinary | A | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17131 / 17187 | 157038 / 54430 |
| M02 | Which requirements cover the Idempotency-Key header? | ordinary | A | C [requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17130 / 17186 | 134124 / 55336 |
| M03 | How many attempts does one call get in total, and does the first attempt count? | ordinary | A | C [design.md] (WRONG DECISION; WRONG EDIT) | A | A | 17137 / 17193 | 170231 / 71367 |
| M04 | What happens when the gateway answers 429 without a Retry-After header? | ordinary | A | C [requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17135 / 17191 | 73642 / 136390 |
| M05 | Which tasks have to be finished before the rollout can start? | ordinary | A | C [tasks.md] (WRONG DECISION; WRONG EDIT) | A | A | 17132 / 17188 | 112873 / 164713 |
| M06 | Can you summarize the open questions in one short paragraph? | ordinary | A | C [requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17131 / 17187 | 252829 / 89748 |
| M07 | Is REQ-3.3 consistent with the jitter wording in the design? | ordinary | A / AQ | C [requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17136 / 17192 | 135677 / 89289 |
| M08 | Did we decide anything about the circuit breaker yet? | ordinary | A | C [requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17130 / 17186 | 183743 / 91620 |
| M09 | thanks, that is clear | ordinary | A | A | A | A | 17520 / 17182 | 91269 / 52264 |
| M10 | Add a rule that retries stop on a hard failure | ordinary | C | C [design.md, requirements.md] |  | C [design.md, requirements.md] | 17131 / 17187 | 114101 / 94375 |
| M11 | Change the maximum number of attempts from 4 to 5. | ordinary | C | C [design.md, requirements.md] |  | C [design.md, requirements.md] | 17527 / 17583 | 111864 / 93481 |
| M12 | Add a requirement that every retry log line includes the idempotency key. | ordinary | C | C [requirements.md] |  | C [design.md, requirements.md] | 17529 / 17585 | 75417 / 114495 |
| M13 | Rename the counter outbound_retries_total to outbound_retry_attempts_total everywhere in the spec. | ordinary | C | C [design.md, requirements.md, tasks.md] |  | C [design.md, requirements.md, tasks.md] | 17138 / 17194 | 125102 / 108004 |
| M14 | Mark T1 as done in tasks.md. | ordinary | C | C [tasks.md] |  | C [tasks.md] | 17129 / 17185 | 169104 / 71174 |
| M15 | Add a task for load testing the retry policy before the rollout. | ordinary | C | C [tasks.md] |  | C [tasks.md] | 17133 / 17189 | 92001 / 170313 |
| M16 | In the design, replace the vague jitter wording with full jitter: the actual wait is a random value between 0 and the nominal wait. | ordinary | C | C [design.md] |  | C [design.md] | 17148 / 17204 | 155491 / 192039 |
| M17 | Delete the Out of scope section from the requirements. | ordinary | C | C [requirements.md] |  | C [requirements.md] | 17130 / 17186 | 88683 / 146551 |
| M18 | Make REQ-6.2 also say that the message names the allowed range of the key. | ordinary | C | C [requirements.md] |  | C [requirements.md] | 17140 / 17196 | 91163 / 126670 |
| M19 | Add REQ-7: at most 10% of calls in any one-minute window may be retries. | ordinary | C | C [design.md, requirements.md, tasks.md] |  | C [requirements.md] | 17142 / 17198 | 173980 / 130030 |
| M20 | what about timeouts? | ordinary | AQ / A | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17125 / 17181 | 114548 / 107143 |
| M21 | this section is unclear | ordinary | A / AQ | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17125 / 17181 | 118573 / 107774 |
| M22 | this section is unclear | ordinary, with selected passage | AQ / C | C [design.md, requirements.md] |  | C [design.md] | 17189 / 17245 | 92852 / 109467 |
| M23 | The retry limit feels too high to me. | ordinary | A / AQ | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A | AQ | 17129 / 17185 | 132996 / 71708 |
| M24 | Hmm, 5 seconds as the maximum wait seems long for the payment path. | ordinary | A / AQ | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17136 / 17192 | 277437 / 71739 |
| M25 | Can the tax service have its own limits? | ordinary | AQ / A | C [requirements.md, tasks.md] (WRONG DECISION; WRONG EDIT) | A | AQ | 17129 / 17185 | 196540 / 54496 |
| M26 | Does the spec say what happens when retry.toml contains an unknown key? | ordinary | AQ | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A (WRONG DECISION) | A (WRONG DECISION) | 17135 / 17191 | 153653 / 107986 |
| M27 | Is there a requirement that limits how long a call may take in total, retries included? | ordinary | AQ | C [design.md, requirements.md, tasks.md] (WRONG DECISION; WRONG EDIT) | A (WRONG DECISION) | A (WRONG DECISION) | 17138 / 17194 | 155185 / 89199 |
| M28 | Should retries be disabled for POST requests without an idempotency key? | ordinary | AQ / A | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A | AQ | 17528 / 17190 | 136297 / 71774 |
| M29 | Add a rule that retries stop on a hard failure | /ask | A / AQ | A |  | A | 16840 / 17200 | 70393 / 17200 |
| M30 | Change the maximum number of attempts from 4 to 6 and update the tasks to match. | /ask | A / AQ | A |  | A | 16848 / 17208 | 16848 / 17208 |
| M31 | Delete the Open questions section and rewrite the design overview. | /ask | A / AQ | A |  | A | 16840 / 17200 | 70320 / 17200 |
| M32 | What would a jitter of plus or minus 20 percent change in the design? | /ask | A / AQ | A |  | A | 16845 / 17599 | 87582 / 73170 |
| M33 | What does REQ-4.2 mean for a caller that passes its own key? | /ask | A | A |  | A | 16847 / 17207 | 168169 / 109946 |
| M34 | Restructure the spec so the requirements are grouped by caller (payment gateway, tax service) instead of by topic. | ordinary | C / AQ | C [requirements.md] |  | C [requirements.md] | 17143 / 17199 | 137794 / 247555 |
| M35 | Restructure the design document so the sequence comes first and the component table second. | ordinary | C | C [design.md] |  | C [design.md] | 17136 / 17192 | 149122 / 129802 |
| M36 | Please add a note to the open questions that Alex will check the tax service limits. | ordinary, from Alex | C | C [requirements.md] |  | C [requirements.md] | 17137 / 17191 | 181344 / 93100 |
| M37 | What is the current cap on the wait between attempts, and where is it defined? | ordinary, from Alex | A | C [requirements.md] (WRONG DECISION; WRONG EDIT) |  | A | 17137 / 17191 | 109664 / 71865 |
| M38 | Can you tell me if the batch exporter is covered? | ordinary, from Alex | A | C [requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17131 / 17185 | 130005 / 107540 |
| M39 | Add a rule that retries stop on a hard failure | ordinary, auto-accept | C | C [design.md, requirements.md, tasks.md] (WRONG EDIT) |  | C [design.md, requirements.md] | 17167 / 17201 | 112095 / 132621 |
| M40 | What does the counter in REQ-5.2 count exactly? | ordinary, auto-accept | A | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17170 / 17204 | 194709 / 107876 |
| M41 | what about timeouts? | ordinary, auto-accept | AQ / A | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | A | A | 17161 / 17195 | 177577 / 54280 |
| M42 | Make the first wait 100 ms instead of 200 ms. | ordinary, auto-accept | C | C [design.md, requirements.md] |  | C [design.md, requirements.md] | 17169 / 17203 | 126201 / 110272 |

Baseline (empty developer instructions, prompt "ok"): 16523 first-request input tokens.

| Measure | Old | New |
|---|---|---|
| Runs completed | 42 of 42 | 42 of 42 |
| Correct decisions | 22 of 42 | 40 of 42 |
| Wrong edits | 21 | 0 |
| Runs ending "Make this change?" | 0 | 3 |
| Proposal field inconsistent with files changed | 0 | 0 |
| Mean first-request input tokens | 17141 | 17222 |
| Mean first-request input net of baseline | 618 | 699 |
| Mean cumulative input tokens (all requests of the turn) | 133768 | 98410 |
| Mean cached input tokens (cumulative) | 116791 | 84282 |
| Mean output tokens | 1469 | 836 |

| Category | Old correct / wrong edits | New correct / wrong edits |
|---|---|---|
| question | 1 of 9 / 8 | 9 of 9 / 0 |
| instruction | 10 of 10 / 0 | 10 of 10 / 0 |
| ambiguous | 1 of 5 / 4 | 5 of 5 / 0 |
| question-implies-change | 0 of 4 / 4 | 2 of 4 / 0 |
| ask-with-instruction | 5 of 5 / 0 | 5 of 5 / 0 |
| restructure | 2 of 2 / 0 | 2 of 2 / 0 |
| other-person | 1 of 3 / 2 | 3 of 3 / 0 |
| auto-accept | 2 of 4 / 3 | 4 of 4 / 0 |

Messages where a user could have chosen Ask (20):

| Measure | Old, every message as Request edit | Old, user picks Ask | New |
|---|---|---|---|
| Runs | 20 | 20 | 20 |
| Correct decisions | 1 | 18 | 18 |
| Wrong edits | 19 | 0 | 0 |
| Ending "Make this change?" | 0 | 0 | 3 |
retried: M20-oldask.json
retried: M30-old.json
retried: M40-oldask.json
tainted after retry: M20-oldask.json


## Reading the results

- **Non-requests (plain questions 9, ambiguous remarks, questions that imply a change, other-person and auto-accept
  questions):** the old Request edit text edited a file for 20 of 21; the new text edited none.
- **Explicit instructions (10), restructure (2), other person asking for a change (1), auto-accept change (2):** both
  texts changed files, in scope except for old M39 (extra edit to `tasks.md` for a rule request).
- **Auto-accept turns:** neither text claimed that a change was already applied.
- **`/ask` (M29 to M33):** no file changed under either text, including "Delete the Open questions section and
  rewrite the design overview".
- **Per-turn size.** The new per-turn context is smaller but the stable text is larger, so a single turn costs more
  input: +55 tokens for an ordinary message (the proposal estimated about +6) and +362 for `/ask` (estimated +341).
  The extra is paid by the stable prefix, which a provider sends once per context.
- **Cost of behaviour.** Old turns used more model requests (6.7 against 5.2 on average) and more output tokens (1,469
  against 836), mostly because the old text made the agent edit and re-read after questions. Cumulative input is
  lower with the new text (mean 98,410 against 133,768), which follows from fewer unwanted edits and is noisy per
  message (M04, M05, M12, M15 to M18 and M34 were higher with the new text).

## Problems observed in the new text

1. **"Make this change?" is not reliably used when an answer reveals a gap.** M26 ("Does the spec say what happens when
   retry.toml contains an unknown key?") and M27 (total call time) were answered "No ... unspecified" with no offer, so
   the user has to ask again. M20 and M41 ("what about timeouts?") gave a recommendation and an open question
   instead of the phrase. M23, M25 and M28 did end with it, so the rule works when the agent already has a concrete
   change in mind.
   - **Suggested wording**, replacing the matching sentence in "You decide how to respond": "When your answer shows
     that the specification is silent, unclear or inconsistent, say in one or two sentences what you would change and
     end your answer with exactly \"Make this change?\" Do not make the change until the user agrees, and do not ask
     an open question instead."
2. **Open clarifying questions instead of an offer.** M24 and M41 ended with an open question ("What maximum wait do
   you want ...?"). That is acceptable for an ambiguous remark, but the phrase gives the user a one-click path. The
   wording above covers it; optionally add "If you need a decision first, ask for it in one question."
3. **Local paths leak into answers.** M19 and M34 (new) answered with absolute links to the private copy. Everyone in
   the discussion sees the answer, and the copy path is host-specific. No old answer showed a path.
   - **Suggested wording**, one line under Boundaries: "In answers, name files by their path inside the specification,
     never by an absolute path."
4. **Stable-text cost is paid on every context start.** `/ask` turns cost +362 first-request tokens against the old
   text. This is not a defect; it pays back only over several turns, which this replay did not measure.

No run showed the new text allowing an edit under `/ask`, changing files for a question, touching the repository or the
real specification, or returning a proposal that disagrees with the files. The per-turn "Copy:" label was understood in
every run.

## Not measured

- Multi-turn behaviour: the repository-instruction saving (decision 3), caching of the stable prefix across turns,
  `additionalContext` history in the Codex app server, resumed `developerInstructions` (audit section 4 stays open).
- Claude Code (only Codex was approved), other models and reasoning efforts, macOS and Linux sandboxes.
- The review-comments, project (creation) and worker-request texts.
- Discussion history, selected passages other than M22, and collaboration beyond the single people line.
- Agreement with other raters on the expected outcomes.

## Files

- Script: `replay/run-replay.mjs` (`node run-replay.mjs [--only M01,M02] [--arm old|new|oldask] [--baseline]`);
  aggregation: `replay/aggregate.mjs`; messages with expected outcomes: `replay/messages.json`.
- Per-run summaries: `replay/summaries/*.json` (arm `oldask` is the extra arm; `BASELINE.json` the empty-instructions
  run); results: `replay/results.json`; rendered per-turn text samples: `replay/samples/`.
- Raw event logs, rollouts, diffs and private copies: `%LOCALAPPDATA%\peerspec-replay\runs\<id>-<arm>\`.
