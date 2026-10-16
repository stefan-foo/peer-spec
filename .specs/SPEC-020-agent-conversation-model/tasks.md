# SPEC-020 tasks

Status: Draft, 2026-10-16. Each task needs the user's authorization; the prompt that starts the work names which.
Sizes: S under half a day, M about a day, L two to three days. Windows checks: `pwsh scripts/test-core.ps1 -p
peer-spec-core <filter>`; desktop from `desktop/`: `npm run typecheck`, `npx vitest run <paths>`; e2e:
`pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>`. macOS not run.

```text
T1 → T2 → T3 → T4 → T5 → T7        T6 only after the user answers Q1
```

| Task | Work | Owner and model | Gate |
|---|---|---|---|
| T1 (M) | Instruction audit and proposal (REQ-132.1–132.2, 132.4): `evidence/instructions-audit.md` and `evidence/instructions-proposal.md` with old and new text and token counts. No product code. | Strongest available model, high effort. | **User reviews before T2.** |
| T2 (M) | Apply the approved revision: instructions, default templates, output contract (REQ-129.1), read-only visibility (REQ-132.3), replay evidence (REQ-132.5). | Opus medium or high. | Policy-version or schema change needs the user. |
| T3 (L) | To chip, defaults, stickiness in the core draft, slash, Alt and Play, placeholders and key hints, pointer keys C and A, remove the tag bar and E (REQ-128, REQ-129.3). Answer "Verify before editing" 1 and 2 first. | Opus medium. | A schema change needs the user. |
| T4 (M) | Reader-relative labels, "Replying to", the request card with split Approve and the context rule (REQ-129.4, REQ-130). | Sonnet high or opus medium. | None. |
| T5 (M) | Review cards: file rows, expand below, scroll, collapse rule, review page, held tier (REQ-131, D9 with Q2). | Sonnet high. | None. |
| T6 (L) | Merge at apply time, conflict card, retire Agent mode (D7). | Opus high. | **Q1 approved.** |
| T7 (S) | `docs/features/{discussions,collaboration,agent-and-proposals}.md`, e2e scenarios for SCN-392 to SCN-397, results and what was not validated. | Sonnet. | None. |

Evidence for each task goes in `evidence/`. Do not edit frozen specifications. Do not push.

## Progress

- **T1 — done 2026-10-16, awaiting the user's review.** [evidence/instructions-audit.md](evidence/instructions-audit.md)
  and [evidence/instructions-proposal.md](evidence/instructions-proposal.md). Documents only: no code, build or
  tests. Token counts are characters ÷ 4 (no tokenizer installed). Open for T2: whether a stale proposal under
  manual review is refused and rerun (check `review::apply_agent_proposal_with_policy`); whether Codex keeps the
  per-turn context in thread history and whether instructions sent on resume replace the stored ones.

- **T2 — done 2026-10-16.** New stable text (`agent/continuity.rs`), per-turn context, creation, review-comment and
  worker texts (`agent/instructions.rs`, `capture.rs`, `review_comments.rs`, `codex/refinement.rs`), default templates
  (`{{comment}}`), author/people/addressee in the capture manifest, repository instructions in full on a context's
  first turn or when changed (pointer otherwise), per-run `effective-input.json` with `agent_run_input` /
  `agent_run_input_entry` and the folded "Instructions sent" line in the run area; Prompts labels "/ask messages",
  "Messages to your agent", "Steer". Not built (D12, D13): a Settings instruction view, previous-default detection.
  Policy version stays 3; a Codex context refuses once with "Peer Spec's agent instructions changed…". Stale changes
  are carried over or shown as a conflict, never "refused and rerun" (text says so). Replay on real Codex
  ([evidence/instructions-replay.md](evidence/instructions-replay.md)): correct decisions 22/42 → 40/42, wrong edits
  21 → 0; its two wording fixes are applied (not replayed again). Validation: `pwsh scripts/test-core.ps1 -p
  peer-spec-core --lib -- agent:: wire::`, `-p peer-spec-desktop --lib`, desktop typecheck/lint/vitest (settings,
  agent, ipc), e2e `node scripts/e2e/run.mjs agent-instructions` (real window). Known failure fixed in T3:
  `wire::tests::skills_and_composer_choices_cross_the_boundary` (pre-existing on main). Not validated: multi-turn
  caching and token effect, Claude Code provider, macOS.

