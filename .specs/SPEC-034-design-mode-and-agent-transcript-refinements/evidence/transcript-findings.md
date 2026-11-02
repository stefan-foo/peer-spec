# Agent transcript: where the reported issues live (code reading, 2026-11-02)

These findings come from reading the code, not from running it. They have not been checked against a captured OpenCode stream yet.

## Rendering

- The transcript is HTML built in `desktop/src/features/discussions/transcriptMarkup.ts` and shown by the shared renderer (`renderer/renderer.js`, `renderer/reader.css`).
- The working section ("Cooking… 0:53") is built by `runningSummary` (:148-162) and `workMarkup` (:178-224).
  - Its steps stay hidden until the section is expanded.
  - The streamed interim answer (`.discussion-work-interim`) is always visible below the steps.
- Step rows are built by `workStepMarkup` (:92-106). A "Thought" row is a ReasoningSummary step, italic through `reader.css:269`.
- A step's status is shown by `workLineModel.ts:236-241`: "In progress" while the step has no end time and the run is active, otherwise "Completion not reported".

## T1 — the italic "In progress" rows

- These rows are OpenCode **reasoning** parts. Claude models run with thinking (`preferred_efforts` "high" for anthropic). Plain text parts never become steps.
- OpenCode 1.x over ACP: `agent/providers/acp/turn.rs:595-598` always sets `ended: false` ("ACP sends no reasoning-part completion event"). No code ever ends the step, so it stays "In progress", and after the run it reads "Completion not reported".
- OpenCode 2.x (server) ends the step on `session.reasoning.ended` (`opencode/server/turn.rs:918-934`).
- Reasoning already sits inside the collapsed working section, as in T3 Code, where reasoning is a work entry rather than a message. The bug is the status that never ends, not where the rows are placed.

## T2 — interim text glued to the answer

- In OpenCode over ACP, `acp/turn.rs:614` (`self.text.push_str(text)`) appends every `agent_message_chunk` of the whole turn into one string, with no separator.
  - That string is both the preview and the posted answer (`FinalOutput::parse(&self.text)`, :431).
  - So "Now check the variant." became the start of the answer, glued to "I refined…".
- OpenCode 2.x joins text parts with a blank line (`Text::joined`, `server/turn.rs:473-486`). It still posts all interim text as part of the answer.
- Codex posts only its `final_answer` item (`codex/output_items.rs`). Claude Code posts only `result.result`.

## T5 — screenshots today

- Screenshots are taken automatically. The run worker calls `look_again_after_run` (`agent.rs:2190`) after a completed design-request run that has the look-again option on and a proposal touching a request screen (`design/look_again.rs:365-440`).
- The host renders each screen off-screen in CEF (`peer-spec-desktop/src/design_capture/look_again.rs:101-170`).
- `post_check` (`design/look_again.rs:585-607`) then:
  1. posts a Peer Spec message, "How it looks at W × H", with the pictures attached;
  2. admits a follow-up turn of the same agent that acts on that message.
- No screenshot tool exists that the agent can call itself. MCP tools come only from extensions (`capture.rs:2452`).
- Thumbnails and click-to-enlarge already exist: `transcriptMarkup.ts:375-446` and `AttachmentPreview.tsx`.

## T10 — what agents can show today

- Question forms, with options, "Something else…" and free text:
  - core: `agent/types.rs:574-599` and `questions.rs`;
  - interface: `QuestionForm.tsx`.
- Who can ask them:
  - Claude Code through `AskUserQuestion`;
  - Codex through request-user-input;
  - OpenCode 2.x through `form` events;
  - OpenCode 1.x over ACP only for approvals.
- Suggested replies: up to 3 in the reply trailer (`output/reply.rs`). The interface uses only the first.
- There are no option cards with visual previews.
