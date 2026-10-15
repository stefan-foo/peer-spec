# End-to-end harness (Windows)

Drives the real Peer Spec desktop window through the Chrome DevTools protocol (CDP): real mouse
and keyboard input, script evaluation in the window and the reader frame, PNG screenshots and the
console errors of every frame. Plain Node 24 ESM with the built-in `WebSocket` and `fetch`; no npm
dependencies.

## Build the debug app

```powershell
pwsh scripts/run-desktop.ps1 -BuildOnly
```

This builds `%LOCALAPPDATA%\peerspec-target\debug\peer-spec-desktop.exe` (shared Cargo target).
Add `-SkipFrontend` to reuse an existing `desktop\dist` (and to avoid `npm ci` when
`desktop\node_modules` is a junction to another checkout: `npm ci` deletes it first).

## Run

```powershell
node scripts/e2e/run.mjs              # every scenario
node scripts/e2e/run.mjs reader       # one or more by name
```

Each scenario launches its own app with a fresh data directory and a copy of
`fixtures/reading-project` committed into a new Git repository, both under
`%LOCALAPPDATA%\peerspec-e2e\<scenario>-<time>`, outside the repository.
Screenshots and the app's log go to `.build/e2e/<scenario>/`. The run directory is removed after a
passing scenario and kept after a failing one. `PEER_SPEC_E2E_APP` selects another executable.

Keyboard shortcuts are handled by the application page, not by the sandboxed reader frame: a key
pressed with focus inside the frame stays there, except Ctrl shortcuts, which the frame forwards
(the `frame-focus` scenario). A scenario that sends a shortcut after focus may
have moved into the frame (Show in document, a click in the document) calls
`window.focusApplicationPage()` first; `app.quit()` does so before Ctrl+Q.

A launch returns once the interface has mounted (its startup gate exists): a key pressed before
the page's script runs reaches no handler. `app.quit()` does nothing when the app already exited,
so a scenario can quit itself to time it.

`app.restart()` quits and starts the app again on the same data directory (the catalog persists,
the window state starts over). Every protocol command has a 30 s limit and a failure names the
command that went unanswered.

A scenario fails on a missing element, a timeout, an app that does not quit within 20 s of Ctrl+Q,
or any console error, uncaught exception or error log entry that `known-console-errors.mjs` does
not list. Listed errors are printed with their recorded cause; remove an entry once it is fixed.

An app that does not quit, or a launch that never reaches the interface, is ended gracefully first
(`taskkill` without `/F` asks its windows to close, 5 s), then by killing its process tree. After a
kill the harness also ends any `git.exe` whose command line names that run's own Git hooks folder
(`<data directory>\empty-git-hooks`), so a Git the app was starting cannot be left behind
suspended; the failure message lists the ended PIDs. The app's own job (see
`docs/features/repositories.md`) already ends such processes; this covers older builds.

