# SPEC-020 — One conversation model for people and agents

Status: **Draft, 2026-10-16.** Decisions D1–D8 and the answers under "Recorded with the user" come from the
user's review of the proposal packages on 2026-10-15/16. Open questions Q1–Q3 keep their proposed default until
answered. Implementation is authorized only for what the user's prompt names. Tasks: [tasks.md](tasks.md). Design
notes: [design.md](design.md). Visual proposal (open in a browser; read "Package 1, One composer" and its panels
1a to 1i): [design/proposal.html](design/proposal.html). It is the reference for look and density; this
document wins where they differ (the page still shows packages 2 and 3, which are not chosen).

## Outcome and scope

Talking to an agent works the same alone and in a shared specification, and nobody tags every message. The
composer has one **To** chip (Chat, Your agent, another person's agent) that stays where you put it. The agent
decides whether a message is a question or an instruction. Whose agent answers whom is always visible. The
instructions the application gives agents are revised so agents are freer, know their environment and cost fewer
tokens.

In scope: the desktop interface (`desktop/src/features/composer`, `discussions`, `review`, `agent`), the core
composer state and agent request path (`crates/peer-spec-core`), the app-supplied agent instructions and default
prompt templates, feature documentation and e2e scenarios. macOS: core best-effort, no Swift screen (FFI is not
maintained).

Out of scope (recorded as later): change-request cards and a request queue (design documents), agent threads as
a discussion type, a private side channel to your agent, agents that decide on their own when to speak, the HTML
design before/after view (only its slot on the card is reserved).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-016 | Edit turns, the private workspace, proposals, review, auto-accept and Revert stay. **Override (D7, if Q1 is approved):** the all-or-nothing staleness refusal is replaced by a merge when a change is applied. The "Agent mode" setting (separate sessions, edits in order, one session) is retired or reduced. |
| SPEC-009 / SPEC-018 | Collaboration, roles, owner approval of requests to another person's agent and presence stay. **Override:** labels and cards for those requests (D5, D6). |
| SPEC-015 | The desktop composer and pointer modes (C, A, E) are changed by D1–D3. The Discussions panel layout stays. |

Frozen specifications are not edited; this one wins where it conflicts.

## Decisions

### Recorded with the user

| ID | Decision |
|---|---|
| D1 | One **To** chip replaces the Agent tag, the "@ Agent" button, the Ask and Edit control and the "Still asking your agent" dim state. Choices: **Chat** (people only, no agent runs; "Note" when alone), **Your agent**, and each other person's agent (always listed, with the reason when unavailable). The choice is kept per person and discussion and sticks until changed. The empty-message placeholder says what the next message does and a row of key hints shows the useful shortcuts. |
| D2 | The agent decides whether a message asks or instructs. Explicit instructions go straight to a change. A question whose answer implies a change ends with "Make this change?". `/ask` means answer only. `/chat` and `/agent` set To and vanish from the text. `/edit` is removed. `@person` only mentions. Typing `@agent` sets To. Alt+1 toggles Chat and Your agent. |
| D3 | Defaults: a private discussion starts on Your agent. A shared one starts on Chat, or on Your agent when it started as an Ask. In the document, pointer keys **C** (Chat) and **A** (Your agent) stay; **E** is removed. |
| D4 | With Your agent as To and an empty field, Send becomes Play ("Continue conversation") and the agent responds to what was written since. |
| D5 | Labels are worded for the reader: "to your agent", "to Anna's agent". An agent answer shows "Replying to ‹name›". Agents are named in text, never with an avatar or icon. A chip is tinted by whose agent it is. |
| D6 | A request to another person's agent is one card under the question for both people: the owner sees Decline and a split **Approve** whose menu has "Always allow ‹person›"; the requester sees "Requires ‹Owner›'s approval", then Cooking, then the answer. Allowing a person to ask your agent also lets your agent read that person's messages as context. |
| D8 | Review: auto-accept with Revert stays. The change card lists each changed file with "+n −m" (total in the title); a file expands below its row to a diff that scrolls. An applied card collapses to one line once the chat has moved on (a card that still needs a decision never collapses). The document shows nothing of a pending change; the review page shows it ("Changes" and "In document"). Large changes are expected: cards never show only the first lines. |
| D10 | (2026-10-16) To stays "‹Person›'s agent" across navigation and restart (stored with the composer preferences). When the discussion opens and that agent is unavailable (owner offline, not brought in), To switches to Your agent and a short notice by the composer says why; this refines REQ-128.5 for the opening case. |
| D11 | (2026-10-16) An agent answer carries whom it replies to, shared with collaborators, so "Replying to ‹name›" is right for every agent. Compatibility with older builds is not a goal: stored and shared formats may change without serving older builds (migrations may later be consolidated). |
| D12 | (2026-10-16) Settings holds only what people will change or want to see: no read-only "What agents are told" section. The exact text an agent received is visible in that run's details ("Instructions sent"); this narrows REQ-132.3 to the run's details. |
| D13 | (2026-10-16) The app is treated as having no existing users: no compatibility work for saved data or older builds. Saved prompt templates get no "previous default" detection; T1 decision 4 is withdrawn. |

### Proposed (needs the user)

| ID | Decision |
|---|---|
| D7 | Every agent run works on a private copy. Asks stay parallel. When a run ends with changes, they are merged with the current version: different places apply as one change that says "also changed by ‹Name›'s agent"; an overlap applies nothing and shows a conflict card (Rerun on latest, Open review, Discard). Never partial. |
| D9 | Review is held even with auto-accept on when a large share of a document changed, a file is deleted or renamed, or a design document is touched (thresholds: Q2). |

### Open questions (proposed defaults apply until answered)

| ID | Question | Proposed default |
|---|---|---|
| Q1 | D7 changes documented collaboration behaviour and a core contract. Approve it? | Not approved. Until answered, keep today's staleness refusal and Agent mode; do T1–T5 only. |
| Q2 | What holds a change for review (D9)? | A quarter of a document's lines, any delete or rename, any design document. Test over the last 50 applied changes. |
| Q3 | Messages of people you have not allowed: does your agent read them? | No. It reads your messages and those of people allowed to ask it. |

## Terms

- **To** — who the next message goes to. **Chat** — the people in the discussion. **Receipt card** — the card of an
  applied change. **Held change** — a change that needs review although auto-accept is on.

## Requirements

### REQ-128: Addressing

1. The composer SHALL offer exactly one recipient control (D1). No other control, token or dim state SHALL decide
   whether an agent runs.
2. A message sent with To = Chat SHALL start no agent run, in a private or a shared discussion.
3. The core SHALL store To per person and discussion with the draft, restore it after navigation and restart, and
   apply the defaults of D3 when none is stored. A missing or invalid stored value SHALL be a typed state, not a
   silent default.
4. Slash commands, `@agent`, Alt+1, pointer keys and the Play button SHALL only set To or send as D2–D4 say.
5. Sending to another person's agent SHALL be refused with a visible reason when that person is offline or has not
   brought an agent; the chip SHALL still list it.

### REQ-129: Intent and conversation

1. The agent SHALL be able to answer, propose changes, or both, in one turn without the interface or the prompt
   fixing the mode. A message under `/ask` SHALL never produce a proposal.
2. A change shall remain a proposal that reaches the specification only through review or explicit auto-accept.
3. Play SHALL send the agent the messages written since its last turn (D4, D6 context rule).
4. An answer SHALL carry whom it replies to; the label of a message SHALL be derived at render time from its
   existing target and the reader.

### REQ-130: Requests to another person's agent

1. The request card SHALL be one card per request, placed under the question, with states: waiting for the owner,
   approved and cooking (with the owner's checkout when it differs), answered, declined.
2. "Always allow ‹person›" SHALL set the existing per-person override (SPEC-018) and name the context rule of D6.
3. The owner's agent SHALL read only messages permitted by D6 and Q3.

### REQ-131: Review cards

1. Cards SHALL follow D8. Collapsing SHALL apply to applied changes only. The document SHALL NOT mark a pending
   change outside the review page.

### REQ-132: Agent instructions and default prompts (revision by the strongest available model)

The instructions the application gives agents, which the user can neither see nor edit, SHALL be audited and
revised in two steps, the first reviewed by the user before the second starts.

1. **Audit.** Produce `evidence/instructions-audit.md` listing every application-supplied instruction and prompt:
   location, who sees or edits it (hidden, visible, editable), when it applies, its size in tokens. At least:
   `DEVELOPER_INSTRUCTIONS` in `agent/continuity.rs`; `additional_context` and the action lines in
   `agent/capture.rs`; the default `AgentPromptTemplates` in `agent/prompts.rs`; `agent/review_comments.rs`;
   `agent/refinement.rs`; `agent/steering.rs`; project and creation prompts; the Claude provider's system prompt
   (`providers/claude/invocation.rs`) and the Codex thread/turn start (`providers/codex/thread.rs`, `boundary.rs`).
2. **Proposal.** Propose revised text with these aims, each judged against the audit:
   - Agents are freer: keep only what safety, the sandbox and the output contract need as rules; state everything
     else as facts about the environment, not steps to follow. No instruction fixes Answer versus Edit.
   - Agents understand their environment: what the specification and private copy are, how changes are proposed,
     reviewed and applied (including auto-accept and merging), who is in the discussion, who wrote this message
     and to whom it was addressed, that answers are visible to all, what the user's repository instructions
     already say, and what is denied.
   - Efficient: short, no repeated per-turn text, a stable prefix that caches, references instead of pasted
     content where the agent can read the file, and a measured token count before and after.
   - Default templates for comments, ask, edit-request and steer are rewritten for one composer: the message,
     anchor or selection context and `/ask`, with no wording that presumes a mode. Users' saved templates are
     never changed or reset silently (versioned file, typed errors).
3. **Visibility.** The full effective text the agent receives SHALL be viewable read-only by the user (Settings and
   the run's details). Whether part of it should become user-editable is for the proposal to recommend; it is not built here.
4. **Containment.** The sandbox facts (readable and writable locations, no network, untrusted input) SHALL be
   preserved in meaning. Changing `DEVELOPER_INSTRUCTIONS` changes a context's continuity boundary (SPEC-016
   REQ-105.6): the proposal SHALL say how existing contexts continue, and a policy-version change needs the user.
5. **Evidence.** Replay at least 30 recorded or written messages (questions, instructions, ambiguous ones, a
   "restructure the spec" request) against old and new text and report: answer versus change decisions, wrong
   edits, token counts. Real provider calls are a deliberate choice and need the user's go-ahead.

## Scenarios

| ID | Scenario |
|---|---|
| SCN-392 | Alone: "Add a rule that retries stop on a hard failure" produces a change; "what about timeouts?" is answered; To never changes and no tag is used. |
| SCN-393 | Shared: Alex sends to Chat, then chooses Your agent once; later messages go to the agent. Anna writes; the chip stays and offers one "Switch to Chat". |
| SCN-394 | Alex asks Anna's agent: the card reads "Requires Anna's approval"; Anna approves from the split button; the answer says "Replying to Alex". |
| SCN-395 | (D7, if approved) Two agents change different parts: one change, "also changed by". Overlap: nothing applied, conflict card for both. |
| SCN-396 | An empty field with Your agent shows Play; pressing it makes the agent respond to Anna's latest message. |
| SCN-397 | A 20-line applied change followed by chat collapses to one line; a held change stays open. |
| SCN-398 | The audit and proposal exist, the effective instructions are visible read-only, tokens per turn are lower and no containment fact is lost. |
