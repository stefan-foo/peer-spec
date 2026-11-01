# Validation (2026-11-01, Windows 11)

## Core (`pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`)

| Filter | Result |
|---|---|
| `excerpt_replies` | 11 passed |
| `side_chats` | 13 passed |
| `side_chat_start` | 15 passed |
| `collaboration` | 276 passed |
| `capture` | 62 passed |
| `storage` | 101 passed |
| `follow_ups` | 22 passed |
| `preferences` | 36 passed |
| `wire` | 24 passed |
| `conversations` | 61 passed |
| `providers::codex` | 99 passed |
| `providers::claude` | 87 passed |

`agent::continuity::tests::the_instructions_describe_the_policy_and_name_no_integration` fails on `main` since 8dd04d56,
independent of this work.

## Host

- `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`: generated bindings match.
- `pwsh scripts/test-core.ps1 -p peer-spec-desktop the_capability_grants_exactly`: passed. The four new commands had
  been missing from `capabilities/main.json`, so adding a chip and starting a side chat failed in the real window
  ("not allowed"). Found by the e2e scenarios.

## Interface (from `desktop/`)

- `npm run typecheck`: clean.
- `npx vitest run src/features/discussions src/features/composer src/features/home src/features/reader`: 540 passed.
  The failures already on `main` remain: 6 in `DocumentReader.test.ts`; `AgentRequestActions.test.ts` does not load.

## Real window (`pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs message-reply side-chat`)

Both pass, with the fake Codex, at 1200 x 800 and 1800 x 900, light and dark.

- `message-reply`:
  - The bar by mouse and by keyboard.
  - Escape closes only the reply box and adds no chip or draft.
  - Enter adds the chip, which survives leaving the thread.
  - A draft with only chips can be sent.
  - The quote card shows, and revealing its source works.
- `side-chat`:
  - The card is 320 x 480 and bottom-aligned with the panel.
  - The first start forks (`thread/fork`, recorded as `forked`). After a rejected fork, the start uses the transcript
    (recorded as `transcript`, reason `rejected`).
  - The list shows the side chat indented under its parent.
  - Close and Escape close it. Opening the parent never opens it.
  - Expanded browser: a margin column, and the selection bar follows the selection after the layout change.
  - Discussion window: the card sits at the right, 12 px from the edges.

## Not run

- macOS: `./scripts/test-core.sh -p peer-spec-core side_chat`, and the same filters as above.
- A side chat with a real provider (Codex `thread/fork`, Claude Code `--fork-session`). The Claude Code fork itself is
  probed in [claude-fork-probe.md](claude-fork-probe.md).
- Resizing the card by drag, the stacked form, Reduce Motion, LAN sharing between two real computers.

## Known limits

- The hover row's Copy builds excerpt-reply Markdown in the interface, like the core's export does.
- Side chats opened from the Activity popover open as plain discussions.
- From Home, a side chat whose parent is an inline discussion opens the parent without scrolling the document to its
  passage.
- The renderer does not forget its last reported selection when the host clears it. Selecting the identical range
  again within one frame shows no bar.