| Scenario | What it does |
|---|---|
| `reader` | Adds the fixture project through Add project (path typed), opens `requirements.md` and `design.md` (table and Mermaid checks in the reader frame; the file strip selects each); in a short window checks the overview track replacing the scroll bar: track and visible part drawn, native bar hidden, a click on the track and PageDown in the document both scroll; then real wheel input over the diagram: a plain scroll at the fitted size scrolls the document, Ctrl+wheel (a pinch) zooms only the diagram, a scroll pans the zoomed diagram, and a document scroll that reaches it mid-gesture keeps scrolling the document |
| `document-links` | Links in a document (requirements.md gets a Links section in the run's copy of the fixture): the Design link in the table selects the Design tab; a link with a heading fragment opens design.md scrolled to that heading; a `#heading` link scrolls within the document; right-click and Shift+F10 on a link show the menu (Open, Open in external app; light and dark screenshots) and Escape closes it; an https link shows its address as tooltip, the click and the menu choice reach the host's `open_external_link` (the command is stubbed in the page, no browser starts), as Open in external app reaches `open_document_externally`; a link to a file outside the specification renders as a link and is not followed |
| `settings` | Ctrl+, then every Settings section |
| `settings-page` | SPEC-015 REQ-094: Settings covers the whole window with Back, its title and no workspace controls, and the workspace is inert; search filters sections and rows and Escape clears it first; the reading size changes the open document; Agent > Models hides a model and a level (the last shown ones are drawn disabled) and a composer then reads "Astra · Low" as plain text (SCN-303; needs the fake-codex binary) |
| `appearance` | The reader with Light and then Dark chosen in Settings > General |
| `home` | Adds the project, restarts the app (Home with its Home row selected, the start composer with no project chosen, no document tools in the title bar), expands the project and shows the specification, restarts again (the window reopens on that specification, its project expanded), then chooses the Home row |
| `discussions` | Posts a block comment (a word chosen in comment pointer mode; the composer closes and the Discussions panel shows the new thread) and a specification-wide one (the panel start field), then checks the panel beside the document at 1200 x 800 (no rail or card in the document, the prose at most 720 px), one list with both kinds (Needs you first when present), a block row opening its thread with the document scrolled to its passage, and the reading position after Ctrl+Shift+D hides and shows the panel |
| `discussion-tether` | With the setting off no tether element exists; turned on in Settings > General, the ribbon's ends are checked against the open pin (from its right side, at its height) and the quoted passage (its left edge and full height), light and dark; a second block discussion on the same paragraph moves it to the new pin; the pin scrolled above the reader leaves as a sliver from the reader's top edge; Back to list removes it and turning the setting off removes the overlay |
| `discussions-panel` | At 1200 x 800 opens a thread beside the document (at least 560 px wide, SCN-296), Expand (the thread takes the document area, which is inert) and Escape twice (restores, then back to the list with the row focused); then the width priority (emulated viewport): at 1100 px both regions stay pinned with the panel at 300 px, at 1000 px the navigator unpins, at 1200 px it returns pinned (SCN-297), and at 800 px the panel floats with Close |
| `comment-anywhere` | SCN-300 (SPEC-015 REQ-090): A in the reader frame enters Ask pointer mode (the A key cap pressed), hovering a word boxes it and a click opens the floating composer in Ask, focused, anchored to exactly that word (`read_draft_anchor`); Alt+1 removes the agent tag (a plain comment, Ask / Edit greyed, Send reading "Start"); Escape cancels the composer and keeps the mode, a second Escape leaves it; a selection shows the Comment, Ask, Edit bar and Edit opens the composer tagged Edit; the Ask / Edit segments take their own width with the same centred padding each (prototype `.mode`) |
| `toolbar` | The title bar: the whole specification title, the file strip (Design, Requirements, Tasks, none cut, the shown one selected, arrow keys, Enter, Ctrl+Tab), the open View menu (zoom value, zoom in and out, Open in editor, Reveal; screenshot), at the default size and maximized, one agent status item (no bell, no Activity button) and its open popover (screenshot), then Home's bare title bar; the bar at 1200, 1000 and 900 px (emulated), dark and light, checked for overflow and overlap |
| `repository` | Sixteen linked worktrees under `.claude/worktrees`, then the Git dialog's Worktrees list: every row keeps its own height (no overlap), the list scrolls, a linked worktree's location starts at the main folder's name; screenshots |
| `review` | Posts a comment on a word (comment pointer mode), publishes two changes through the scripted fake provider; checks the floating review pill ("2 left", the per-file counts in its tooltip, "Change N of M" after stepping), inline slots, the reader's overview marks (a discussion bar and a suggestion diamond, their accessible summary, a wheel over the track scrolling the reader, the discussion mark opening its thread in the Discussions panel) and the file strip's change dots, Previous/Next across documents, block acceptance, Accept all, exact saved source, the dots gone and no reader diagnostics |
| `review-added-deleted` | SPEC-016 REQ-107: the scripted fake provider changes one file, adds one, deletes one and renames one in the turn's workspace and the core derives the proposal; the review pill counts four changes and steps over the passage and the three whole-file blocks (a rename is one block with both names; the bar names New file, Deleted file, Renamed from), a deleted file's document shows its pending removal, Full review shows each kind (light and dark), Accept all installs the files (an added file offered to open, the deleted document closed), and Revert on the thread restores every file byte for byte and the suggestion reads Reverted; screenshots |
| `creation-review` | Adds the project; its start composer in Agent mode posts a request and the scripted fake provider proposes a three-file specification (with `adrs/`); while it works the thread's work line reads "Working · m:ss" with the running command as its live step (SCN-301). Rejects the first proposal (nothing written, the review read-only, the card reading Rejected with Show), asks again in the same discussion, checks the new card (title, revision, file count, Waiting for review) and that nothing exists on disk, then the review: the file list grouped like the document switcher, Read and Source, a subfolder file, an existing folder re-checked by the core as a conflict with Create specification unavailable and the proposed folder available again, light and dark; Create specification writes the exact files, selects the new specification at Requirements, and the moved discussion is open in the Discussions panel with its card Created and first in its list |
| `steer-now` | SPEC-016 T14 at 1200 x 800: during a held fake-Codex turn two follow-ups show Steer now enabled; Steer now on one shows it Sending (its actions disabled, the other row queued, nothing posted), after release the message is posted with the row's id and the row leaves the list; a fake Claude Code session without `msg_lifecycle_v1` has Steer now disabled with the core's reason; light and dark screenshots (needs `fake-codex.exe` and `fake-claude.exe`) |
| `navigator` | SCN-298 (SPEC-015 REQ-087): adds three projects (the fixture copied twice), checks the quiet tree (project headers, one-line specification rows without a path line, one state mark at most), that selecting a specification adds no rows and no document rows, the project ⋯ menu's items, Collapse all (every project collapsed, its specification count shown), that a restart on Home keeps them collapsed, and Expand all; screenshots |
| `usage` | SPEC-012 / SPEC-015 REQ-095: a scripted fake-Codex turn reports 65k of 272k tokens; the discussion's composer shows the pie beside the model chip ("Context 24 percent used"), the core holds no limits until a usage view opens, the popover shows the tokens, model and report time (no Compact now button) and the 5-hour and weekly limits the fake reports; Refresh limits reads again; Escape returns focus to the pie; Settings > Agent lists the same limits under Usage limits (needs the fake-codex binary) |
| `frame-focus` | Ctrl+Tab and Ctrl+Shift+Tab with the keyboard focus in the reader frame switch the document; a long answered discussion (scripted fake provider) opened in the Discussions panel is acknowledged as read by the core within 8 s; the usage popover closes on a click in the transcript frame (needs the fake-codex binary) |
| `quit` | Saves a scripted fake provider whose model listing then never answers (it also keeps a descendant holding its output), restarts, waits until the launch's model discovery asks it, then quits: the app must exit within 12 s |
| `project-discussions` | On a fresh Home: Send disabled with "Choose a project to send" while the composer has no project (text can be written), the project menu (the project, Open project…; screenshot), choosing the project on Home (stays on Home, the text moves in, no agent tag controls, the Send icon button), posting a Comment (opens the project discussion's thread on the project page, the project row selected), Back to the project page (the discussion listed from the project's inbox; light and dark screenshots), opening it from that list, Home keeping the composer's project, and an unsent draft back on the project page after a restart |
| `project-discussion-window` | Posts a project discussion, opens it in its own window (another page of the app, read through the browser's targets), closes the project from its Actions menu and checks that the window closes |
| `people-private` | SPEC-018 T7 (REQ-116), two apps on one computer (a host and a Commenter guest, as in every `people-*` scenario; the host's listener must be allowed by the firewall; needs `fake-codex.exe`; shared steps in `people-steps.mjs`): "Visible to", the lock on an Only me discussion's row and header, Edit greyed with "Edits need a shared discussion" in the guest's private discussion, and nothing private on the other side once a shared discussion synced |
| `people-activity` | SPEC-018 T8 (REQ-117, REQ-119), two apps: "‹Name›'s agent is cooking… N s" counting up on the guest and "‹Name› is typing…" on the host, without overlap or clipping at 1200 and 1000 px |
| `people-agent-requests` | SPEC-018 T9 (REQ-115), two apps: the guest's `@` list offering "‹Host›'s agent", the "‹Host›'s agent" tag, Approve / Decline with the attention badge and row status, "Declined", an approved request that cooks, "Steer my agent", Settings > Agent > "Let others talk to my agent", the person card, and the shared transcript's 16 px / 20 px message gaps at 1200 and 1000 px, light and dark |
| `people-change-card` | SPEC-018 T10 (REQ-120), two apps: the change card of an Edit proposal (file · section, +n −m, excerpt, Accept / Reject for the host, none for the Commenter) |
| `people-references` | SPEC-018 T11 (REQ-121), two apps: `#REQ` references (list, chip in the composer and on both transcripts, a click opening the document) |
| `people-popout` | SPEC-018 T12 (REQ-122.5), two apps: the host's shared thread in its popped-out window ("Open in window", read through the browser's targets, at its default size, light and dark): the typing line, Approve / Decline, Steer my agent and the message gaps |
| `people-join-expiry` | SPEC-018 T4 (REQ-111, REQ-112), two apps: the join request's "· N s ago" and, after the fixed 120 s pairing lifetime, "· Expired" with its actions disabled and the guest's chip failed (waits about two minutes) |
| `match-version` | SPEC-009 D16, two apps: the guest's project is a `git clone` of the host's fixture, so its code watch links it by itself; the host commits on a new `feature/x`; the guest's Different code warning offers Match Alex's version (the arrow lists Switch to feature/x and Open feature/x in new worktree), which fetches from the clone's origin and switches; "You're on feature/x, same as Alex." with Switch back, which returns the checkout to main; the guest's local copy of the shared specification shows Read only; dark and light screenshots |
| `change-card-refresh` | The change card of an Edit proposal (single app, needs the fake-codex binary): a file now exists where the suggestion adds one, so the core has no current preview and the card reads Accept (disabled), Reject, Refresh, Open in review (screenshot; the buttons wrap onto two lines at the panel's default width, printed not asserted); Refresh while still blocked keeps Refresh and a disabled Accept; once the file is gone the app re-reads the preview itself (DocumentChanged) and Accept is available again |

`review`, `review-added-deleted`, `creation-review`, `change-card-refresh`, `steer-now`, the `people-*` scenarios and `quit` additionally require the existing `fake-codex.exe` binary target of `peer-spec-core`,
built with the Windows MSVC/reviewed SQLite environment. Set `PEER_SPEC_E2E_FAKE_CODEX` if it is
not in `%LOCALAPPDATA%\peerspec-target\debug`. A focused core test invocation without `--lib`,
such as `pwsh scripts/test-core.ps1 -p peer-spec-core provider_cache`, builds that binary. The
scenario copies it and its scripted JSON next to the disposable app state; it never calls a real
model service or writes proposal rows directly. Its probe response is simulated exactly as in
the core provider tests and does not validate containment.

## How it reaches the window

Debug builds alone read `PEER_SPEC_E2E_CDP_PORT` (`crates/peer-spec-desktop/src/web_engine.rs`)
and open CEF's DevTools server on 127.0.0.1 at that port. It is a test-only listener: release
builds have no code path to it, and debug builds without the variable keep it off. The protocol has
no authentication, so any local process can drive the app while a harness run is in progress.

With the port open, the debug host also keeps the window visible to Chromium
(`CalculateNativeWinOcclusion` off, no occluded-window or renderer backgrounding). Without that a
run with the display asleep, the session locked or the window covered hung: Chromium marked the
page `hidden`, painted no frames, and dispatched input and `Page.captureScreenshot` waited for
one. After attaching, the harness fails at once if the page is still hidden.

Modules: `cdp.mjs` (protocol connection), `window.mjs` (the window API: `evaluate`,
`evaluateInFrame`, `waitForSelector`, `waitForName`, `waitForText`, `click`, `clickByName`,
`type`, `press`, `screenshot`, `consoleErrors`), `app.mjs` (fixture, launch, quit), `run.mjs`
(runner), `scenarios/*.scenario.mjs` (scenarios; `scenarios/fixture-project.mjs` holds their shared
fixture steps). A new scenario exports `name`, `description` and `run(app)`.

Not covered: Linux (CEF too, untested) and macOS (system WebKit, no CDP), CI, the native folder
dialog (paths are typed instead).