- **T3 and T5 — done 2026-10-16 (one commit; shared generated bindings).** T3: one To chip (`ComposerRecipient`
  chat | own_agent | person_agent, stored in `ComposerPreferences.to`, typed error for a missing or old value),
  defaults (private → Your agent; shared → Chat, or Your agent when it started as an Ask), D10 fallback with a short
  notice, "Switch to Chat" offer (SCN-393), `/ask` (answer only), `/chat`, `/agent`, `@agent`, Alt+1, Play, C and A
  pointer keys (E removed from renderer protocol), placeholders, key hints only while the empty field is focused,
  "Instructions sent" as a button on the run line opening a panel. T5: change card with every file and "+n −m",
  diffs expanding below and scrolling, applied cards fold once someone wrote after them, "In document" in review,
  held tier (`review/held.rs`: deletes/renames, design documents, ≥ a quarter of a document's lines and ≥ 10 lines),
  recorded in a new `held_proposals` table (schema 33, transactional upgrade; older builds refuse the store).
  Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations:: agent:: wire:: review::
  renderer_protocol held presentation scheduling revert` (644 passed; Claude provider tests rerun after building
  fake-claude: 31/31), `-p peer-spec-desktop --lib` (47), desktop typecheck, lint, vitest 463/463. Not yet run:
  Tauri build and e2e (T7 updates the scenarios that use the old tag bar, Ask/Edit and in-document marks), macOS.

- **T4 — done 2026-10-16.** Reader-relative labels ("to your agent", "to ‹Name›'s agent"); agent answers record
  `messages.replies_to` (added in the same schema 33 upgrade, shared both ways in `MessagePostedBody` /
  `PostMessageInput`) and show "Replying to ‹name›"/"Replying to you" in shared discussions; one request card under the
  question (`AgentRequestCard.tsx`): owner sees Decline and a split Approve with "Always allow ‹person›" (sets the
  per-person override), others see "Requires ‹Owner›'s approval", "Cooking…" (with the owner's checkout when it
  differs) or "Declined"; agent context rule (D6, Q3) in `capture_messages`. Validation: `pwsh
  scripts/test-core.ps1 -p peer-spec-core --lib -- conversations:: agent:: collaboration:: storage wire::
  renderer_protocol review::` (938), `--test baseline_store` (6), `-p peer-spec-desktop --lib` (47), desktop
  typecheck, lint, vitest discussions/composer/collaboration/review (365). Known gap: a requester is not told when an
  approved run fails (card stays on "Cooking…"). Not run: Tauri build, e2e, macOS.

- **T7 — done 2026-10-16.** Docs: `docs/features/discussions.md`, `agent-and-proposals.md`, `collaboration.md`,
  `reader.md`, `settings-and-storage.md`. New e2e scenarios `composer-recipient` (SCN-392, single-app SCN-393),
  `composer-play` (SCN-396), `change-card-folding` and `change-card-held` (SCN-397), `agent-instructions`; 18 existing
  scenarios moved to the To chip, request card and change card. All 23 passed on Windows (two-app ones included)
  after `pwsh scripts/run-desktop.ps1 -BuildOnly -SkipFrontend`: `node scripts/e2e/run.mjs <scenario>`. Fixed on the
  way: applied cards did not fold (decided presentations not re-read), key hint said Ctrl+Alt+1; approved requests
  whose run fails become `Unfinished` ("Didn't finish") for the requester (schema 33 step rebuilds
  `message_agent_outcomes`; unit tests only). Not covered on screen: D10 notice on open, "Didn't finish", SCN-394 and
  SCN-395 (T6 not authorized); SCN-392 uses scripted fake providers, so the agent's own answer-or-change choice is
  covered by the T2 replay only. macOS not run.

## Verify before editing — answers

| # | Answer |
|---|---|
| 1 | In the core, not the interface: `DiscussionComposerMode` (`comment`, `ask`, `agent`) and `request_action` inside `ComposerPreferences` (`conversations/preferences.rs`), stored as JSON text in `drafts.composer_preferences` (unposted) and `conversations.composer_preferences` (per discussion). Another person's agent as target (`requestOwner`) is not stored; the interface rebuilds it from the agent token in the draft. Preferences are local to each person's store, so "per person" holds by construction. Storing To needs no new column or `SCHEMA_VERSION` change: an optional `serde(default)` field in the JSON; `deny_unknown_fields` means an older build cannot read a preference that sets it. |
| 2 | `composerAdvice.ts` `showsResumeAction`: empty field, mode not `comment`, a human message exists; enabled by `canResumeConversation`. Click → `continueConversation()` → `latest_human_message` + `begin_agent_action` with the newest local human message as trigger. On a continued context `write_turn_context` sends the human messages not yet in `agent_continuity.sent_messages` (a delta since the context last saw them); a re-sent trigger becomes "Continue this discussion from the last reply…". |
| 3 | `messages.addressed_action` + `addressed_agent_owner` → `Message.addressed { action, agent_owner: PersonRef{is_self,label} }`; shared as `AgentNote` under capability `agent-requests`. "to your agent" / "to Anna's agent" derive at render time with no wire or schema change. "Replying to ‹name›" is not recorded: an agent answer's id is its run id and the trigger (`action.trigger_message_id`) is only in the local capture manifest, so it is resolvable for your own agent's answers on your device only. |
| 4 | The output schema (`agent/output.rs` `schema()`) already requires `answer` plus a nullable `proposal`. A Request edit turn can answer and propose; an Answer turn skips reading the private copy and refuses a proposal (`output.rs`, "Only a Request edit action can publish proposed source changes"). The provider output schema needs no change; a new intent value would change stored data, the collaborator format and interface types. |
| 5 | Not needed: T6 is not authorized (Q1 open). |
| 6 | Codex stores the full `DEVELOPER_INSTRUCTIONS` in each context's boundary (`providers/codex/boundary.rs`) and compares it on resume, so any wording change makes every existing Codex context ask once to start a new context. Claude Code's boundary records only the contract and policy version. `CONTAINMENT_POLICY_VERSION` (3) is checked strictly (`agent/policy.rs`); a rewording that keeps every containment fact does not require a bump. |
