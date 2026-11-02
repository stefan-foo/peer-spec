# How other harnesses handle these patterns (research, 2026-11-02)

Sources were read on 2026-11-02. Secondary sources are marked; gaps are listed at the end.

## Interim text and reasoning (T1)

- **T3 Code** (`pingdotgg/t3code`, `apps/web/src/components/chat/MessagesTimeline.logic.ts`):
  - While a run streams, one live activity row shows the latest thought and the active tool.
  - When the run finishes, only the last assistant message stays visible (`deriveTerminalAssistantMessageIds`).
  - Earlier assistant text and all tool rows fold under one row: "Worked for 1m 20s" (`deriveTurnFolds`). Clicking the row reveals them.
  - Interrupted or failed runs are not folded. Question, notification and compaction cards are never hidden.
  - Reasoning is a work entry ("Thinking", then "Thought"), never a message.
- **Tool summaries in T3 Code:** groups read "Read 3 files" or "Ran 2 commands". A single command reads "Ran <program>". Edits show the path, or "path +N more".
- **Claude Code desktop** has three view modes:
  - Normal: tool calls collapsed into summaries, full text responses.
  - Thinking: Normal plus Claude's thinking.
  - Verbose: every step.
- **Codex** tags assistant messages with `phase`, either `commentary` or `final_answer`.
- **OpenCode TUI** has `/thinking` and `/details` toggles.

## Viewed images (T5)

- **Codex TUI:** a "Viewed Image" history cell with the file name (openai/codex PR #4475).
- **T3 Code:** labels image reads separately (`viewedImagePath`), but only for workspace image paths.

## Visual verification (T5)

- **Claude Code desktop:** the agent calls its own screenshot tools. `autoVerify` (on by default, can be switched off per project) verifies after edits.
- **Codex app:** browser use is an agent-called tool.
- **Lovable:** "conservative by default", and runs on request.
- **Practice:** in the tools above, the agent requests the screenshot itself. A screenshot after every edit costs image tokens and clutters the transcript.

## Proposals and questions (T10)

- **Claude Code `AskUserQuestion`:**
  - 1–4 questions per call, each with 2–4 options.
  - Each option has a label, a description and an optional `preview`, in markdown or an HTML fragment.
  - The CLI shows previews beside the option list.
  - An "Other" free-text answer is available.

## Element and point picking (T7)

- **Claude Code desktop:** Select element (Ctrl+Shift+S) attaches the CSS selector and an element screenshot (secondary source).
- **Codex app:** an Annotate mode where you click an element or drag an area, then add a comment.
- **Cursor:** select element passes DOM information to the agent.
- **Lovable:** selected elements become chips in the composer, with Cmd/Ctrl-click for multi-select.
- **v0:** the selection is serialized with the instruction.

## Recommendations

- **Interim text:**
  - While a turn runs, show interim text as normal text.
  - When the turn completes, fold it with the tool rows under "Worked for Xm" and keep the final answer visible.
  - Do not fold interrupted or failed turns.
- **Screenshots:** a tool the agent calls when it needs one, not an automatic screenshot after every edit.
- **Viewed images:** a compact "Viewed image" row with a thumbnail that opens larger.
- **Picking:** send the selector, a crop, the bounding box, the viewport size and the device pixel ratio, plus the click point for a point pick.

## Gaps

- T3 Code's adapter event mapping and its thumbnail component were not read.
- How the Codex and OpenCode desktop apps display interim text was not verified.
- Cursor's screenshot behaviour was not verified.
