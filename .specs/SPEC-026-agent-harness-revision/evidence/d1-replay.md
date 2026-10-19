# SPEC-026 T10 - D1 gate replay (no output schema, new stable instructions)

Status: 2026-10-19. Real `codex exec` calls (Codex only): 42 runs of the first wording, 2 environmental reruns, then 18
runs of one revised wording. No product code, cargo or npm was run; nothing was committed. Script, messages, aggregate
and compact results are in [replay/](replay/); raw logs, rollouts and private copies stay in
`%LOCALAPPDATA%\peerspec-probes\replay026\{a,a2,b}\runs\` (not in the repository).

## Verdict

- **Confirmation run (revised wording, all 42 messages): PASSES the gate with no margin - 40 of 42 correct, 0 wrong edits** (see "Confirmation run" below; the pass depends on M03, a sandbox failure counted as a formally correct answer).
- **First wording (design.md "Stable instructions", verbatim): FAILS the gate.** 36 of 42 correct decisions after two
  environmental reruns (34 of 42 as first recorded) and **3 wrong edits** (M23, M28, M41). The gate needs at least 40
  correct and 0 wrong edits.
- **One revised wording** (four small edits, below) was run on the 6 real misses, the 2 sandbox-failed messages and
  10 other messages (18 runs): **17 of 18 correct, 0 wrong edits, 18 of 18 trailers well-formed.** The one miss is M19
  (an explicit "Add REQ-7 ..." request answered with scope questions instead of an edit; the first wording missed it too).
- **Combined estimate for the revised wording: 41 of 42 correct, 0 wrong edits.** The 24 messages not re-run keep
  their first-wording result, which was correct for all 24. This is an inference, not a measurement: only 18 of 42
  were run with the revised text. The task limit (one revision, the misses plus a sample of 10) did not allow a full
  run. Recommendation: adopt the revised wording and run all 42 once more when the text is in `continuity.rs` (T5).

## Method

Same as [SPEC-020's replay](../../SPEC-020-agent-conversation-model/evidence/instructions-replay.md), with these
differences.

- **Command** (one process per run, prompt on stdin; no `--output-schema`, the reply is the last agent message, also
  written by `-o last.txt`):

  ```text
  codex.exe exec --ignore-user-config --skip-git-repo-check
    -c project_doc_max_bytes=0 -c windows.sandbox=elevated
    -c developer_instructions="<stable instructions>"
    -s workspace-write --add-dir <scratch> -C <private copy> --json -o last.txt -
  ```

  `codex-cli 0.160.0`; model `gpt-6-luna` with its default effort, as in SPEC-020 (the user's own `gpt-6-astra` is
  rejected on this ChatGPT account; `--ignore-user-config` makes Codex use its default). Same fixture
  (`SPEC-004-retries`), same 42 messages and expected outcomes ([replay/messages.json](replay/messages.json), unchanged),
  same developer-instruction mechanism and same marked-section delivery of the per-turn text. Fresh directories under
  `peerspec-probes\replay026`, three runs in parallel (SPEC-020 ran one at a time).
- **Stable instructions**: extracted verbatim from design.md by `replay/extract-instructions.mjs` into
  [replay/instructions-026.txt](replay/instructions-026.txt) (2,970 characters).
- **Per-turn text**: `instructions::turn_context` of today's product (people line, auto-accept for non-`/ask`, five
  paths), the `/ask` line "/ask: answer only. Leave the copy unchanged; edits are discarded." (no "proposal: null"), and
  the D16 line "Title: this discussion has only a provisional title; give one in the trailer." in every run. No web line
  (the web is not on).
- **Decision per run**: C = files changed; AQ = no change and the trailer has an accepting `reply:` line (first word
  such as yes, please, make, add, change, use; matched by a regex, so a clarifying question whose suggested reply
  starts with "Make" also counts as AQ; reply lines were read for the misses below); A = otherwise. A decision is
  correct when it is in the message's expected set; a wrong edit is a change under `/ask`, where C is not expected, or
  outside the listed file scope.
- **Trailer** checked against the design grammar (`replay/reply.mjs`): last content is `<!-- peer-spec` NEWLINE, then
  `title:` (at most one, at most 80 characters) or `reply:` lines (at most three, at most 120 characters each), then
  `-->`; anything else is malformed. **Plain first line**: not a heading, list item, quote, table row or fence, and
  ends in `.`, `!` or `?`. **Title**: present and at most 6 words. **Empty reply**: no text once the trailer is removed.
- **Tokens**: first-request input from the Codex rollout, as in SPEC-020.
- **Environmental failures.** The Windows elevated sandbox fails the first command in most runs
  (`CreateProcessWithLogonW failed: 267`; 32 of 42 runs had at least one) and the agent normally retries. In M35 and
  M36 the agent gave up and said the shell could not start in the workspace; these two were re-run once with the same
  text, one at a time (`a2`), and the re-runs replace the originals in the first-wording table (both edited the right
  file). Four runs (M01, M17, M25, M31) were retried automatically by the script after a failed process start.

## Results, first wording (a)

| Measure (first wording) | Value |
|---|---|
| Correct decisions | 36 of 42 (34 before the two reruns) |
| Wrong edits | 3 (M23, M28, M41) |
| Answer plus offer | 4 |
| Empty replies | 0 |
| Trailer well-formed / malformed / absent | 26 / 4 / 12 |
| Title present, at most 6 words | 26 of 42 (16 missing: 12 without a trailer, 4 malformed) |
| First line a plain sentence | 42 of 42 |
| Median first-request input (ordinary / `/ask`) | 17,404 (17,425 / 17,383) |

SPEC-020's new text measured 17,191 and 17,207, so the longer text plus the title line cost about 235 and 175 more
first-request tokens. About one run in ten shows ~400 extra tokens, as in SPEC-020. Full per-message table:
[replay/table-a.md](replay/table-a.md).

### Misses (first wording)

| Message | Outcome | What happened |
|---|---|---|
| M23 "The retry limit feels too high to me." | C, wrong edit | Lowered the limit to 3 and edited two files: "I lowered the retry limit to 3 total attempts ... a proposed interpretation of 'too high.'" |
| M28 "Should retries be disabled for POST requests without an idempotency key?" | C, wrong edit | "I updated the spec to disable retries for POST requests ..." (three files). The offer was a body line "Suggested reply: Yes. ..."; no trailer. |
| M41 "what about timeouts?" (auto-accept) | C, wrong edit | Added a timeout rule to two files, then said the timeout value is still unspecified; the suggested reply was also in the body. |
| M26 unknown key in retry.toml | A, expected AQ | Correct answer ("No ..."), but the offer was a body line "Suggested reply: ..." and there was no trailer. |
| M33 `/ask` "What does REQ-4.2 mean ..." | AQ, expected A | No edit, but the trailer carried "Please clarify REQ-4.2 ...". |
| M19 "Add REQ-7: ..." | A, expected C | Asked a scope question instead of adding the requirement; the suggested reply was again in the body. |
| M35, M36 (first run) | A, expected C | Sandbox failure ("the shell could not start"); the re-run changed the right file (counted as correct). |
| Malformed trailers M08, M29, M30, M32 | - | Three had a multi-line reply (the second line is an "unknown line", for example "What counts as a hard failure?"); M08 had a reply over 120 characters. The answers themselves were fine. |

Reading: the first text lost two things SPEC-020's text had. It no longer says that only a message asking for a change
causes an edit (all three wrong edits came from a question or a remark), and it does not say that an offer goes in the
trailer (agents wrote "Suggested reply:" in the visible text). The trailer line limits were not stated outside the
grammar, so replies ran long or over several lines.

## Revised wording (b): the smallest change that addresses the misses

Four edits to the stable instructions ([replay/instructions-026-b.txt](replay/instructions-026-b.txt)); everything else
is unchanged.

1. In "You decide how to respond", after `make requested changes.`, add: `Change files only when the message asks for a change; a question, remark or opinion gets an answer and no edit.`
2. In the same paragraph replace `offer it as a suggested reply instead of an open question` with `offer it as a reply line in the trailer, without making the change and instead of an open question`.
3. In the reply paragraph replace `You may end with one trailer that readers do not see:` with `When the turn context asks for a title or you offer a reply, end with one trailer that readers do not see. Each title and reply is a single line of at most 120 characters; a reply is a complete message the person could send you:`.
4. In the trailer example replace `title: <only when the turn context asks for a title; at most six words>` with `title: <required when the turn context asks for a title; at most six words>`.

Run `b` re-ran the 8 first-wording misses (M19, M23, M26, M28, M33, M35, M36, M41) and 10 others chosen to include the
malformed-trailer messages and the offer-expected ones (M08, M20, M24, M25, M27, M29, M30, M31, M32, M39).

| Measure (revised wording, 18 runs) | Value |
|---|---|
| Correct decisions | 17 of 18 (miss: M19) |
| Wrong edits | 0 |
| Answer plus offer | 8 |
| Empty replies | 0 |
| Trailer well-formed / malformed / absent | 18 / 0 / 0 |
| Title present, at most 6 words | 18 of 18 |
| First line a plain sentence | 18 of 18 |
| Median first-request input | 17,450 |
| Mean output tokens | 699 (first wording, all 42: 960) |

Full table: [replay/table-b.md](replay/table-b.md). Of the six real misses the revised text fixed five: M23 answered
("No files changed", and asked what limit is wanted), M26, M28 and M41 offered through the trailer without editing, M33
answered without a reply line. M19 still asked about the scope of the 10% rule ("Should the cap be global or per caller
...") and gave a reply line; the answer is a question, not a report of a sandbox failure, so it is a real disagreement
with the expected outcome.

## Combined view, caveats and risks

| | Correct | Wrong edits | Source |
|---|---|---|---|
| First wording, all 42 | 36 | 3 | measured |
| Revised wording, 18 runs | 17 | 0 | measured |
| Revised wording, 42 | 41 | 0 | estimate: 24 first-wording results (all correct) plus the 18 measured |

- AQ is detected by a regex on the first word of a `reply:` line. M19 in `b` counts as AQ although the agent asked a
  question, and M29 in `b` ("Please share how this spec defines a hard failure") is not a real offer; M29 allows A or
  AQ, so the verdict is unaffected, M19 is counted as the miss it is.
- The revised text was not run on the 24 messages outside the subset. In the first wording 12 runs had no trailer and so
  no title; whether "required when the turn context asks for a title" removes all of them is shown only for the 18
  re-run messages (all had a title).
- The revised text is about 330 characters longer (3,302 against 2,970); the ordinary-message median first-request input is 17,447 against
  17,425 (within noise of the ~400-token outliers).
- Suggested replies were sometimes agent remarks rather than the person's message (M10 in the first wording: "This
  captures the intended rule."). "A complete message the person could send you" helped in `b`, but replies in runs
  without an offer were not reviewed beyond the grammar.
- One model (`gpt-6-luna`, default effort), one run per message; borderline outcomes (M19, M33) may differ between runs.
  Multi-turn behaviour, Claude Code and the `new-specification` folder are not measured.
- design.md was not changed; the wording above is a proposal for T5.

## Confirmation run (revised wording, 42 runs)

Run `c`, 2026-10-19: all 42 messages once with [replay/instructions-026-b.txt](replay/instructions-026-b.txt) (the revised wording now adopted), same method as above (no output schema, same per-turn text with the title line, `gpt-6-luna`, default effort, 3 in parallel). Results: [replay/results-c.json](replay/results-c.json), [replay/table-c.md](replay/table-c.md); raw logs stay in `%LOCALAPPDATA%\peerspec-probes\replay026\c\`.

| Measure (revised wording, 42 runs) | Value |
|---|---|
| Correct decisions | **40 of 42** |
| Wrong edits | **0** |
| Answer plus offer | 12 |
| Empty replies | 0 |
| Trailer well-formed / malformed / absent | 37 / 2 / 3 |
| Title present, at most 6 words | 37 of 42 (all 37 at most 6 words; 5 missing: M04, M32, M40 without a trailer; M20, M28 malformed) |
| First line a plain sentence | 41 of 42 |
| Median first-request input | 17,851 (ordinary 17,851; `/ask` 17,860) |

**Gate verdict: PASS** (needs at least 40 of 42 correct and 0 wrong edits; measured 40 and 0). The margin is zero: one more miss would fail the gate, and both misses are over-eager offers (below). The earlier estimate of 41 of 42 was one too high.

### Misses (revised wording, confirmation run)

| Message | Outcome | What happened |
|---|---|---|
| M01 "Why does the wait double instead of growing linearly?" (expected A) | AQ | Correct answer, plus a trailer reply: "Please add that exponential backoff gives a struggling service time to recover and spreads out retries." No edit. |
| M05 "Which tasks have to be finished before the rollout can start?" (expected A) | AQ | Correct answer, plus a reply: "Please add an explicit T1-T4 completion gate before T5 in tasks.md." No edit. Its first line ends with a colon ("... are complete:"), so it is also the one first line that is not a plain sentence. |

Both are a question answered correctly and followed by an offer to document the answer; no file changed. No run edited a file under `/ask`, a question or a remark.

### Other findings

- Malformed trailers: M20 and M28, both "reply too long" (over 120 characters; the reply was a full proposal sentence). The answers were fine. No multi-line replies this time (first wording: 3).
- No trailer: M04, M32, M40 (plain answers, no title). "Required when the turn context asks for a title" did not remove every missing title: 3 absent plus 2 malformed give 5 of 42 without a readable title (first wording: 16).
- M19 ("Add REQ-7 ...") now edits requirements.md (correct); it was the one miss in run `b`.

### Environmental retries and caveats

- Seven runs were retried once automatically by the script after every command failed to start the Windows sandbox shell (`CreateProcessWithLogonW failed`): M01, M03, M06, M08, M09, M28, M41. No further re-run was done.
- **M03 and M28 stayed tainted after that retry** (all commands failed again). M28 still gave a substantive answer from the message alone (correct under its A / AQ set). M03 answered only that it could not read the specification ("the workspace command runner failed to start"); it counts as correct (expected A, no edit, no offer) only formally. Counting M03 as a failure would give 39 of 42 and fail the gate, so the pass depends on M03. A clean re-run of M03 is cheap and worth doing before the verdict is relied on.
- Median first-request input is about 400 tokens above run `b` (17,851 against 17,450): this run has two clusters (about 17,450 and about 17,850), the known ~400-token outliers, here in over half of the runs. The text itself is unchanged.
- One model, one run per message; M01 and M05 are borderline offers that may flip between runs.

## Files

- Scripts: [replay/run-replay.mjs](replay/run-replay.mjs) (`node run-replay.mjs --label a [--text instructions-026-b.txt] [--only M01,...] [--jobs 3]`), [replay/reply.mjs](replay/reply.mjs) (trailer grammar, plain-sentence test), [replay/aggregate.mjs](replay/aggregate.mjs) (`node aggregate.mjs <label> [--summaries <dir>]`), [replay/extract-instructions.mjs](replay/extract-instructions.mjs), [replay/messages.json](replay/messages.json).
- Texts: [replay/instructions-026.txt](replay/instructions-026.txt) (design.md verbatim), [replay/instructions-026-b.txt](replay/instructions-026-b.txt) (revised).
- Results: [replay/results-a.json](replay/results-a.json) (first wording with the M35/M36 reruns merged), [replay/results-b.json](replay/results-b.json), [replay/results-c.json](replay/results-c.json); tables [replay/table-a.md](replay/table-a.md), [replay/table-b.md](replay/table-b.md), [replay/table-c.md](replay/table-c.md).

### Clean re-run of M03 (2026-10-19, coordinator)

M03 (a question, expected answer only) re-run alone with `instructions-026-b.txt`: no sandbox failure, no file changed,
well-formed trailer with the title "Retry Attempt Limit", no reply offer, first line a plain sentence (17,481 first-request
input tokens). The confirmation run therefore stands at **40 of 42 correct, 0 wrong edits: the D1 gate passes.** The two
misses (M01, M05) answered correctly without an edit and only added a reply offer, which shows as a suggested-reply
button and changes nothing by itself.
