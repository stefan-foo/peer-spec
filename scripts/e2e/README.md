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
| `settings` | Ctrl+, then every Settings section (General, Providers, Models, Agent, Prompts, Storage and diagnostics, About); Claude Code's "Allow commands" switch in its Providers details; the "Auto review" switch (right after Web access, off by default, saves at once) for Claude Code and Codex |
| `settings-page` | SPEC-015 REQ-094: Settings covers the whole window with Back, its title and no workspace controls, and the workspace is inert; search filters sections and rows and Escape clears it first; the reading size changes the open document; Models hides a model and a level (the last shown ones are drawn disabled) and a composer then reads "Astra · Low" as plain text (SCN-303; needs the fake-codex binary) |
| `appearance` | The reader with Light and then Dark chosen in Settings > General |
| `home` | Adds the project, restarts the app (Home with its Home row selected, the start composer with no project chosen, no document tools in the title bar), expands the project and shows the specification, restarts again (the window reopens on that specification, its project expanded), then chooses the Home row |
| `discussions` | Posts a block comment (a word chosen in comment pointer mode; the composer closes and the Discussions panel shows the new thread) and a specification-wide one (the panel start field), then checks the panel beside the document at 1200 x 800 (no rail or card in the document, the prose at most 720 px), one list with both kinds (Needs you first when present), a block row opening its thread with the document scrolled to its passage, and the reading position after Ctrl+Shift+D hides and shows the panel |
| `discussion-tether` | With the setting off no tether element exists; turned on in Settings > General, the ribbon's ends are checked against the open pin (from its right side, at its height) and the quoted passage (its left edge and full height), light and dark; a second block discussion on the same paragraph moves it to the new pin; the pin scrolled above the reader leaves as a sliver from the reader's top edge; Back to list removes it and turning the setting off removes the overlay |
| `discussions-panel` | At 1200 x 800 opens a thread beside the document (at least 560 px wide, SCN-296), Expand (the thread takes the document area, which is inert) and Escape twice (restores, then back to the list with the row focused); then the width priority (emulated viewport): at 1100 px both regions stay pinned with the panel at 300 px, at 1000 px the navigator unpins, at 1200 px it returns pinned (SCN-297), and at 800 px the panel floats with Close |
| `comment-anywhere` | SCN-300 (SPEC-015 REQ-090, SPEC-020 D3): A in the reader frame enters the Your agent pointer mode (the A key cap pressed), hovering a word boxes it and a click opens the floating composer To Your agent, focused, anchored to exactly that word (`read_draft_anchor`); Alt+1 switches To to a note (the To chip reads "To: Note", no Ask / Edit control, Send disabled); Escape cancels the composer and keeps the mode, a second Escape leaves it; a selection shows a bar with Chat and Your agent only (no Edit), and Your agent opens the composer To Your agent |
| `toolbar` | The title bar: the whole specification title, the file strip (Design, Requirements, Tasks, none cut, the shown one selected, arrow keys, Enter, Ctrl+Tab), the open View menu (zoom value, zoom in and out, Open in editor, Reveal; screenshot), at the default size and maximized, one agent status item (no bell, no Activity button) and its open popover (screenshot), then Home's bare title bar; the bar at 1200, 1000 and 900 px (emulated), dark and light, checked for overflow and overlap |
| `repository` | Sixteen linked worktrees under `.claude/worktrees`, then the Git dialog's Worktrees list: every row keeps its own height (no overlap), the list scrolls, a linked worktree's location starts at the main folder's name; screenshots |
| `review` | SPEC-020 D8 on top of SPEC-016/018: a scripted fake-provider change to two files is a change card in the discussion's thread ("Changed 2 files") and the document shows nothing of it (no review pill, no inline slots, no overview diamond); Open in review > requirements.md > In document starts the review and Done ends it (the document is bare again), and it can start again; then the floating review pill ("2 left", the per-file counts in its tooltip, "Change N of M" after stepping), inline slots, the reader's overview marks (a discussion bar and a suggestion diamond, their accessible summary, a wheel over the track scrolling the reader, the discussion mark opening its thread in the Discussions panel) and the file strip's change dots, Previous/Next across documents, block acceptance, Accept all, exact saved source, the dots gone and no reader diagnostics |
| `review-added-deleted` | SPEC-016 REQ-107 and SPEC-020 D8: the scripted fake provider changes one file, adds one, deletes one and renames one in the turn's workspace and the core derives the proposal; the thread's change card lists the four files and the document shows no review bar until Open in review > In document starts it; the review pill counts four changes and steps over the passage and the three whole-file blocks (a rename is one block with both names; the bar names New file, Deleted file, Renamed from), a deleted file's document shows its pending removal, Full review shows each kind (light and dark), Accept all installs the files (an added file offered to open, the deleted document closed), and Revert on the thread restores every file byte for byte and the suggestion reads Reverted; screenshots |
| `creation-review` | Adds the project; its start composer (no To chip) posts a request and the scripted fake provider proposes a three-file specification (with `adrs/`); while it works the thread's work line reads "Working · m:ss" with the running command as its live step (SCN-301). Rejects the first proposal (nothing written, the review read-only, the card reading Rejected with Show), asks again in the same discussion, checks the new card (title, revision, file count, Waiting for review) and that nothing exists on disk, then the review: the file list grouped like the document switcher, Read and Source, a subfolder file, an existing folder re-checked by the core as a conflict with Create specification unavailable and the proposed folder available again, light and dark; Create specification writes the exact files, selects the new specification at Requirements, and the moved discussion is open in the Discussions panel with its card Created and first in its list |
| `steer-now` | SPEC-016 T14 at 1200 x 800: during a held fake-Codex turn two follow-ups show Steer now enabled; Steer now on one shows it Sending (its actions disabled, the other row queued, nothing posted), after release the message is posted with the row's id and the row leaves the list; a fake Claude Code session without `msg_lifecycle_v1` has Steer now disabled with the core's reason; light and dark screenshots (needs `fake-codex.exe` and `fake-claude.exe`) |
| `streaming-answer` | SPEC-026 D12, D13 (SCN-428, SCN-429): a held fake-Codex turn has streamed reasoning summary deltas and the start of its answer; the opened work line shows the reasoning as plain text (no `**`, backticks or `#`), the answer preview shows a heading and a two-item list; after release the posted message has the same heading and list within 3 px of the preview's boxes; light and dark screenshots (needs `fake-codex.exe`) |
| `suggested-replies` | A fake-Codex answer ends with the hidden trailer offering "Yes, make this change"; its first reply appears only as the empty composer's placeholder, with no reply buttons or trailer in the answer. Light, dark and 420 px screenshots; Tab takes it into the editable draft without sending, Enter sends it, and the next answer offers a new placeholder (needs `fake-codex.exe`) |
| `discussion-title` | SPEC-026 D16 (SCN-432): a discussion titled from its first message ("can you check the retry rules? ...") is retitled "Retry rules review" by the first reply's trailer title (the core's summary and the panel row follow, no trailer text in the transcript); after a rename, the second reply's title is ignored (needs `fake-codex.exe`) |
| `model-switch` | SPEC-026 D14 (SCN-430, REQ-154): after a fake-Codex turn the discussion composer shows no warning for another reasoning level, the cache warning for another Codex model and none again on the original model, the new-session warning ("Switching to Claude Code ... Codex's session") for a Claude Code model (light, dark, 420 px, not clipped); sending opens a Claude Code context, the fake Claude Code's reply arrives and the warning is gone (needs `fake-codex.exe` and `fake-claude.exe`) |
| `claude-question` | SPEC-026 D5 (SCN-421): the fake Claude Code's `AskUserQuestion` shows the question form (question, header, both options with descriptions; light and dark); choosing Backoff and Send answers returns an `allow` with the answer to the held turn (checked in the fake's logged requests), the turn finishes with its answer and the form is gone (needs `fake-claude.exe`) |
| `web-steps` | SPEC-026 D6 (SCN-422): a fake Claude Code turn with the default web access offers `WebSearch` and `WebFetch` and its opened work line lists "Searched the web" with the query and "Fetched" with the address (light and dark); Settings > Providers > Claude Code shows the Web access switch with an info button, turning it off leaves the next turn's `--tools` without web tools (needs `fake-claude.exe`) |
| `claude-commands-tag` | SPEC-026 D9 (SCN-423): on a fresh install (Windows, no command sandbox) Claude Code commands are off and a Claude Code discussion's composer has no tag; with commands on the "Not sandboxed" tag stands beside the model chip with its tooltip (light, dark, 420 px) (needs `fake-claude.exe`) |
| `model-menu-frame` | SPEC-021 D5 and D6 (REQ-137, SCN-404 to SCN-406) on Home's start composer, with a fake Codex (a one- and a three-level model) and the fake Claude Code (five-level models; needs `fake-codex.exe` and `fake-claude.exe`): the open model menu keeps its width, height and top, and its left edge while the chip's right edge holds, as the selected model changes between one, three and five levels, at 1400 px and at 420 px (emulated), inside the window and without clipped content; the one-level model shows a single selected segment in a read-only radio group (not disabled); the menu names Codex and Claude Code over their models; hiding all Claude Code models and restarting leaves a plain list without headings; light and dark screenshots |
| `navigator` | SCN-298 (SPEC-015 REQ-087): adds three projects (the fixture copied twice), checks the quiet tree (project headers, one-line specification rows without a path line, one state mark at most), that selecting a specification adds no rows and no document rows, the project ⋯ menu's items, Collapse all (every project collapsed, its specification count shown), that a restart on Home keeps them collapsed, and Expand all; screenshots |
| `usage` | SPEC-012 / SPEC-015 REQ-095: a scripted fake-Codex turn reports 65k of 272k tokens; the discussion's composer shows the pie beside the model chip ("Context 24 percent used"), the core holds no limits until a usage view opens, the popover shows the tokens, model and report time (no Compact now button) and the 5-hour and weekly limits the fake reports; Refresh limits reads again; Escape returns focus to the pie; Settings > Providers lists the same limits under Usage limits in the provider's details (needs the fake-codex binary) |
| `frame-focus` | Ctrl+Tab and Ctrl+Shift+Tab with the keyboard focus in the reader frame switch the document; a long answered discussion (scripted fake provider) opened in the Discussions panel is acknowledged as read by the core within 8 s; the usage popover closes on a click in the transcript frame (needs the fake-codex binary) |
| `quit` | Saves a scripted fake provider whose model listing then never answers (it also keeps a descendant holding its output), restarts, waits until the launch's model discovery asks it, then quits: the app must exit within 12 s |
| `project-discussions` | On a fresh Home: Send disabled with "Choose a project to send" while the composer has no project (text can be written), the project menu (the project, Open project…; screenshot), choosing the project on Home (stays on Home, the text moves in, no To chip, the Send icon button), posting a Comment (opens the project discussion's thread on the project page, the project row selected, whose composer has the To chip "Your agent" alone and no Ask / Edit control), Back to the project page (the discussion listed from the project's inbox; light and dark screenshots), opening it from that list, Home keeping the composer's project, and an unsent draft back on the project page after a restart |
| `project-discussion-window` | Posts a project discussion, opens it in its own window (another page of the app, read through the browser's targets), closes the project from its Actions menu and checks that the window closes |
| `people-private` | SPEC-018 T7 (REQ-116), two apps on one computer (a host and a Commenter guest, as in every `people-*` scenario; the host's listener must be allowed by the firewall; needs `fake-codex.exe`; shared steps in `people-steps.mjs`): "Visible to", the lock on an Only me discussion's row and header, To Your agent with answers only (Send's tooltip says "for an answer") in the guest's private discussion, and nothing private on the other side once a shared discussion synced |
| `people-activity` | SPEC-018 T8 (REQ-117, REQ-119), two apps: "‹Name›'s agent · Cooking · m:ss" counting up in the guest's transcript (light and dark) and "‹Name› is typing…" on the host, without overlap or clipping at 1200 and 1000 px |
| `people-agent-requests` | SPEC-018 T9 (REQ-115), two apps: the guest's `@` list offering "‹Host›'s agent", To "‹Host›'s agent" kept for the follow-up, the request's status line for the guest ("Waiting for ‹Host› to approve", "‹Host› declined", "‹Host› approved" with "‹Host›'s agent · Cooking · m:ss" in the transcript while it cooks; light and dark) and the host's decision card (a split Approve with "Always allow ‹Guest›", and Decline) with the attention badge and row status, "Steer my agent", Settings > Agent > "Let others talk to my agent", the person card, and the shared transcript's 16 px / 20 px message gaps at 1200 and 1000 px, light and dark |
| `people-change-card` | SPEC-018 T10 (REQ-120), SPEC-020 D8, two apps: the change card of a change ("Changed requirements.md", the file row with +n −m and its lines open under it, Accept / Reject / Open in review for the host, none for the Commenter) |
| `people-references` | SPEC-018 T11 (REQ-121), two apps: `#REQ` references (list, chip in the composer and on both transcripts, a click opening the document) |
| `people-popout` | SPEC-018 T12 (REQ-122.5), two apps: the host's shared thread in its popped-out window ("Open in window", read through the browser's targets, at its default size, light and dark): the typing line, Approve / Decline, Steer my agent and the message gaps |
| `people-join-expiry` | SPEC-018 T4 (REQ-111, REQ-112), two apps: the join request's "· N s ago" and, after the fixed 120 s pairing lifetime, "· Expired" with its actions disabled and the guest's chip failed (waits about two minutes) |
| `match-version` | SPEC-009 D16, two apps: the guest's project is a `git clone` of the host's fixture, so its code watch links it by itself; the host commits on a new `feature/x`; the guest's Different workspaces popover (the title bar's icon) offers Match Alex's version (the arrow lists Switch to feature/x and Open feature/x in new worktree), which fetches from the clone's origin and switches; "You're on feature/x, same as Alex." with Switch back, which returns the checkout to main; the guest's local copy of the shared specification shows Read only; dark and light screenshots |
| `change-card-refresh` | The change card of a change (single app, needs the fake-codex binary): a file now exists where the suggestion adds one, so the core has no current preview and the card reads Accept (disabled), Reject, Refresh, Open in review (screenshot; the buttons wrap onto two lines at the panel's default width, printed not asserted); Refresh while still blocked keeps Refresh and a disabled Accept; once the file is gone the app re-reads the preview itself (DocumentChanged) and Accept is available again |
| `agent-instructions` | SPEC-020 T2/T3 (REQ-132): Settings > Prompts ("/ask messages", "Messages to your agent", "Steer") and the transcript's "Instructions sent" control on the agent's answer after one scripted turn (no sheet until used; the sheet opened on Instructions, Prompt, context entries, a context entry opened; Escape closes it); a second turn in the same discussion reads "Instructions — Unchanged since an earlier turn" (SPEC-026 D4); screenshots at the default size and at 900 px (needs the fake-codex binary) |
| `composer-recipient` | SPEC-020 SCN-392 (single app): a new private discussion sends To Your agent (placeholder "Message your agent · /ask for an answer only" on one line, no key hint row, no agent tag or Ask / Edit control); Alt+1 switches to a note ("Write a note") that runs no agent; Your agent chosen once from the To menu and an instruction becomes a change card; with a provider that only answers, a question becomes an answer, no second card, and To stays on Your agent; the core holds three messages of yours and two agent answers. The scripted provider does what its script says, so the agent's own choice between answer and change is not tested; SCN-393's "Switch to Chat" offer needs a second person and is not covered (needs the fake-codex binary) |
| `composer-play` | SPEC-020 SCN-396 (single app): after a note, Alt+1 to Your agent with an empty field shows an enabled Play ("Continue conversation") and no Send; typing brings Send back and clearing it Play; pressing Play makes the scripted agent answer, and the core holds one message of yours and one answer (Play posts none); another person's message needs a second app and is not covered (needs the fake-codex binary) |
| `change-card-folding` | SPEC-020 SCN-397 (applied): with auto-accept on, an applied change's card reads Accepted with its file row open; after a later message it folds to one line (state and +n −m remain, no file rows) and a click opens it again; screenshots (needs the fake-codex binary) |
| `change-card-held` | SPEC-020 SCN-397 (held) and D9: with auto-accept on, a change that deletes design.md is held (a modified design document is applied): the card reads "Held: deletes a file", offers Accept and Reject, and stays open after a later message; screenshots (needs the fake-codex binary) |
| `agent-providers` | Turns providers on and off in Settings > Providers, restarts, and checks the icon toggles and composer buttons |
| `providers-page` | SPEC-021 T7 (SCN-399, SCN-400, SCN-401, SCN-407, SCN-410): Settings > Providers lists Codex (Ready, ChatGPT plan) and Claude Code (Off); turning Claude Code on shows it Not signed in with the copyable `claude auth login` command (Copy says Copied, no terminal launcher) and its models on Models without a restart; signing in elsewhere shows Ready with the subscription when the window regains focus (a focus event), an API key shows on the row after Check again; Claude Code's Protection reads "No command sandbox on Windows"; the terms info texts; the details stack under the list at 900 px and sit beside it at 1400 px with no horizontal scroll, light and dark screenshots (needs fake-codex and fake-claude) |
| `models-page` | SPEC-021 T8 (SCN-403): Settings > Models groups Codex and Claude Code with "n of m shown"; collapsing Claude Code keeps its models counted; Hide all and Show all per group; hiding all Codex models but one and then Claude Code leaves the last model's eye refused with the tooltip "Keep at least one model shown", as is Hide all on the group holding every shown model; the collapse survives a restart; light and dark screenshots (needs fake-codex and fake-claude) |
| `one-session` | Queues Ask behind a running Edit, shows the One session destination and returns the answer to its asking discussion |
| `failed-run` | A failed turn becomes the failed state of the transcript's work line (reason, Retry, Open settings, Dismiss); Dismiss clears the need-you state and the composer stays usable; screenshots at the default size and at 700 px |
| `context-refusal` | A turn refused because the session's permission settings changed fails with Start new session (tooltip) in place of Retry; choosing it clears the failure and the discussion's next turn is answered by a new session; screenshots |
| `copy-actions` | Hovering a transcript message shows its time and Copy row; copying a message and a code block (clipboard read back), the check and its reset, and Copy on a document's code block |
| `share` | Enables Collaboration, opens the Share menu and dialog, shares the specification, copies the invite link and checks the title bar's avatar row at four widths |
| `share-join` | Shares the specification, joins it from a second app by the invite link, admits the guest as Commenter, follows the guest's open file and exchanges attributed comments (two apps on one computer) |

`review`, `review-added-deleted`, `creation-review`, `change-card-refresh`, `change-card-folding`, `change-card-held`, `composer-recipient`, `composer-play`, `agent-instructions`, `steer-now`, `streaming-answer`, `model-menu-frame`, the `people-*` scenarios and `quit` additionally require the existing `fake-codex.exe` binary target of `peer-spec-core`,
built with the Windows MSVC/reviewed SQLite environment. Set `PEER_SPEC_E2E_FAKE_CODEX` if it is
not in `%LOCALAPPDATA%\peerspec-target\debug`. A focused core test invocation without `--lib`,
such as `pwsh scripts/test-core.ps1 -p peer-spec-core provider_cache`, builds that binary. The
scenario copies it and its scripted JSON next to the disposable app state; it never calls a real
model service or writes proposal rows directly. Every turn ends with one fixed final message, plain
Markdown as a real agent writes it (its first line is a change card's reason; whitespace only is a failed
reply). `installFakeProvider` takes `workspaceSteps` (run each turn: edit the agent's copy of the
specification) and `threadSteps` (run on `thread/start` and `thread/resume`: a project discussion writes
a new specification into its new-specification folder, `${/params/runtimeWorkspaceRoots/2}/<root>/<folder>/...`). Its probe response is simulated exactly as in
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
fixture steps, including the To chip helpers `recipient` and `setRecipient`, and
`scenarios/conversation-steps.mjs` the steps for talking to the scripted agent through the panel composer). A new scenario exports `name`, `description` and `run(app)`.

Not covered: Linux (CEF too, untested) and macOS (system WebKit, no CDP), CI, the native folder
dialog (paths are typed instead).
