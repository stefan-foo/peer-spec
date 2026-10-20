# Settings and storage

Appearance, the Settings page, per-discussion choices, diagnostics, the data directory and storage maintenance.

## Appearance

Settings → General → Theme offers System, Light and Dark across the app and the rendered documents.

## Per-discussion choices

Each discussion autosaves its own recipient, model and reasoning effort and restores them across navigation and restarts. Changing one discussion changes no other. Settings supplies the defaults, and a Single worker specification's worker model and effort apply when the worker job is dispatched, so Send is not disabled by an unavailable worker model. Empty unposted composers remain transient.

## Immediate settings saves

Windows settings replacement retries transient sharing violations within a bounded delay. If another program keeps the settings file open without delete sharing, saving returns a conflict, retains the previous contents and removes the staged file; close the other program's handle and retry. Focused core check: `pwsh scripts/test-core.ps1 -p peer-spec-core storage::settings` on Windows or `./scripts/test-core.sh -p peer-spec-core storage::settings` on macOS.

Settings save independent choices immediately: appearance, discussion tab layout, provider capabilities, diagnostics and auto-accept. Related model/reasoning choices, worker defaults and prompt editors use **Save**. Settings labels align left; compact, equal-width menus align on the right in Settings, worker configuration and the prompt refiner. Worker drafts remain intact while switching settings pages. Changing a specification's agent mode in Settings → Agent edits saves one selection and applies it immediately when idle, or after existing work and review finish. It does not require restarting. Queues restore paused after an app launch and require explicit Resume.

## Desktop Settings page

Desktop dropdown menus stay next to their trigger and within the window, including menus inside contained panels and dialogs. Long reasoning choices wrap onto another row rather than extending past the edge. Focused regression check: in `desktop/`, run `npm test -- src/components/MenuButton.test.ts src/features/composer/ComposerOptions.test.ts`; verify the project and model menus on Home in a narrow window.

The Tauri app also runs on macOS through the local development build. Its (i) explanations appear above Settings and modal dialogs, without clipping to their containers. Hover or click opens an explanation; Escape dismisses it before leaving Settings or closing a dialog. Focused regression checks: in `desktop/`, run `npm test -- src/components/InfoButton.test.ts`; verify Settings → General → Collaboration and Add project → project trust in the rebuilt app.

The desktop app opens Settings (Ctrl+, or Cmd+, on macOS, the app menu, the command palette or the navigator footer's gear) as a full-window page above the workspace: its own title bar with **Back** (Esc), the title and the window buttons, a section list with a search field, and the chosen section. The workspace stays loaded underneath and returns as it was. Search lists the sections whose title or settings match and hides the rows that do not; Esc clears the search first, then leaves Settings. Sections: **General**, **Providers**, **Models**, **Agent** (with **Prompts** listed under it), **Storage and diagnostics** and **About**. Every page is a list of sections, each a heading, one muted line saying what it holds and its rows or tables; longer explanations sit behind an (i) popover. The navigator's footer holds the branch (with the local-changes dot), right after it a **Settings** gear on every desktop platform. The gear opens the full Settings page; theme choices remain in General › Theme. It is a quiet borderless button that shows a soft fill only on hover. Choice controls save when changed, show "Saved" beside the row, and on a failure show the stored value again with the error and **Retry**. Text drafts use a footer with **Revert** and **Save**; the page keeps its draft while you switch sections, and leaving Settings with unsaved text asks to Save, Discard or Cancel. A setting saved in one window refreshes the same section in other windows (a draft you are editing stays). Per-specification options are not here: a specification's agent mode, Edit history and its own Auto-accept edits are in the Discussions panel's ⋯ menu.

- **General.** Theme (System, Light or Dark in a segmented control); **Reading** (font, size 12 to 22 px with 15 as the default, line width narrow, medium, wide or **Full width** (no maximum; the choice is saved as `full` in `presentation.json`, which builds older than this one cannot read), and line spacing compact or comfortable, with a live preview); Collaboration. Reading applies at once to the open documents and to discussion messages, and is saved in `presentation.json`. Wide allows 100 characters per line. **Custom** accepts a whole percentage from 30 to 100 of the available reading area; it also controls the width of an expanded discussion. Selecting a preset clears the custom percentage. The optional `reader_width_percent` field preserves existing preferences without a database migration; an older build can ignore it and may discard it when saving.
- **Providers** (SPEC-021). One row per provider the core reports, in its order: a state dot, the name and one line with the state (Ready, Not signed in, Not installed, Too old, Off), the version and how it is signed in ("ChatGPT plan", "Claude subscription", an API key, a cloud provider, or the program's own label; an unread sign-in reads "Sign-in unknown", never signed in), and the **Use** switch. Turning a provider on or off saves its section and checks that provider only. Selecting a row shows its details beside the list when the page is at least 700 px wide and under it otherwise (the page is up to 1040 px wide, not the 720 px of the other pages): Program (found automatically or chosen, behind **Change program**: **Find**, **Choose…**, **Reset to automatic**), Version, Sign-in, **Models** ("From the program", or "Built-in list" with an (i) popover giving the reason the program's list could not be read), **Usage limits**, the provider's own options (Codex: MCP servers, plugins, skills and **Web access**; Claude Code: **Allow Claude Code to run commands** and **Web access**) and **Protection** (Codex: **Check protection** reads its sandbox; Claude Code: commands run in its sandbox on macOS, or "No command sandbox on Windows", where commands are off by default and run unconfined when turned on). **Check again** reads that provider's program, version, sign-in and models again and shows when it finished; every open window adopts the result. Codex signs in through its own browser login: **Sign in** opens the page Codex gives in your browser and waits for Codex to report completion ("Waiting for the browser…" with **Cancel**; it gives up after 10 minutes), **Sign out** asks Codex to remove its own sign-in; Peer Spec never sees a password or token and never uses Codex's host-held token login. While a provider is signed out its Sign-in row also offers **Use API key…**, so usage bills your own API account. For Codex it opens a sheet with a masked field (**Show key** / **Hide key**, paste-friendly, surrounding spaces trimmed), **Cancel** and **Save**: Save passes the key once to Codex's own key login (`account/login/start` with `apiKey`), which stores it as it stores any Codex sign-in; the field empties at once, Peer Spec keeps nothing of the key (not in its database, settings, logs, diagnostics or error messages, and no peer message carries it) and the row then reads what Codex reports, "Signed in · API key". A key Codex refuses keeps the sheet open with "The key was not saved" and a message that never quotes the key. Codex does not check the key with OpenAI when it stores it: a key OpenAI rejects fails the first turn with Codex's own sign-in error. **Sign out** removes the key through Codex's own logout. For Claude Code the sheet shows Claude Code's own Console login, `claude auth login --console`, with **Copy**: Claude Code creates and keeps the key and Peer Spec never sees it. Agents cannot read where the providers keep a key (`~/.codex/auth.json`, `~/.claude/.credentials.json`, `~/.claude.json` and the OS credential stores). Claude Code has no in-app login: while it is not signed in the details show `claude auth login` with **Copy**; its state refreshes on Check again and when the window regains focus (only while this page is shown; the focus refresh re-reads the program and sign-in and keeps the models already listed). An info icon in each provider's header says "Uses your own Claude Code sign-in. Anthropic's terms apply." (Codex: OpenAI's). Provider names are plain text. Focused validation: `node scripts/e2e/run.mjs providers-page codex-api-key codex-api-key-rejected claude-api-key` and `pwsh scripts/test-core.ps1 -p peer-spec-core api_key`.
- **Models.** **Default models** (a table of Discussions, Prompt refiner and Diagram repair with their model and reasoning, with **Refresh models**) and **Models**. Prompt refiner and Diagram repair offer **Same as Discussions** first: each new action follows the app's current Discussions model and reasoning. An explicit selection stays independent. **Models shown in pickers** is a table in the style of an editor's language-model list, grouped by provider in a stable order (Codex, Claude Code, then any other provider by name). It starts with a search field, which matches across all groups and lists a match from a collapsed group. Each group has a heading with the provider's name, "n of m shown", a disclosure that collapses it (kept for you across restarts in `presentation.json`, as `collapsed_model_providers`; a collapsed group's models stay shown), **Built-in list** with an (i) popover when the provider's list is not from its program (Peer Spec could not read the program's models and shows its own curated list; the popover gives the reason), and a **Show all** / **Hide all** button for the whole group, saved in one write; **Hide all** is disabled, with the reason in a tooltip, on the group that holds every shown model. A provider that is off or not ready (not installed, not signed in, too old, unavailable) has no models, so it keeps a heading with its reason and a **Providers** link that opens its row on the Providers page. Under each heading is one row per provider model with a show toggle (an eye, crossed out while the model is hidden), its name and its reasoning levels as chips (a shown level is filled, a hidden one muted). The provider reports no context size, so the table has no such column. Every toggle saves at once; the last shown model and the last shown level of each shown model cannot be turned off, and those toggles are drawn disabled with the reason in a tooltip (a hidden model's levels say to show the model first); a toggle stays focused while its change saves. Hidden choices disappear from all desktop model pickers, including the default rows. A default whose model or level you hide moves to the first shown model and its first shown level; inheritance remains inheritance. A picker with one model and one level reads as plain text such as "Astra · Low"; the provider's `xhigh` level reads "Very high" everywhere. The choice is stored in `model-visibility.json`. If no shown model is reported, the pickers stay empty and Models offers available models to restore a choice. Collapsing a group is saved at once; a failed save is shown under the table. Focused validation: `node scripts/e2e/run.mjs models-page`.
- **Agent.** Only what every provider shares. **Edits** has **Auto-accept agent changes** (the app default), **Conflict handling** and **Default for new specifications** (At the same time, One at a time or One session); each saves at once, reading the saved defaults and changing one field. **Other people** holds **Let others talk to my agent** (Ask me each time, the default, or Without asking), which decides whether another person's request for your agent in a shared discussion waits for your Approve or runs on arrival; a person's card (click their avatar in a discussion's participants) can override it for that person ("Talk to my agent without asking"), in every specification. Both are stored in the database; a store upgraded by this build cannot be opened by older builds.
- **Prompts.** Comment prompts edit the wording of the three templates, labelled **/ask messages**, **Messages to your agent** and **Steer**, in a monospace editor. **Restore all defaults** replaces the draft only; Save writes `prompts.json`. **Preview sample** renders the current template with a sample comment through the core, so it shows the same errors a save would. The prompt refiner's instructions use the same `$` skill editor as the composers (personal skills only; Enter adds a line). The model preference is chosen on the Models page; instructions can be saved while following Discussions. Both load and save without Codex. If Discussions itself has no default, an inherited action still requires model setup before it can run.

Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol` (the reading presentation the renderer receives), in `desktop/` `npm run typecheck`, `npm run lint` and `npx vitest run`, and on the real window `node scripts/e2e/run.mjs settings settings-page providers-page`.

Settings suspends workspace commands while keeping Quit available; Back restores the mounted
workspace and its focus. On Windows the Settings title bar holds Back, the title and the window
buttons. Form controls share a 240 px column. Model visibility cannot hide the last supported
reasoning level of a shown model. A composer with one model and one level shows a noninteractive
text label; hidden saved choices are not offered again in its menu. Focused frontend checks:
`npx vitest run src/features/settings src/features/composer/ComposerOptions.test.ts src/app/appCommands.test.ts`.

A search with no matches preserves unsaved Settings drafts. If Save fails while closing, Settings
clears the search and shows the page whose draft failed. A discussion with a hidden saved reasoning
level can choose the remaining shown level from its model menu, even when there is only one.

Model toggles retain saved shown models that discovery temporarily omits. An unavailable saved
default stays explicit unless its model or level is hidden; the picker marks it unavailable.
When metadata arrives or supported levels change, the core repairs affected defaults even if
the visibility file itself needs no change. A provider model reporting no reasoning levels is
an actionable error, and a failed picker refresh clears the previous choices. In Settings,
each selected model or reasoning control with one choice becomes text; an unset Discussions
default retains its setup picker, and auxiliary rows retain Same as Discussions.

The prompt refiner captures instructions, the effective model and provider switches together
at admission. An explicit refiner or a configured Discussions default can run without a separate
provider-wide model default. Disabled providers and unsupported refinement providers are refused
before execution; unknown models and unsupported efforts are checked before the provider thread starts.

Focused model-contract checks: `pwsh scripts/test-core.ps1 -p peer-spec-core preferences::model_visibility --lib`
and `pwsh scripts/test-core.ps1 -p peer-spec-core agent::refinement --lib`; in `desktop/`,
`npx vitest run src/features/settings src/features/composer src/ipc/prompts.test.ts`.

## Diagnostics export and application log

Peer Spec sends no telemetry and no crash reports. Settings → Storage and diagnostics has **Export diagnostics…** (desktop app) to write one file you can attach to a report. The button shows a busy state, then the file's path and **Show in folder**; a failure keeps its text with **Retry**. The bundle is `<data directory>/diagnostics/peer-spec-diagnostics-<UTC time>.json` and holds:

- **Versions:** application, interface and core versions, the database schema and containment policy versions, the operating system, the web engine with its pinned Chromium and CEF versions and the renderer sandbox state (on Windows the CEF runtime runs without Chromium's renderer sandbox). The Codex version is listed as not recorded, because reading it would start Codex.
- **Settings without secrets:** an explicit field list (appearance and sorting, provider switches, default agent and model choices, whether prompt templates and refinement instructions are customised, agent edit defaults). Prompt and instruction text is never included. A settings file that cannot be read is named by error code.
- **Logs:** the application log and, when you turned on Debug diagnostics, the newest provider startup traces, all redacted.

Never included: specification, discussion, draft and message text, or credentials. Exporting reads settings files and logs and writes one file; it starts no agent or provider and makes no network request. Redaction replaces your home folder with `~` and removes bearer, API-key, token and password values; review the file before you share it. Bundles stay until you delete them.

The core keeps one application log at `<data directory>/logs/peer-spec.log` (and one previous file, `peer-spec.log.1`), rotated at 1 MiB. It records runtime warnings and errors from the core and the desktop host as single redacted lines with codes, identifiers and error kinds, never document or discussion text. Clear temporary files does not remove it.

Validate with `./scripts/test-core.sh -p peer-spec-core diagnostics` (redaction, rotation, bundle contents and the absence of seeded specification, discussion and prompt text), `cargo test -p peer-spec-desktop` and, in `desktop/`, `npm test`.

## Network activity

Settings → About states what Peer Spec does and does not send. Peer Spec sends no telemetry or crash reports and makes no update checks: there is no updater, and you update by installing a newer release over the existing one (your data directory is kept). Its own network use is limited to the Git network operations you run. Two kinds of traffic come from components it does not control, and About discloses both:

- **Agent provider.** Codex contacts its model provider (OpenAI unless your Codex configuration says otherwise) only while an agent turn you started is running. Claude Code contacts Anthropic the same way. Web access is Peer Spec's own switch per provider (on by default; Settings → Providers), and every search query and fetched address is listed in the run's details; the tools and integrations Codex uses, such as MCP servers and plugins, may make their own requests under your Codex configuration.
- **Web engine.** On Windows and Linux, Peer Spec ships Chromium (CEF) and starts it with its background network services off: the component updater, Safe Browsing updates, Chrome Sync, domain-reliability and hyperlink-audit pings, metrics reporting, and the services for translation, Cast discovery, optimisation hints, form-field classification, Privacy Sandbox and network time. The engine therefore makes no connections of its own while the application is idle. Spell checking stays on and may download a dictionary the first time it checks a language the system does not provide. On macOS the system WebKit is the engine, and the operating system may make its own background requests, such as certificate checks. Documents are shown from local origins with a content security policy that allows no remote loads.

Validate that the idle app opens no off-machine connection with `pwsh scripts/check-idle-network.ps1 -Executable <path to peer-spec-desktop.exe>` on Windows: it starts the app with a disposable data directory, leaves it alone for 120 seconds (`-IdleSeconds 600` for the ten minutes of SCN-233), samples the TCP connections and UDP endpoints of the app and its Chromium child processes, and fails on any non-loopback connection, listener or UDP endpoint. Close a running Peer Spec first, because the app is single-instance. Equivalents for Linux (`ss -tunp`) and macOS (`lsof -i`) are not written yet. `cargo test -p peer-spec-desktop` covers the switch list's spelling only; the script is the check of the behavior.

## Error notices

Errors use consistent nonmodal notices with selectable text, a muted accent and an accessible severity icon in light and dark appearances. Forms keep feedback beside their controls; application and external-opening failures use a dismissible workbench banner. Long banner messages scroll without displacing the reader, and drafts and recovery actions remain available. Warnings and informational diagnostics have distinct accents; diagram errors retain their source and repair action. Every core failure carries a stable code, and one presenter chooses its severity and wording by that code, never by its message text; the core's own message stays as detail. A busy core shows a calm "try again" notice, Git failures say whether to check the network connection, credentials, a conflict or an interruption, and a cancelled operation you stopped is not shown as an error.

## Data directory

Peer Spec chooses its data directory in this order: the `--data-directory` argument (an absolute path, for disposable or isolated state), the `PEERSPEC_HOME` environment variable, then `~/.peerspec`. The core resolves the choice; it creates the directory readable only by its owner, keeps settings files owner-only, and never falls back to another directory if the chosen one cannot be used.

- **Closing releases the folder.** Quit and Restart close the data folder before the process ends (see the quit warning in [agent and proposals](agent-and-proposals.md#quit-warning)), so a relaunch opens it on the first attempt. A closed Peer Spec refuses further requests with a message to restart.
- **One application at a time.** Only one Peer Spec application, whatever its interface, can use a data directory. A second one opens a startup screen naming the holder (its interface, process ID and start time) and offers **Retry** and **Quit**. It starts no recovery, scans or providers.
- **Refused locations.** Network shares are refused with an explanation naming the path. A folder that is not writable is refused the same way, with **Retry**.
- **Synced folders.** A data directory inside OneDrive, iCloud Drive or another synced folder is accepted. Avoid it if you can: the sync service can create conflicting copies of the database while Peer Spec uses it. The default data directory is not in a synced folder. Copied data folders and rclone mounts are not supported.
- **Start fresh.** A store created before the schema 11 baseline cannot be opened and is left unmodified. **Start fresh…** asks for confirmation, then renames the directory to a dated archive beside it (`<name>-archived-<UTC date and time>`) and creates a new store. Nothing is deleted and specification files are unaffected. A dismissible notice names the archive so you can delete it yourself; Peer Spec never does.
- **Not a data folder.** A folder that contains other files and no Peer Spec data is refused without Start fresh. Its files and permissions are left as they are; choose an empty folder or an existing data folder instead.
- **Newer version.** A store created by a newer Peer Spec is refused unmodified, with no suggestion to delete it. Open it with that version or a later one.
- **Other refusals.** A SQLite library that differs from the reviewed one is refused naming the difference.

Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core --test baseline_store` and `pwsh scripts/test-core.ps1 -p peer-spec-core storage::` (macOS: `./scripts/test-core.sh` with the same arguments) for the core rules. The refusal screens are not covered by an automated test; check them manually: launch twice on one `--data-directory`, and once on a store from an older build.

## Allow Claude Code to run commands (desktop)

Settings → Providers → Claude Code has **Allow Claude Code to run commands**, on by default only where the
core reports a command sandbox (macOS) and off by default on Windows (`save_claude_code_commands`, the
`[provider.claude] commands` setting). With it off, Claude Code can only edit files in the agent's copy
of the specification. It applies from the next Claude Code turn; a composer that sends with Claude Code
with commands on and no sandbox shows a **Not sandboxed** tag beside its model chip. Where the core reports no command sandbox (Windows) the row carries
a **Not sandboxed** tag while it is on and its (i) popover says commands are not sandboxed on this
computer and can change files outside the specification copy; where the sandbox exists (macOS) the
popover says commands can write only in the copy and to temporary folders. Codex has no such switch.
Focused validation, from `desktop/`: `npx vitest run src/features/settings`; with the real window:
`node scripts/e2e/run.mjs settings claude-commands-tag`.

## Web access (desktop)

Settings → Providers → Codex and Claude Code each have a **Web access** switch, on by default
(`provider_web_access`, `save_provider_web_access`; `[provider.codex] web`, `[provider.claude] web`). It saves at
once and applies from the provider's next turn. It also decides whether the provider's commands may use the
network (for example git, gh, glab or curl); off, they have none. Its (i) popover for Codex says "Codex may
search the web, and its commands may use the network (for example git or glab). Off also turns off Codex
apps, which can reach the web."; for Claude Code, "Claude Code may search the web and fetch pages, and its
commands may use the network. Every query and address is listed in the run's work steps." Settings search
finds the row by "Web access". Focused validation: `node scripts/e2e/run.mjs providers-page`.

## Auto review (desktop)

Settings → Providers → Codex and Claude Code each have an **Auto review** switch right after Web access, off
by default (`provider_auto_review`, `save_provider_auto_review`). It is stored as `auto_review` under
`[provider.codex]` and `[provider.claude]` in `settings.toml`. It saves at once and
applies from the provider's next turn. Off, an action outside the allowed rules asks you in the discussion
(Allow or Deny, see [Approvals](agent-and-proposals.md#approvals)). On, the provider's own reviewer decides
instead (Codex's reviewer subagent; Claude Code's auto mode, which never changes the specification directly;
a request Claude Code still sends asks you). Its (i) popover explains both and, for Claude Code, that a
model without auto mode stops the turn with a message to turn it off. Settings search finds the row by "Auto review". Focused validation, from
`desktop/`: `npx vitest run src/features/settings`; with the real window: `node scripts/e2e/run.mjs settings`.

## Storage

Settings → **Storage** shows space used by agent run files, **agent workspaces** (the private copies of a specification that agent contexts edit, and the `new-specification` folders of project discussions; maintenance removes those of closed contexts and the oldest idle ones beyond their budget), provider temporary files, saved source/images, discussions/history, Git worktrees and settings. **Clear temporary files…** asks for confirmation, removes finished-run working copies/scratch/debug logs and idle discovery/refinement files, and skips active work. It also removes saved source copies that no discussion anchor, proposal, source change or active agent request uses once they are more than a day old, then compacts the local database. Reading documents and images never saves copies; only anchors, proposals, source changes and agent captures do. Saved-copy removal waits while a source change or agent capture is in progress. Discussions, answers, drafts, saved run metadata, pending proposals and source history remain available after restart; new agent turns create fresh working files and retain their existing context. Removed input copies and diagnostics cannot be inspected afterward. Specification source, Git worktrees and provider-owned history outside the selected app data directory are retained. Sizes are summed file lengths, so actual freed disk space can differ. **Cancel** beside the progress indicator stops a running measurement or cleanup; files already removed stay removed. Validate with `scripts/test-core.sh -p peer-spec-core --lib storage_maintenance`.
