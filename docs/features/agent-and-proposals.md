# Agent and proposals

ChatGPT, Claude Code and OpenCode integration, prompts, skills, refinement, diagram repair and proposal review/acceptance. The ChatGPT provider connects through the locally installed Codex CLI.

Enabled providers appear in the same model menus, and the app keeps provider identity
through defaults, session autosave, diagram repair and worker overrides. Configure installations in
Settings → Providers. Claude Code follows the core's current capabilities: prompt refinement
remains unavailable, and [`/compact`](#compact-now-compact) sends Claude Code's own
`/compact` (PeerSpec also records when Claude Code compacts a session by itself and then states its
facts again; see [What agents are told](#what-agents-are-told)). Its sign-in and version failures are
reported explicitly; a model choice never starts a turn or silently switches providers.

## Provider model discovery

Provider model discovery begins at app startup, while agent turns still require Ask agent or Request edit.

With a saved default, discovery verifies the provider executable before publishing its models.
PeerSpec streams the full binary through `ring`'s SHA-256 implementation and reuses the digest
while the file identity is unchanged. This keeps large Codex executables from holding up the
model menu in debug builds. The first request still checks the prompt protocol and sandbox.
The model list alone does not mean Codex has opened a discussion.

Run `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- program_identity provider_cache launch_discovery`
for the cache and discovery checks. The [opt-in Windows startup scenario](../../scripts/e2e/README.md)
times model readiness and two visible replies, checking that the second message uses the same
Codex process and thread.

**Following up in a discussion.** After a completed turn, PeerSpec can keep the Codex
app-server and its verified thread open. The next compatible message skips startup and
`thread/resume`. PeerSpec checks that the program, settings, permissions, working folders,
integrations and saved thread still match before sending the message. A changed launch, a lost
connection or an app restart uses the normal thread opening and recovery checks. The new local
port for PeerSpec's own tools after a restart no longer causes a fresh discussion context. A disconnect
after submission does not cause an automatic resend through a replacement process.

Codex, Claude Code and OpenCode 1 each keep up to three idle discussion processes for up to
five minutes. Resetting the context or closing PeerSpec releases them. The process has a
context-specific temporary folder. Each run keeps its own input and diagnostic evidence.

On Windows, `node scripts/e2e/run.mjs codex-warm-session` checks two turns and a cold resume
after restarting PeerSpec. Run `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- providers::codex providers::claude providers::opencode providers::acp`
for provider lifecycle and recovery checks.

In the desktop app (SPEC-014 D12) the app starts one model discovery when it opens (and after Retry or Start fresh), in the background; quitting cancels it. Every window uses that result: a composer opened while it runs shows "Loading models…" and then the models, without a Choose model step and without starting Codex a second time, and a window opened later has them at once. The host schedules the discovery when it opens the data folder (`Workbench::schedule_launch_discovery`), so a window that asks before it starts waits for it as for a running one: Settings > Providers shows "Checking providers…", never "The providers have not been checked yet" with Check providers, which only appears when no discovery ran or the launch produced no setup. When Codex cannot start, the composer shows the reason as before. **Refresh models** stays manual, and its result is what later windows show. Opening a view never starts a discovery. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core launch_discovery` (Windows), and from `desktop/` `npx vitest run src/features/composer`.

## Model capacity and retry

When a turn fails for a reason that may pass, PeerSpec tries again on its own until an attempt gets
through or you stop it. The discussion shows why the last attempt failed, a countdown such as
**Retrying in 40s · attempt 4**, and **Retrying (attempt 4)** in the transcript until that attempt
reports its own work. The first retry waits 5 seconds. Each later one waits twice as long, up to two
minutes. There is no limit on the number of attempts. **Retry now** starts the waiting attempt at
once and Stop ends the retries. Changing discussions does not restart the countdown, and messages
you send meanwhile wait for the turn.

**Codex failures that are retried.** These are the model at capacity, a lost connection, an
overloaded or failing service (HTTP 408 or 5xx) and a rate limit (HTTP 429). Codex first tries to
restore a lost connection itself, and PeerSpec takes over when it gives up. Codex names no error
category then, so PeerSpec relies on its earlier report that it was reconnecting. Once Codex confirms
that the turn ended, PeerSpec sends the request again in the same session, which already holds what
the failed turn did. This also covers a turn that had shown work and a queued edit, which keeps its
place in the queue. A used-up allowance, a refused sign-in or request, a full context and an
unrecognized error are not retried. If the Codex process ends after the message was sent, PeerSpec
cannot tell whether the turn ran, so that stays a manual **Retry**.

**When a session cannot resume.** If the provider refuses the session before it receives the
request, Peer Spec tries the same message once in a fresh session, without a countdown.
The refused session stays retired even if a revised request ran ahead of an older queued
message. A retry never reuses that session because another request succeeded earlier.
In **Separate sessions, edits in order** and **One session**, the replacement keeps the
request's place in the queue and later requests still wait for its result. A second refusal
pauses the queue for review. A stopped turn, a turn that showed work or asked a question,
and a request superseded by newer work are never replayed automatically. A full context
reported after delivery requires a manual retry because the agent may already have acted.
Focused checks are `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- queued_context_refusal agent::retries::`.

**Automatic retry of an interrupted turn (every provider).** A turn that failed before it showed
anything (no text, no work step, no question) because the provider was interrupted (its process or
server ended, its backend reported an error, or it ended the turn without answering) is retried on
its own: the core admits a new run of the same message and intent, which shows the same countdown
with **Retry now** and Stop. A passing failure is retried until an attempt gets through, on the
schedule above, and the attempts are counted across the runs. A turn that ended without answering
is retried once, because it may have used your allowance. This does not apply to
an ask beside a running turn, a queued request, a setup failure or a refused session.
Peer Spec skips the retry if the person stopped the turn or the discussion went on (a newer run, a
queued request, or a follow-up that was waiting before the first retry). A follow-up sent once the
retries began waits for them. The retry resends the person's words even when the failed turn's context had
received them. Each failure carries a typed kind (`failure_kind`: `ProviderSetup`,
`ContextRefused`, `Transient`, `NoOutput`, `Other`); a turn that ended without answering says
"‹Provider› ended the turn without answering." and is not counted as delivered, so the next turn
sends the message again. A backend that rejects the sign-in or the model is a setup failure, not a
passing one, and points at Settings → Providers: OpenCode listing no model (not signed in, checked in
the turn's own session or server before any prompt), OpenCode's `ProviderAuthError` and
model-not-found errors, ACP's `auth_required` error, and Codex's `unauthorized` error or an HTTP 401.
If Codex takes five minutes to open, resume or fork a discussion, nothing was sent yet and the turn
is retried like any passing failure. If it takes two minutes to complete its sandbox check
(`command/exec`), the setup error names that request and the message stays in the discussion for
manual retry. Check the selected Codex installation's sandbox setup before retrying. On Windows a pending system prompt can delay this check. PeerSpec gives
the provider one cold-start budget per attempt. Slow startup inside Codex can precede any
model output, including when Codex loads skills under a filesystem permission profile.
Run `pwsh scripts/test-core.ps1 -p peer-spec-core deadlines_are_phase_specific` to check the deadlines.
On Windows, `node scripts/e2e/run.mjs codex-sandbox-timeout` holds the scripted sandbox check
for two minutes and verifies that manual **Retry** produces one reply to the original message.
Overload, rate limits and a lost process or stream stay passing failures. Focused validation:
`pwsh scripts/test-core.ps1 -p peer-spec-core retries`,
`pwsh scripts/test-core.ps1 -p peer-spec-core providers::acp` and
`pwsh scripts/test-core.ps1 -p peer-spec-core providers::opencode`.

**A message that starts with `/`.** PeerSpec's own commands (`/ask`, `/design`) stay in the
message, but the prompt a provider receives never starts with `/`: such a message is introduced
with "The person's message:", so OpenCode and Claude Code do not take it for one of their own
commands. Steered messages are introduced the same way. A blank design request is not sent.

Focused core validation: `./scripts/test-core.sh -p peer-spec-core capacity_` (macOS) or
`pwsh scripts/test-core.ps1 -p peer-spec-core capacity_` (Windows), with the filters `retries` and
`a_connection_codex_could_not_restore` for the schedule and lost connections. From `desktop/`, run
`npx vitest run src/features/agent/CapacityRetryNotice.test.ts src/features/agent/AgentRunArea.test.ts`.

## Codex executable discovery

Codex executable discovery runs without a shell, in a fixed order: the saved path, `$CODEX_INSTALL_DIR/codex`, the official installer locations, the app process’s `PATH`, package-manager locations, then the npm package layout.

- **macOS:** the official locations are `~/.local/bin/codex`, then the Codex app bundle and the ChatGPT app bundle. In each bundle the native executable `Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex` is tried before the `Contents/Resources/codex-cli/bin/codex` launcher and the legacy `Contents/Resources/codex` location. The package-manager locations are `/opt/homebrew/bin/codex` and `/usr/local/bin/codex`; the npm package layout is not searched on macOS. Candidates must be absolute executable files.
- **Windows:** the official location is the Codex desktop app’s package (`app\resources\codex.exe`), newest installed version first. Only `codex.exe` counts on `PATH`. For an npm install (`%APPDATA%\npm` or `NPM_CONFIG_PREFIX`), the native `codex.exe` is found through the `@openai/codex` package’s own metadata. The `codex.cmd`, `codex.bat`, `codex.ps1` and extensionless npm launchers are never run or read, and a saved path naming one is refused. A candidate must be a native executable for the computer’s architecture.

Saved paths take precedence. A missing saved app-bundle binary first follows the relocated entrypoint in the same app; a saved path inside a Codex desktop app package that an update replaced is searched again. Other custom paths remain authoritative, including when unavailable. Discovery, the composer's send check, agent turns, skill listing and prompt refinement all use the executable this resolution finds, so a composer no longer reports "Codex is unavailable" for a moved Codex that discovery found. The saved path in `settings.toml` is not rewritten; the normal configure action persists a new one.

When the selected Codex cannot load your Codex configuration (for example a `config.toml` written by a newer Codex), discovery and agent turns are refused with guidance to update Codex or choose a newer executable; a newer installation further down the order is not used automatically. Focused validation: `./scripts/test-core.sh -p peer-spec-core agent::executable` (macOS) or `cargo test -p peer-spec-core --lib -- agent::executable platform::windows::programs readers_resolve_a_moved_saved_executable` (Windows).

## Optional providers

Every provider is optional, Codex included (SPEC-010 increment 2). Settings → Providers lists each provider the same way: a row with the state (Ready, Not installed, Not signed in, Too old, Unavailable, Off), the version, how it is signed in and an on switch, and, in the selected provider's details, the program, found automatically (**Find** checks it again and says so when no program is found) or chosen with the native file dialog (**Choose…**, then **Reset to automatic**), and, when it cannot run turns, what resolves that (PeerSpec never collects credentials; Claude Code's details show `claude auth login` to copy and run yourself). Codex is on for every existing installation. A provider that is off starts no program, discovery or check, its models are not offered in the composer, and a turn that names it is refused ("Codex is turned off"); saved choices that name it are kept. With none on, reading and discussions work and the composer says to turn a provider on. The launch loads the status of the providers that are on in the background, so the first window never waits; Settings shows "Checking…" until it is known; **Check again** in a provider's details reads that provider only. Focused validation: `./scripts/test-core.sh -p peer-spec-core provider_settings` and, on Windows, `node scripts/e2e/run.mjs agent-providers`.

## Google Antigravity provider

The direct Google Antigravity provider is unavailable in this build. Existing conversations, authors and saved model selections keep their original provider identity. If a discussion still selects Antigravity, choose another available provider to continue. Gemini models offered by your OpenCode installation remain available through OpenCode.

The focused Windows check is `pwsh scripts/test-core.ps1 -p peer-spec-core --lib antigravity`. On macOS, run `./scripts/test-core.sh -p peer-spec-core --lib antigravity`.

## Claude Code provider

Claude Code can answer Ask and Request edit turns beside Codex (SPEC-010 increment 1). It is off until you turn it on in Settings → Providers; Codex keeps its settings unchanged. PeerSpec runs your own installed and signed-in Claude Code; it never installs, updates or signs in to it and never reads your credentials. Settings finds the native `claude` program without a shell (the saved path, `~/.local/bin`, the `PATH`, then Homebrew or WinGet links; launcher scripts are never run). **Check** reuses the result of `claude --version` while the verified program is unchanged, runs `claude auth status` each time and shows Ready, Not installed, Not signed in or Too old (the oldest supported version is 2.1.296); only the sign-in state and method are read, never the account. While Claude Code is on, its models appear in the same model pickers as Codex models; a model stays with its provider.

**Claude Code's models (SPEC-021 D7).** The models and their reasoning levels come from the installed program: PeerSpec starts it as a turn does (same restricted command line and environment, no model request, no cost), asks for its model list (`initialize`) and closes it. The launch discovery, **Refresh models** and **Check again** ask again; turns and the composer reuse the result while the program (path, size, modification time, contents) and PeerSpec's discovery command are unchanged, so only a turn without a known list asks first (about 2 s). A model is what the program lists: its alias or variant (for example `opus`, `claude-fable-5-1[1m]`) is passed to `--model` as listed, and the session may report the full model it stands for. A model is named with its exact version from the full model it stands for (the alias `sonnet` is shown as "Sonnet 5.5"), not with the family alone. The program's own "Default" entry is not offered when another entry is the same model. A model without reasoning levels is not offered. The program names no default level, so a model's default is PeerSpec's curated default for it when offered, else medium, else its first level. When the list cannot be read (the program fails, does not answer within 30 s, or answers with something PeerSpec does not understand), the curated list (Opus 5.6, Fable 5.2, Sonnet 5.6, Haiku 5.5 and the previous Opus 5.5, Fable 5.1 and Sonnet 5.5, low to max) is used and the provider's status says the list is not from the program and why (`model_source`). Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --tests --lib -- providers::claude choice`; a deliberate check against the installed program: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored --nocapture real_claude_discovery`.

Claude Code's Ask and Auto review turns use restricted mode (no user or project settings, hooks or MCP servers), with its default or automatic permission reviewer. Built-in file tools follow the credential and workspace rules below. On macOS, Bash starts in Claude Code's sandbox; a command that needs native account access can request an unsandboxed retry. In Ask, the card shows the command and that it will run outside the sandbox; in Auto review, Claude Code's reviewer decides. On Windows and Linux, Bash is already unsandboxed and follows the discussion's approvals. Full access uses Claude Code's native bypass mode. PeerSpec does not enable its command sandbox in that mode; managed sandbox settings may still apply. PeerSpec still selects its supported tools and integration settings; a managed policy that prevents bypass is reported rather than silently substituting narrower access. In scoped modes, the project file-write hook checks canonical paths against the project and scratch, rejecting protected paths and symlink escapes. If Claude Code reports another model, extra tools, an MCP server or a non-built-in plugin at session start (for example from managed settings), the turn is refused with what was found. Answers stream; Stop interrupts the turn; the next turn in the discussion continues the same Claude Code session. Request edit changes files in the workspace and the core derives the suggestion from them, as with Codex. Each run records a matrix (file tools, commands and integrations). Steer now reaches a running Claude Code turn when its session reports message lifecycle events (`msg_lifecycle_v1`, as 2.1.296 does; see [Follow-ups](#follow-ups-send-after-this-turn)); a session that does not has Steer now disabled with the reason. Claude Code asks through the same question form as Codex (its `AskUserQuestion`, answered back to the held turn; `node scripts/e2e/run.mjs claude-question`). `$` skills come from Claude Code's skill folders and reach the turn as captured instructions (see [Skill selection](#skill-selection)); a steered message that selects one waits for the next turn. Not yet available with Claude Code: prompt refinement and a separate limits refresh (the context usage and limit events of your own runs are read; see [context usage and account limits](#context-usage-and-account-limits-core-and-host)). Choosing a model of the other provider in a discussion warns before sending and then opens a new agent context for it (see [Switching model or provider](#switching-model-or-provider-in-a-discussion)). Claude Code keeps its own session transcripts under `~/.claude/projects/`.

**One Claude Code process per discussion (SPEC-026 D10).** A discussion's agent context keeps one Claude Code process across its turns: each turn is one message to it, and the process stays after the answer. It restarts (resuming the same session) when the turn needs another setup: commands or web access switched, another reasoning level, another Claude Code program or version, or after a failure. Another model is switched in the running process. Stop interrupts the turn and keeps the process. A process idle for 5 minutes stops, at most 3 stay alive (the least recently used stops first; one with a turn in progress never does), and all stop when the discussion's context is reset or closed and when PeerSpec quits. Its scratch and turn context are in a folder of the context (`agent-workspaces/<context>/claude-turn/`), not the run's own. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::providers::claude` (SCN-427 with the fake Claude Code), and on the real window `node scripts/e2e/run.mjs steer-now quit`.

Focused validation (Windows): `cargo build -p peer-spec-core --bin fake-claude` then `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- claude agent::persistence`; from `desktop/` `npx vitest run src/features/settings src/features/composer`. The real-binary proof on Windows is recorded in the [SPEC-016 evidence](../../.specs/SPEC-016-agent-workspace/evidence/README.md).

## OpenCode provider

OpenCode can run Claude and other connected backend models through the same Ask and Request edit
flows. Install OpenCode **1.19.3 or a later 1.x release** (`opencode-ai`) or **OpenCode 2**
(`@opencode/cli`, verified with 2.1.4), run `opencode auth login`, select Anthropic
and enter your Anthropic API key, then enable **OpenCode** in Settings → Providers and check it.
Choose an OpenCode model such as `anthropic/<model>` in the model menu. PeerSpec never reads or
stores that key. A Claude Code subscription login is separate from an Anthropic API key. The
installed version chooses how PeerSpec drives it: 1.x over ACP (this section), 2.x over its
HTTP server ([OpenCode 2](#opencode-2), which adds question forms and earlier steer confirmation).
Nothing else in the interface differs.
The composer's menu shows full backend-qualified names; the selected chip shows just the model
name, such as **Claude Opus 5.5**, without the **Anthropic/** prefix.

Authentication is labelled **Managed by OpenCode**. Ready means OpenCode listed connected backend
models; PeerSpec does not claim to know which credential method each backend uses. The installed
Anthropic connection was also verified with the deliberate real-Claude check below.
Existing OpenCode credentials are used automatically. The copied `opencode auth login` command is
only needed to add or change a backend connection; there is no separate API key setup in PeerSpec.

**Connect Google Gemini or DeepSeek with your API key.** In **Settings → Providers → OpenCode**,
choose **Google Gemini** or **DeepSeek** under **Connect provider**. Copy the command, run it in
a terminal and enter your key at OpenCode’s prompt. For Gemini, get a key from
[Google AI Studio](https://aistudio.google.com/apikey).

| Provider | OpenCode 1.x (1.19.3+) | OpenCode 2.x | Model prefix |
| --- | --- | --- | --- |
| Google Gemini | `opencode auth login --provider google` | `opencode auth login google` | `google/` |
| DeepSeek | `opencode auth login --provider deepseek` | `opencode auth login deepseek` | `deepseek/` |

Choose **Check again**, then select a model with the matching prefix in the composer. The model table
and menu show the backend before the model name, even if two connections list the same model. Models under
`opencode/` use OpenCode’s own connection. **Choose in terminal** opens OpenCode’s full provider
list when you run the copied command.

The Rust adapter uses OpenCode's ACP stdio protocol, with no added SDK or dependency. Metadata
discovery starts the CLI and creates an empty session to read its connected models; it makes no
model request. Discovery selects each model in that disposable session to read its own reasoning
levels; it does not change existing conversations. No model list is substituted when discovery
fails. The reasoning menu lists the levels OpenCode actually reports for the selected model.
The menu offers concrete levels, without ACP's **Default** option. Anthropic and Google prefer
High when offered; OpenAI and OpenCode prefer Medium, then High. Other models use their reported
concrete level or first advertised level. Saved Default choices resolve to that supported level.
Models without reasoning variants show no reasoning control. Each discussion resumes its own OpenCode session; replayed history is not posted
again. An interrupted or uncertain prompt requires a fresh context rather than automatic replay.
Answers stream, Stop cancels the session and reaps its process tree, and Request edit changes the
private copy before the core derives a proposal. In specification discussions, file-tool edits reach canonical files through acceptance; project discussions edit the selected project directly.
OpenCode's reported thinking appears in the transcript's work steps, separate from the final answer;
tool output and file contents are not retained there. ACP does not report thinking-part end times,
so a thinking step ends when the answer, a tool call, a plan or another thinking part follows it, or
when the turn ends (focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core acp`).

Every shell command requires **Allow** or **Deny**, once per request, unless the discussion has
Full access or allows its commands (**Allow for this discussion**, see [Access](#access)). Commands run **without an OS
sandbox**, with the user's filesystem and network permissions; provider details and command
approvals explain this. The composer shows no persistent sandbox badge. An approved command can
change canonical files directly, outside proposal review.
In Ask, file tools read and search anywhere but the credential paths and PeerSpec's data folder. Full access allows supported file tools with your account's access. An
edit outside the private copy or selected project and scratch asks with an approval card, and is
allowed at once under Full access; edits of the repository (in specification discussions), the
captured context and PeerSpec's data folder are refused (see [Access](#access)). A refused file or web request is answered with OpenCode's own
reject option, so the agent sees a rejected tool call (ACP carries no reason with it). File tools
cannot bypass these rules through the approval card. Unknown client operations
and unapproved tools are refused. A second simultaneous approval is denied; the agent may retry it.

PeerSpec supplies its own agent configuration: project/user configuration, external plugins,
MCP servers, automatic skill loading, formatters and language servers are not loaded. OpenCode still uses its own
stored backend credentials and API-key environment variables. `OPENCODE_DISABLE_CLAUDE_CODE` only
disables importing Claude Code's local prompts/settings/skills; it does not disable Anthropic models.
Custom backends configured only in the user's OpenCode configuration are not loaded by this
isolated adapter. The Web access switch governs web tools; an approved shell command can still
access the network. Question
forms, prompt refinement and manual compaction are unavailable; ordinary
follow-ups still run after the current turn. OpenCode asks its questions in the answer text:
its `opencode acp` server does not register its question tool for ACP clients
(`OPENCODE_CLIENT=acp`), and its ACP agent forwards only permission requests, never a question
(checked against OpenCode 1.19.3), so there is no ACP request the question form could answer.
OpenCode 1 keeps its ACP process and loaded session for compatible follow-ups. After a restart or a change to the launch settings it loads the saved session again when compatible. Changing Web access preserves the OpenCode session. Each turn applies the switch to the
web tools' permission requests.

**Steer** works: the message is sent as another prompt on the running OpenCode session,
which takes it into its agent loop at the next step (if the loop already finished, OpenCode runs
it as its own loop). The message counts as delivered only when OpenCode answers that prompt with
a completed turn; an error answer returns it to the list. The turn finishes after the original
prompt and the steered one have both answered, and the reply contains the text of both. One
steered message is sent at a time; messages queued after the original prompt answered wait for
the next turn. OpenCode answers a steered prompt only when its whole agent loop ends, so the row
shows **Sending** until the turn finishes, also while a command runs; it then settles with the
turn (checked against `opencode acp` 1.19.3 mid-turn, at the turn's end and during a command).
While the turn waits for an approval, Steer is refused and the row waits.
A Stop before the steered prompt answers leaves it undecided: it is not re-sent.
A steered message that selects a `$` skill is not sent during the turn; it returns to the list
and runs as the next turn, where its skill is captured. Focused validation with the real window: `node scripts/e2e/run.mjs opencode-steer`.

`$` skills are OpenCode's own: the packages in the folders OpenCode reads (see
[Skill selection](#skill-selection)); Codex is not needed. The selected package is captured and
digest-checked, then its SKILL.md instructions and captured resource directory are sent in the
prompt. No new read access to the original skill directory is granted; supporting files use
ordinary file permissions and commands still require approval. OpenCode's own skill loading stays
off, so no unselected skills are loaded. A changed or missing capture fails before the prompt.

When OpenCode reports context usage, the context meter shows it. Its reported cumulative session
cost and currency, including a reported zero, go into the reported cost ledger (see **Reported
cost** below). This is OpenCode's cost figure, not a verified invoice, account balance or remaining
API credits. Missing or invalid cost stays unavailable. The new `opencode` provider ID is persisted in model choices,
authors and runs, and `[provider.opencode]` is added on a settings save. Older settings keep it off.
Older builds cannot read choices or runs naming this provider.

Focused validation: `./scripts/test-core.sh -p peer-spec-core providers::acp` (the generic ACP
turn driver, including steering) and `./scripts/test-core.sh -p peer-spec-core opencode`; provider settings regression:
`./scripts/test-core.sh -p peer-spec-core agent::persistence`; captured skill validation:
`./scripts/test-core.sh -p peer-spec-core --lib agent::skills`; in `desktop/`,
`npm test -- src/features/settings src/features/usage src/features/composer` and `npm run typecheck`.
Regenerate desktop wire types through
`PEER_SPEC_UPDATE_DESKTOP_BINDINGS=1 ./scripts/test-core.sh -p peer-spec-desktop bindings`.
Real paid model calls and file-tool enforcement against a real model require deliberate validation.

Deliberate installed-program checks:
`./scripts/test-core.sh -p peer-spec-core --lib real_opencode -- --ignored --nocapture`
uses the installed CLI for metadata, one small paid Haiku edit of disposable sample text,
and two small command-approval requests (`pwd` in a disposable sample folder, Allow and Deny).
Run these deliberately because they use the connected Anthropic credentials. The metadata test
sends no model prompt. The command test requires a real approval before either decision and
checks canonical sample bytes remain unchanged; both decisions end with the agent's own answer.

ACP omits paths from some permission requests, so the adapter joins them to the corresponding
tool update by toolCallId and checks all reported paths. A directory prerequisite can reuse a
shell tool's ID with kind `other`; its own directory targets are checked separately without
granting command approval. Other changed tool kinds or command inputs are refused. User Deny
selects the provider's reject-once option when offered; Stop cancels an open request. A refused
request (Deny, or one PeerSpec refuses itself) lets the agent continue without it and answer:
the launch sets OpenCode's `continue_loop_on_deny`, without which OpenCode ends the turn with no
answer. Adversarial
live-provider file containment has not been tested. The Windows/Linux CDP E2E harness does not
run on the macOS WebKit build; macOS verification must use its real window. Verified the
OpenCode-only Home → Send → command approval → Allow → completed reply flow in the rebuilt
macOS app with disposable state. The original directory/tool kind mismatch did not occur.

### OpenCode 2

OpenCode 2 (`opencode --version` prints `opencode v2.x`) has no ACP server; PeerSpec drives its
HTTP server and event stream instead (`crates/peer-spec-core/src/agent/providers/opencode/server/`).
The npm package's native program (`%APPDATA%\npm\node_modules\@opencode\cli\bin\opencode.exe` on
Windows) is found like 1.x's; a saved program path wins. OpenCode 1.x keeps the ACP path above,
including its ACP-only limits. A major version other than 1 or 2 is refused.

**The server.** The core starts one server per OpenCode program on first use (discovery or a
turn): `opencode serve --stdio --hostname 127.0.0.1 --port 0`, on this computer only, with a random
password made for that start and kept only in memory (`OPENCODE_PASSWORD`; OpenCode removes it from
its own environment before any tool runs, and it is never logged or written). The server must print
its address and report version 2 on `/api/info` within the same 30-second deadline. Cancelling
a start also stops the server if its status response is stalled. Every discussion has its own
OpenCode session on that server. A server whose process ended (a crash) or whose program changed is
replaced at the next use; one unused for 10 minutes stops; PeerSpec stops it when it quits, also
while a model check still uses it. Closing its stdin ends `--stdio` mode and the process tree is
killed after a short grace, so no server is left running. A turn whose server ends fails with
"OpenCode ended before completing the prompt". A discussion whose OpenCode session the server no
longer knows (removed in OpenCode, or OpenCode's data reset) fails that turn once; the next turn
starts a new OpenCode session.

**Isolation.** The launch gives OpenCode an empty configuration folder under the data directory
(`opencode-server/`), no project configuration (`OPENCODE_DISABLE_PROJECT_CONFIG`), no Claude Code
import, no plugins, MCP servers, skills, instructions, formatters, language servers, snapshots,
sharing or updates, and one primary agent, `peer-spec`. Every session is created with that agent
and with PeerSpec's permission rules (deny everything, ask for read, glob, grep, edit, shell,
external_directory, webfetch and websearch, allow questions; the last matching rule wins). A
resumed session gets the agent, model and rules again. OpenCode merges "Always allow" approvals
saved for a project after the configured rules, so a project with saved approvals is refused
before the prompt: remove them in OpenCode first. Shell commands inherit PeerSpec's host environment
in every permission mode, including backend API keys supplied as environment variables. PeerSpec
removes OpenCode server credentials and points temporary files at the turn's scratch folder.
Use OpenCode's login prompt to keep a backend key out of the inherited environment.

**Requests.** Each permission request is decided as for 1.x: read and edit name files (relative to
the session's folder), checked against the turn's file authority; glob and grep must keep their
patterns inside the searched folder, which must be readable without reaching a denied path;
entering a folder outside the project (`external_directory`) needs only the folder to be readable,
since every file used there asks again; web tools follow Web access; commands follow the approval
mode with the approval card (the command line and folder come from the tool call). Everything else
(OpenCode's own subagents and skill tool, todo lists, MCP tools) is refused. A refusal carries a reason,
so the model goes on without the tool; OpenCode then also refuses that session's other open
requests, and their cards close. Requests that need you are shown one at a time, in order.

**Questions.** OpenCode 2's question tool opens a form; PeerSpec shows it in the shared question
form (each question's header, text and options, Other when the question takes a typed answer,
several choices for a multiple-choice question) and sends the answers back as the form's reply.
A form that is not a question form, or one with a field type the form cannot show, is cancelled
with a reason.

**Steer.** A steered message is sent as another prompt with delivery `steer`. It is confirmed when
OpenCode records it in the session (`session.inbox.delivered`), which happens at the agent loop's
next step, not when the loop ends; the row then leaves the list while the turn goes on. While an
approval card waits, a steered message is sent at once and OpenCode delivers it after the
approval is answered. A refused
prompt returns it to the list; a send that may have reached OpenCode becomes uncertain and is not
re-sent. Messages that select a `$` skill run as the next turn, as for 1.x.

**Stop** interrupts the turn's child sessions and its session (OpenCode also interrupts a running
subagent with its parent), refuses the open requests, and leaves the server running.

**Usage and cost.** The context meter shows the last step's tokens (input, cache read and write,
output) against the model's context window from `/api/model`. OpenCode's cumulative session cost
(`session.usage.updated`, in US dollars) goes into the reported cost ledger, a reported zero
included. Models are the server's enabled models, offered as `<backend>/<model>`; their variants are
the reasoning levels (no variants: no reasoning control); image input follows the model's reported
input types. Answers stream from the session's text events; a subagent's text is not the answer.

**Subagents.** The agent can start one kind of subagent, PeerSpec's own `peer-spec-helper`. OpenCode's
built-in `general` and `explore` stay refused: a child session follows the rules of its own agent, not
its parent's, and theirs would run tools without asking. The helper has exactly the main agent's rules,
so each of its requests goes through the same file authority, approvals and Web access. Its commands get
the session's environment and scratch folder. A subagent left running in the background is
interrupted when the turn ends, because nobody could see or answer it afterwards. OpenCode 1.x
does not get subagents: over ACP a subagent's permission request never reaches PeerSpec, so the turn
would hang, and allowing its tools in advance would bypass PeerSpec's checks (checked with 1.19.3).

**Not supported with OpenCode 2:** prompt refinement (as for 1.x) and project
skills loaded by OpenCode itself.

Research, from OpenCode's own source at tag `v2.1.4` (github.com/anomalyco/opencode, commit
68bc26b7) and the running server's `/openapi.json`, with t3code only as a cross-check:
`packages/cli/src/server-process.ts` (launch, `--stdio`, password handling), `packages/server/src/`
(routes: sessions, prompt with `delivery`, interrupt, environment, permission and form replies,
models, saved permissions; Basic auth with user `opencode`; the event stream with a first
`server.connected` event and a heartbeat every 15 seconds, live only), `packages/core/src/tool/plugin/`
(each tool's permission action and resources; `question.ts` for the form fields), `permission.ts`
(last matching rule wins, saved rules merged after configured ones) and `file-access.ts` (relative and
absolute resources, `external_directory`). Message IDs are unique across OpenCode's whole database,
so PeerSpec generates each prompt's ID in OpenCode's own ascending form. Probed with the real 2.1.4
server and the free `opencode/deepseek-v4.1-flash-free` model (cost 0): the question form and
permission replies round-trip, a steer is delivered before the execution ends, and an interrupt
ends a running command (`tool.failed` aborted, then `execution.interrupted`).

The HTTP client is `ureq` 3.4.2 (MIT OR Apache-2.0) without TLS. PeerSpec handles event-stream framing.
Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib opencode`
(macOS: `./scripts/test-core.sh -p peer-spec-core opencode`; the scripted server
`tools/fake-opencode` is built with the package's binaries), and with the real window
`node scripts/e2e/run.mjs opencode2-google-gemini opencode2-edit opencode2-question opencode2-steer opencode2-stop` (the 1.x
fallback: `opencode-approval opencode-steer opencode-skill`). Deliberate check with an installed
OpenCode 2 and a free model: `PEER_SPEC_REAL_OPENCODE2=<path to opencode.exe>` then
`pwsh scripts/test-core.ps1 -p peer-spec-core --lib real_opencode2 -- --ignored --nocapture`.
Checked with OpenCode 2.1.4 on Windows and `opencode/deepseek-v4.1-flash-free`: the Request edit
turn edited the README through a permission request, became a proposal, and reported cost 0 USD.
Not checked with a real model: question forms, steering and Stop (covered by the scripted server
and the probes above), images, and macOS.

## Switching model or provider in a discussion

The composer shows no note about provider sessions when its model, reasoning level or provider changes, and a turn records none, as in OpenCode. Another model or reasoning level of the same provider continues the discussion's agent context. Sending with another provider closes the old agent context and opens a new one, since a context is bound to one provider; the new one receives the discussion as every first turn does, and changes waiting for review stay in their change cards. This holds in every editing mode: One session's worker keeps its context when the model or reasoning changes (the new choice is saved) and starts a new worker context only for another provider, a requested fresh context or a context that cannot continue. A context that cannot continue is replaced on the next turn instead of refusing it: one whose last delivery was never acknowledged because that turn stopped, failed or was interrupted after sending, and one whose provider refused the latest turn (also when a Stop raced that refusal). A context still in use by a running turn is never replaced. Focused validation: `node scripts/e2e/run.mjs model-switch`; core: `pwsh scripts/test-core.ps1 -p peer-spec-core another_provider_opens a_context_that_cannot_continue scheduling_worker_context_rotates`.

## Web access

Both providers may use the web by default (SPEC-026 D6); Settings → Providers → each provider has a **Web access** switch (see [Settings and storage](settings-and-storage.md)). Claude Code is offered `WebSearch` and `WebFetch`; Codex web search is set by PeerSpec. Every search query and fetched address is a work step of the run (labelled "Searched the web" with the query and "Fetched" with the address) in the transcript's opened work line and in the run's details. The switch also controls network access for sandboxed commands. Full access and approved unsandboxed commands can still use your account's network when the web tools are off. Focused validation: `node scripts/e2e/run.mjs web-steps`.

## Approvals

When Codex or Claude Code wants to do something outside the rules of its turn (for example a command that needs the network while Web access is off, a write outside the private copy, or a tool the turn does not allow), the run waits and the discussion shows an approval card in place of the question form: **Allow this command?**, **Allow this network access?** (with the host), **Allow these file changes?**, **Allow these permissions?** or **Allow this tool call?** (with the tool). The card shows the command, or the tool and its input, then the folder and paths it would touch and the provider's reason. The texts are the provider's own and are cut at 4 KiB. **Deny** (bordered) and **Allow** (prominent, with a small arrow attached) answer at once; the arrow (**More approval options**) opens a menu with the request's further answers, each with its description. A command request where no sandbox confines commands (Claude Code on Windows and Linux, OpenCode) offers **Allow for this discussion**: it allows the command and lets the discussion's later commands run without a card, also in the running turn (see [Access](#access)). Codex requests do not offer it. Nothing runs before you choose, and the status line reads "Waiting for your approval". A failed answer (for example a request that is no longer live) shows its reason on the card and keeps it. The same card shows wherever the question form shows (the discussion, Home, Agent work). **Stop** on the run denies every open approval. Prompt refinement never asks: a refinement turn refuses such actions. Collaboration shows what it shows for any question. Focused validation: `node scripts/e2e/run.mjs agent-approval` (Codex) and `node scripts/e2e/run.mjs opencode-approval` (OpenCode; it chooses Allow for this discussion and checks the Access chip's Commands allowed row); the core's rules: `./scripts/test-core.sh -p peer-spec-core approvals` (macOS) or `pwsh scripts/test-core.ps1 -p peer-spec-core approvals`.

## Access

Each discussion has one access choice: the **mode** decides how much access the agent starts with and who answers permission requests. It is saved with the composer and frozen as `access: {"mode": …}` when a turn is admitted. File changes are direct and have Git-backed review and Undo, independently of this permission mode.

Modes:

- **Ask** (the default): you answer each request with an [approval card](#approvals). A write outside the turn's folders asks, and so does a command where no sandbox confines it.
- **Auto review:** the provider's own reviewer answers the requests instead of you. Codex runs with `approval_policy = "on-request"` and its `auto_review` reviewer; Claude Code runs with `--permission-mode auto`, and when Claude Code reports that it started in another mode (auto mode is not available for the account or the platform) the turn stops with a message and no answer is published. OpenCode has no reviewer and does not offer Auto review: a discussion whose own mode is Auto review cannot send to an OpenCode model ("OpenCode has no automatic reviewer. Choose Ask or Full access."), and OpenCode's default cannot be Auto review.
- **Full access:** the agent's file tools and commands use your ordinary account's filesystem, credentials and network without routine approval. Codex uses `:danger-full-access` with approvals disabled; Claude Code uses `bypassPermissions` without PeerSpec enabling the command sandbox. OpenCode's supported file and command requests are allowed without a card. Managed provider requirements still apply.

A local specification discussion edits its real folder. Editing workers, design Variations and joined specifications retain the isolation their workflows require. There is no Review first / Apply directly setting.

A turn started by another person's request (you approved it, or their requests run without asking) always runs in **Ask**, so their message cannot run a command outside the sandbox without the owner's approval.

Questions the agent asks still come to you, and prompt refinement never asks or inherits Full access. The file and network limits below describe sandboxed execution. An unsandboxed command can use native Git credential helpers and signers; approval does not grant OS administrator rights.

**Commands for this discussion.** Where no sandbox confines commands (Claude Code on Windows and Linux, OpenCode), a command's approval card offers **Allow for this discussion**. It allows the command and sets the discussion's `commands_allowed`; the discussion's later commands, also in the running turn, then run without a card. A turn that answers another person's request (approved, run without asking, or posted from their follow-up) never uses it: each of its commands asks the owner, and its card offers only Allow and Deny. A native exception to a Codex or macOS Claude Code sandbox applies only to the approved request. It does not allow later commands for the discussion.

**The Access chip.** The composer offers Ask, Auto review (when the provider supports it) and Full access. Its name reports the permission mode and whether commands are allowed for this discussion. The menu also revokes an existing app screenshot grant. **Use default** follows the provider's mode again. Commands allowed can be turned off here; only an approval card turns it on. Changes apply to the next turn; keyboard navigation and accessibility follow the shared menu controls.

**Changing access** replaces the provider session when Full access is turned on or off. Switching between Ask and Auto review keeps the context. Permission choices do not change where the agent edits.

### In-place edits and Undo

Local specification edit turns work in the real folder. Their change card offers review and Undo after the turn. **Answer only** (`/ask`) and **Prepare worker request** ask for text. PeerSpec does not attribute file changes observed during either turn to the agent or give them an Undo action, including after interrupted-run recovery. This is an attribution rule: a standalone answer still uses its discussion’s configured provider permissions. A separate ask beside a running turn writes only to its scratch folder.

- **Before the turn** the core captures exact regular-file bytes in a private Git repository under the app's data directory. PNGs, fonts, contact cards and other file types are included; a textual diff is not a condition for recording a file. The project does not need a Git repository, but the Git executable is required before the agent starts. Files over 20 MiB, links, unreadable entries and the source rules' ignored folders remain outside the snapshot; traversal stays bounded. Crowded source folders are included. In **Separate sessions** the in-place turns of a specification run at the same time, each with its own snapshot, change and Undo; the other two modes run edits in order through their queue. A turn waits before its start only for an Undo and for a turn that has ended and is still recording its change.
- **After an edit turn**, including a stop or failure, Git compares exact snapshots. Modified, added and deleted regular files become one applied turn change with **Review** and **Undo**. Binary files remain included; their review says when no text diff is available. Text presentation is bounded to 2 MiB per file and 4 MiB overall without excluding the bytes from Undo. Changes above 2,000 files are diagnosed explicitly. An interrupted turn is recovered from its persisted baseline.
- **Turns at the same time.** Every change starts from its own turn's snapshot, so Undo brings back what the files held when that turn started. A turn that ends while other edit turns of the specification run, or after some ended beside it, decides each changed file by what the agents reported editing, their subagents included. A file only this turn's agent reported is its own. A file only another agent reported is left to that agent's change, unless its turn ended without recording it; so is a file that still holds exactly what another turn recorded. A file both agents changed, or one no agent reported (a command wrote it), is in this change but **uncertain**: Undo asks about it like about a file that changed since. A file both agents changed is therefore in both changes. When a file is gone that is not certainly this turn's, also one another agent made meanwhile, the files this turn created are uncertain too: one of them may be the same file moved. A turn that only answers records nothing; when its agent edits a file all the same, that file is uncertain in the edit turns beside it, also when a third turn recorded it. The reported edits are kept with the run, so turns interrupted together are recovered by the same rule, oldest first. A recovered change is certain only of the files its agent reported, because your own saves during the turn cannot be told apart any more.
- **Outside the specification.** The project's other files (a Git project's working tree without ignored files; any other project folder with the usual skipped folders) are stamped by size and change time before the turn, leaving out PeerSpec's data folder, files over 20 MiB and folders holding 200 files or more. A file there that changed by the end of the turn, by the agent or anything else except a file only another turn of the specification reported editing meanwhile, is a row of the turn change's card and of its review's file list, after the specification's files and counted in "N files changed": its name with the folder, and an A or D mark for an added or deleted file (a modified file has no mark, as everywhere). It has no lines and no Undo, and a click on it opens nothing: the turn change and Undo cover the specification folder only. A turn that changed only such files records no turn change and so shows no card. A review of a change that has only such files shows a dialog sized to its file list, with no diff pane. With more than 50,000 such files, when they cannot be listed, or when the change is recorded after a restart, the run says "Changes outside the specification were not checked."
- **Checks.** Extensions that check a changed file run after the turn; their errors show on the change (**Problems found in this change: …**) and go back to the agent as an automatic fix, each fix a turn change of its own (see [Extensions](extensions.md)). If all provider slots are occupied, the change stays available with its findings. If you undo a change or a later edit supersedes it before its queued fix starts, PeerSpec skips that fix.
- **Undo** on the card, or **Undo all** on the review page, undoes every file not undone yet; **Undo** in a file's header on the review page undoes that file. Undo goes through the journalled acceptance path and is kept in local history. When one of the files changed since the turn, or another agent may have changed it during the turn, nothing is overwritten: PeerSpec asks **Restore these files too?** (**this file** for one) with **Keep them** (they stay, the rest is undone) and **Restore them** (the exact bytes from before the turn come back; a file the turn created is deleted, and the question names it). When the choice leaves nothing to change, the question just closes. Undo is refused while any in-place turn of the specification runs.
- **Other changes during the turn.** You are never blocked while the agent works: your own edits, a suggestion you accept, a guest's edit the app applies and an Undo of another change are written at once. Such a file is not part of any running turn's change, and Undo of the turn leaves it as that change wrote it; this holds also for a change written while the turn's snapshot is read, and when the agent writes over the file right after it. If a change cannot be kept apart (its text could not be stored), it is still written and the run says the turn change may include it. Switching the project's Git branch waits until every turn has ended ("Wait for the agent's turn to finish"). A file the agent had already changed keeps counting as the agent's: a suggestion based on the older text is refused as out of date, and your own edit on top of the agent's text becomes part of the turn change, so Undo of that file takes both back.
- **Shared specifications.** When the turn ends, everyone reading the specification gets its files at once, guests of a shared specification included; an Undo reaches them the same way. A copy of someone else's shared specification in your own checkout is read only: an edit request there is refused before the agent starts. A specification you joined never edits in place: your agent works in its private copy, and its change is sent to the host when the turn ends, where the host's rules for guests' agent edits apply (see [Collaboration](collaboration.md)). Full access still lets its commands run on your computer.
- **Providers.** The turn's working folder is the specification folder: Codex gets it as a writable root, Claude Code's write rules allow it and keep the repository protected, and OpenCode's file authority allows it.

Host command: `undo_turn_change` (proposal, paths, keep / restore choices). Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core in_place` (snapshot bounds, comparison, changes outside the specification, turns at the same time and whose change each file is, Undo per file, keeping and restoring, checks after the turn, other writes during the turn, a joined specification's turn in a copy), `pwsh scripts/test-core.ps1 -p peer-spec-core runs_in_ask_instead_of_full_access` and, in `desktop/`, `npx vitest run src/features/review/revert.test.ts`; on screen with two apps `node scripts/e2e/run.mjs people-in-place people-request-full-access people-steer-full-access people-allowed-commands`.

**Defaults.** A discussion without its own mode follows the default of its provider (`mode` under `[provider.codex]`, `[provider.claude]` or `[provider.opencode]`). The choices are Ask, Auto review and Full access; OpenCode does not offer Auto review. Settings → Providers changes that default. A side chat inherits its parent's mode without the commands allowance. Its model follows the last saved discussion model or, if none is saved on this device, its parent's model. The commands are `save_composer_preferences`, `provider_mode` and `save_provider_mode`.

**Schema 54.** The transactional upgrade removes the retired `specification_changes` preference and closes provider contexts rooted in the old copies. Permission modes, drafts, source history and immutable proposal evidence are preserved. Earlier builds cannot open the upgraded store. The retired settings key is ignored and disappears on the next settings save; `agent-edits.json` is no longer consulted.

**Earlier settings.** The removed approval modes, Auto review, the Claude Code commands switch, per-specification Auto-accept edits and conflict handling are not read any more: `[provider.*] approvals`, `auto_review` and `commands` are ignored and gone after the next save. **Schema 47** moves each discussion's and draft's saved automatic edit approval into its access (`true` → apply directly, `false` → review; without one, the specification's own approval), drops the per-specification approval, the conflict policy of saved editing options, agent reconciliation requests and the jobs' reconciliation columns, all in one transactional upgrade from schema 46 that keeps every other row. Older builds cannot open the upgraded store. Changes already held for review stay held.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core access` and `pwsh scripts/test-core.ps1 -p peer-spec-core schema_47`, `... schema_50`, `... composer` (macOS: `./scripts/test-core.sh -p peer-spec-core access`); the providers' mappings: `pwsh scripts/test-core.ps1 -p peer-spec-core file_authority`, `... claude::invocation`, `... opencode::server::permissions` and `... codex::policy` and `... claude::stream`; on screen `node scripts/e2e/run.mjs access-chip settings opencode-approval`.

## Agent file access

In Ask and Auto review, file tools and sandboxed commands start with limited writes and protected credential locations. The normal writable location is the specification's private copy or direct-write folder, the selected registered project, and scratch. A nested project's normal access does not include writes to the enclosing repository. The deny list protects credential stores, signing keys, browser and provider data, and PeerSpec's own files. Add protected read locations in `containment.json` in the data folder, for example `{"version": 1, "denied_reads": ["~/secrets"]}`.

If a requested operation needs native access (for example, Git signing, a credential helper, or a write to Git metadata outside the writable folder), Codex or macOS Claude Code can request a command exception. Ask shows the command, directory, reason and whether it can run without the sandbox; Auto review uses the provider's reviewer. Allow applies to the live request only; Deny or Stop does not grant it. An approved unsandboxed command can write outside the private copy or project, so those writes do not go through the review card. Use Git's own helpers and signing configuration; PeerSpec does not collect credentials.

Codex verifies its sandbox for Ask and Auto review with the shipped containment probe. If Codex reports an unclassified internal error while running that check, PeerSpec tries it once more in a new provider process with fresh disposable files. The agent turn starts only after the check passes. Windows requires Codex's elevated sandbox setup; Linux sandbox enforcement has not been verified. Full access uses the native unrestricted profile and does not require this probe. **Check protection** reads Codex’s settings without starting a turn. It shows the sandbox baseline, not the authority of a Full access run or of an approved exception. The probe checks denied reads, bounded writes and outbound network denial on disposable paths, and reuses the result until the relevant executable, settings, probe, policy or OS changes. Windows sandbox commands can still reach loopback. Codex uses each run’s own scratch folder for setup probes and diagnostics. PeerSpec checks the current permissions on every turn, even when it reuses the Codex process. Run details distinguish file tool protection from commands that can run without a sandbox, and record which integrations were enabled. Existing saved permissions still apply from the next turn; when entering or leaving Full access, or upgrading an older restricted Full access context, PeerSpec starts a new provider session with the discussion history. An old Full access Codex or Claude context needs a new turn before Compact now can use its replacement session.

Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- native_full_access approvals file_authority` (macOS: `./scripts/test-core.sh -p peer-spec-core --lib -- native_full_access approvals file_authority`); real window: `node scripts/e2e/run.mjs agent-approval access-chip settings`.

If Windows cannot enter the sandbox check’s working directory (error 267), PeerSpec retries the check from its disposable scratch folder. The same read, write and network restrictions must pass before the turn starts.

If the Windows sandbox refuses to read PeerSpec’s test repository or capture, the discussion offers **Open settings**. PeerSpec briefly rechecks those same files while Codex applies Windows read permissions. A failed protection check still stops the turn immediately. Check which Codex executable PeerSpec uses, review its elevated sandbox setup in Codex, and retry to run the check again. Verify with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib a_refused_fixture_read_requires_setup_and_can_be_rechecked`.

On Windows, a Codex provider process omits an inherited `CODEX_WINDOWS_REGISTERED_CORE` launch marker: PeerSpec starts its own provider process and does not have Codex desktop's registered app identity. Starting PeerSpec from a Codex desktop shell therefore uses the configured sandbox normally and still requires the complete protection check. Other environment variables and the configured permissions are preserved. Focused regression: `pwsh scripts/test-core.ps1 -p peer-spec-core an_independent_app_server_does_not_inherit_codex_desktop_registration`.

**Policy version 3** is the only one that runs. A discussion with a session bound under an older policy automatically starts a fresh context on its next turn and retains its posted history. A changed repository or permission boundary is checked before a session can resume (see [What agents are told](#what-agents-are-told)). Runs start in the workspace. Codex does not load the repository's `AGENTS.md` files from its read grant, so PeerSpec passes the ones from the repository root down to the specification's parent in the run's context (`peerspec_repository_instructions`): in full on a context's first turn, whenever they changed and after the provider reports a compaction, and as a short note that they are unchanged otherwise (the context's `delivered` record keeps what it has received; see [What agents are told](#what-agents-are-told)); the specification folder's own files are in the workspace copy. Sandboxed turns keep repository files read-only outside their writable roots unless a native exception is approved; exact specification captures still protect reviewed proposal acceptance. Codex continuity persists across Ask actions and provider processes. The instruction toggle remains removed.

Focused validation: `./scripts/test-core.sh -p peer-spec-core agent::policy agent::continuity providers::codex` (macOS) or `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::policy agent::continuity providers::codex probe` (Windows). The checks with the installed Codex run on test folders only: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored real_windows_probe_passes_on_fixtures` (the probe plan in Codex's sandbox) and `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored real_workspace_thread_writes_only_its_workspace` (a real thread that writes only its workspace; macOS: `./scripts/test-core.sh -p peer-spec-core -- --ignored real_workspace_thread_writes_only_its_workspace`, written, not run). Run the two ignored tests one at a time on a fresh machine.

## Instructions

Settings → Agent → **Instructions** holds text that is sent ahead of every message to your own agent (SPEC-035 D11): requests, `/ask` messages and steering messages. It stands in for the earlier prompt templates (**/ask messages**, **Messages to your agent**, **Steer**), the Prompts page and the refiner's editable instructions. The text is sent as the first paragraphs of the message, followed by a blank line and the message itself; blank instructions send the message unchanged. It is not shown in the transcript; the run's **Instructions sent** details show the prompt as it was sent, including these instructions. It is part of each message and not of the launch instructions, so it never invalidates the provider's prompt cache. A change applies from the next message: an admitted turn or a queued steering message keeps the text it was admitted with. Automatic fixes of validator problems send their own prompt without it. Project-specific instructions stay in `AGENTS.md` and `CLAUDE.md`.

The text is stored in `prompts.json` in the data directory as `{"instructions": "..."}`, at most 64 KiB (host commands `agent_instructions` and `save_agent_instructions`; the diagnostics bundle says only whether it is customised). **Migration.** The file used to hold `{"version": 1, "templates": {...}}`. When a store opens, a customised `request_edit` template, with `{{comment}}` removed, becomes the instructions; otherwise the instructions are empty. The file is then rewritten in the new form. A customised `ask` or `steer` template is not adopted, and the placeholders `{{repository_path}}` and `{{specification_path}}` are not substituted any more. A file that cannot be read is logged and left as it is; messages to the agent are then refused with the same error until it is fixed. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core agent::prompts` (read, save, limit, migration, prepending), `... steering_sends_the_instructions`, `... a_request_edit_turn_works_in_its_workspace` and `... direct_project_turns_edit_create_and_delete`.

## What agents are told

Every agent gets the same stable **instructions**. They state the environment as facts rather than steps: what the private copy of the specification is, how its differences become one proposed change that is reviewed (or applied by auto-accept), that everyone in the discussion sees the answer, what is denied, and the reply (see below). They do not fix answering versus changing: the agent decides from the message, and under `/ask`, or where the core offers no edits, only an answer is accepted. They name no path, so they are identical for every turn and cache as the start of the prompt. Each turn adds a short **turn context**: the paths (stated when new or changed), who wrote the message and to whom it was addressed, who is in the discussion and what changed in the copy since the agent's last turn. The repository's `AGENTS.md` files are included in full on a context's first turn, whenever they changed and after a compaction, and as a short note otherwise.

**Replies.** An agent answers in plain Markdown (SPEC-026 D1): no output schema, no JSON and no required closing question. A turn is never discarded because the reply missed a shape. In a specification discussion, a proposal is whatever changed in the private copy; its one-line reason is the answer's first line when that is a plain sentence, else the first paragraph shortened. A reply with no text fails with a typed error, and the files the agent changed still become a change card ("The agent changed files but its reply had no text.") that is never applied automatically; the next turn starts from them. Direct project writes are already on disk: an empty reply still fails the run, and filesystem discovery still finds created or deleted specifications independently. They do not become creation proposals. No turn sends an output schema. Both agents may ask one question when a decision blocks them (through the question form, see [Agent questions](#agent-questions)) and offer a follow-up as a suggested reply instead of asking "Make this change?" (see [Suggested replies](discussions.md#suggested-replies-desktop)). Asked for options or proposals to choose from, an agent may show 2 to 4 as cards with an options block instead of editing files, or link an HTML page of a larger set; the instructions suggest this in a few lines, so every provider can use it without a tool (see [Options in answers](discussions.md#options-in-answers-desktop), SPEC-034 D10). Files for scripts and temporary work go in the scratch folder and are never part of a proposal.

You cannot edit the instructions, and Settings shows no copy of them (SPEC-020 D12); the run's **Instructions sent** panel shows exactly what a run received (see [Instructions sent](discussions.md#instructions-sent)). The containment facts keep their meaning and the containment policy version stays 3. A PeerSpec update that rewords the instructions never refuses a context (SPEC-026 D4): both providers keep the text their session started with, and the next turn of a running discussion gives the new text once, as an application section "PeerSpec's instructions for this discussion are now: …" (Codex receives it as `turn/start` context, Claude Code in its user message). A security change (repository, permissions, policy version) can require a fresh agent context. PeerSpec replaces a refused context on the next discussion turn. After the first turn a turn carries only what changed (D7): the copy, specification and repository paths, web access, an inline discussion's selected passage, repository instructions and the review-comments note are stated on a context's first turn, when they change and after the provider reports a compaction.

PeerSpec sends the scratch and turn-context paths with every turn. Codex and Claude Code each use a separate folder for the discussion’s agent context. The scratch path stays the same across turns. Before each turn, PeerSpec refreshes the provider’s read-only copy of `turn-context.json` from that run’s capture.

Shared discussions deliver every message the agent may read and has not received, other people's agents' answers included and marked untrusted, but never its own answers (D8). A discussion longer than one turn holds (2,000 messages or 8 MiB of text) never refuses a turn: the turn sends the newest messages that fit with the request and says how many earlier ones the agent does not have. A side chat that forks the parent's session does not resend the repository instructions that session already holds. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::capture agent::instructions agent::providers`.

**Two agents.** While a discussion has a [second agent](discussions.md#a-second-agent), both are told so in a section `peerspec_companion` of the turn context, not in the shared instructions, and each only when it changes. Messages carry their author's name, so neither agent takes the other's for its own. What a run of the second agent is for, reading an answer or answering the person, is the last part of its message; its instructions and its tool list stay the same. A discussion without one is told nothing of this.

Replaying 42 recorded and written messages on real Codex raised the correct answer-or-change decisions from 22 to 40 and cut wrong edits from 21 to 0 ([replay evidence](../../.specs/SPEC-020-agent-conversation-model/evidence/instructions-replay.md)). Not validated: the token effect over several turns and its caching, the Claude Code provider, and macOS.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::continuity agent::instructions agent::capture providers::codex wire::`; from `desktop/`, `npx vitest run src/features/agent src/features/settings`.

## Attachments reach the agent

A message's attachments reach the agent with the turn it triggers. **Images** go to the model as images: Codex gets `localImage` input items after the text (the installed Codex must advertise them, else the turn is refused before anything is sent), Claude Code gets base64 image blocks before the text in its user message, and OpenCode gets ACP image blocks when its `initialize` result says `promptCapabilities.image` (OpenCode 2: `data:` URIs among the prompt's files when the model reports image input). **Other files** are listed with their name, type, size and path in the turn's `peerspec_attachments` context entry (untrusted), and the agent opens them with its own tools. PeerSpec copies the files into the run's `capture/attachments/` folder first (`<n>-<name>`), checking each against its digest; for Claude Code and Codex the copy also lives in the context's readable `claude-turn/context/attachments/<run id>/` or `codex-turn/context/attachments/<run id>/` folder. A model that cannot read images is shown to the composer so Send can be disabled: each model in the picker carries `image_input` (`Supported`, `Unsupported` or `Unknown`; Codex says so in `model/list`, every Claude Code model reads images, OpenCode says so once at start-up and `Unsupported` is also what ACP means by saying nothing), and the composer state repeats it for the selected model. Any other file is read through its path by every provider, so it needs no capability. The core still refuses a turn with an image for a model that cannot read it ("can't read images"), so no image is dropped silently. A message may consist of attachments only (a new discussion is then named after the first file); a message with neither text nor attachments is still refused.

Earlier images are never sent again. A fresh context (another provider or model, a new session) lists the earlier messages' attachments by name, type and path in the captured history (within 128 MiB of copies, newest first; older ones are listed without a path) so any agent can open them. Steered messages can carry attachments, including image-only input. The core verifies and copies files into a per-request folder before delivery, beneath Claude Code's existing readable context when using that provider. Images use the same encodings and capability checks as new turns; other files are described by name, type, size and path. Corrupt files or unsupported image input refuse delivery before transport. The posted message keeps its attachments; unconfirmed delivery is never automatically resent.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- capture::attachments providers::base64 providers::acp::tests providers::claude::tests::images_are composer::tests::the_composer_reports submission_tests::a_message_of_only codex::thread::input_tests`.

## Design requests reach the agent

A request from the selection dialog or the tray goes to your agent as an ordinary message plus two context entries (SPEC-024). **The design request** (untrusted, `peerspec_design_request`) holds the action (Polish for an empty field, else Describe), the viewport the design was shown at and each place: its number, the element's start tag as a source range with lines in the file, what the page showed there (box in CSS pixels, computed styles, accessible role and name) and the words you wrote for it, and the requests the design's frame blocked. The agent reads the file at the revision named, changes it in its workspace and the change arrives as an ordinary proposal. **The design guide** (application context, `peerspec_design_guide`) tells it how designs are built here: one self-contained `.html` file, colours, type and spacing as custom properties shared by a specification's screens, a clear hierarchy, readable contrast, realistic content and no generic template look, states from the address's fragment, no API calls, only the allowed hosts. Only a Variations request's guide describes the variation markup. The guide's rules and the request reach an agent context once, and again only when they change or after the provider compacts the context; each design turn adds its own instruction (what this action asks). The canvas format goes, once per context, only with requests that may change a canvas (Describe, Variations, Add states, a new screen and `/design`); Polish, Fill with realistic content, Check at other sizes and the component actions get the canvas map without it. An ordinary turn receives neither entry. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib --test cancellation -- design agent::capture`.

**`/design`** is PeerSpec's built-in chat command for screens and flows. It stays in your message and sends the design guide with HTML and JSON Canvas instructions, including a complete connected-flow example. The guide applies to ordinary replies and queued follow-ups as well as new discussions, and only to a turn that may edit: an answer-only turn (`/ask`, or a discussion that offers no edits) gets none. A `/design` message cannot steer a running turn ("/design needs a new turn to load its guide"); queue it instead. In a message that starts with `/design`, a later `/ask` is plain text. In a project chat the guide first asks for a new specification under a specification root and puts its designs there. No place request is sent when nothing is selected. The screens, assets and canvas arrive together as an ordinary proposal; see [Design screens and flows from chat](design.md#design-screens-and-flows-from-chat).

**Design pictures** (see [Pictures](design.md#pictures)) are saved with the request and listed for optional viewing. PeerSpec does not automatically include generated pictures as model image input, regardless of the provider or model's image support. The request's `given_as_image` field is false. Images you explicitly attach still use the provider's image input and refuse models without image support. The picture list goes with the turn that sends the request and is not repeated on later turns.

The agent can choose to retrieve a saved request image with `look_at_request_picture`, or render a screen of its working copy with `look_at_design` (see [The agent looks at its result](design.md#the-agent-looks-at-its-result)).

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design::requests agent::capture`; `node scripts/e2e/run.mjs design-request design-create`.

## PeerSpec's tools

In a specification discussion, Codex, Claude Code and OpenCode over ACP get PeerSpec's own MCP server, `peerspec` (SPEC-035 D7), beside the extensions' servers and also when MCP servers are off. It runs inside the app on `127.0.0.1` with a random port over streamable HTTP (`POST /mcp`, one JSON-RPC message per request, answered as JSON). It accepts only a request with the agent context's bearer token and without a browser origin other than a loopback one. Each agent context gets its own token, kept while the app runs, so a provider session keeps the same server settings, and changing Access, the model or the extensions restarts nothing the session boundary does not already restart. A call acts for the context's one running turn; between turns the tools answer with an error.

- Providers discover the tools through MCP. Each description explains what the tool returns and the scope it can access. The agent decides whether to call it.
- `look_at_design` renders the working copy. `look_at_request_picture` retrieves a saved image from the current design request. These design tools use the turn's existing design access.
- `contribute` is the only PeerSpec tool of a [second agent](discussions.md#a-second-agent): it keeps the message of a reading until the run has ended well. The main agent is never offered it. A turn in which the main agent answers the second one only reads, also in a discussion with Full access, and is refused every approval, question and app picture at once. It keeps the ordinary turn's launch and tool list, so the provider's cache stays useful. Claude Code: a hook that is registered while the discussion has a second agent refuses every tool but Read, Grep, Glob, WebSearch, WebFetch and PeerSpec's reading tools; a version of Claude Code that does not accept the hook, or cannot block when it fails, gets no such turn, and the person's own turns go on. Codex: the read-only sandbox, which Codex must confirm for the thread, and every tool of another MCP server needs an approval that PeerSpec refuses; Codex apps and plugins are left out of such a turn, because no approval can be required for theirs; the turn is refused when Codex does not report its MCP servers. The second agent itself gets no extensions, no user MCP servers, no plugins and, on Codex, no agents of its own. Codex adds PeerSpec's `mcp_servers` table to the person's configuration, so with MCP servers off, for this agent and for any other turn, PeerSpec starts Codex a second time with each server it reported switched off by name, and refuses the turn if one is still on.
- `look_at_view` retrieves a private snapshot attached to an extension viewer request. `set_reply_metadata` can suggest a chat title and useful next replies without putting them in the answer.
- `look_at_peer_spec` requests a picture of the visible main PeerSpec window's content, including its visible panes. It cannot capture other apps, the desktop or a hidden or minimised window. A capture requires a separate grant even in Full access. Approve in the chat or in **Agent work** when you are elsewhere. **Allow** approves one request; **Allow for this chat** also approves later app pictures in that chat. In the composer's **Access** menu, turn off **App screenshots allowed** to revoke it. An agent answering someone else's request cannot reuse or set that chat grant.
- When the provider reports a successful picture tool result, the settled activity shows the exact image sent to the agent. Select its thumbnail to open the full picture. PeerSpec keeps the tool image and its activity locally, outside shared messages. Saved design pictures keep their existing message sharing rules. A denied, failed or uncorrelated new result has no thumbnail.
- The OpenCode server (OpenCode 2) does not get PeerSpec tools yet. Viewing the returned image in the model also requires support for image tool results.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::tools agent::observations design::look`; after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs design-look app-view`.

## Structured context

The user input contains the rendered template and selected comment once. Required action rules, unseen discussion background and inline source evidence use Codex's separate `additionalContext` field; proposal captures remain the exact reviewed base. The installed provider must advertise this context contract before a turn starts. Permissions and runtime paths remain structured settings; no turn sends an output schema. This uses an experimental Codex protocol field; unsupported providers fail visibly instead of silently dropping grounding.

## Agent questions

Blocking and asynchronous agent questions appear as option dialogs with descriptions and optional free text. Multiple requests can remain visible; an asynchronous question does not pause the agent. Unanswered asynchronous questions remain available after the run ends and when you reopen the discussion, with any answers you already typed. **Send answers** automatically continues the agent with the originating turn’s intent and model after that turn has ended; during a live turn it steers that same turn. If continuation cannot be admitted, the form and saved answers remain available without posting a duplicate comment. If the provider finishes before it can receive admitted answers, definitely-unsent answers continue in one next turn after settlement. Uncertain delivery is not replayed. Stop and shutdown suppress automatic continuation; an unclaimed posted answer retains **Retry continuation**, which uses the same message and never reposts it. Submitted forms disappear after continuation admission. Posted asynchronous answers appear chronologically as compact stacked cards, with question and answer previews; click a card or use its keyboard disclosure to read both in full. Steering messages use the same bubbles, typography and attribution as regular messages. Ongoing work appears below submitted answers and steering. These distinctions use local retained receipts; shared messages without those receipts keep their ordinary text. RPC question forms disappear after provider resolution/timeout or a terminal run state; their answer drafts remain stored. Live async answers use confirmed turn steering. Compatible Codex updates are checked by protocol discovery and disposable permission tests, replacing the exact alpha-build hash gate.

Focused validation: `./scripts/test-core.sh -p peer-spec-core agent::questions:: --lib` and `./scripts/test-core.sh -p peer-spec-core steering_and_overlapping_async_dialogs_survive_terminal_before_ack --lib`; from `desktop/`: `npx vitest run src/features/agent/questionSession.test.ts src/features/agent/AgentRunArea.test.ts src/features/discussions/transcriptMarkup.test.ts src/features/discussions/useTranscriptWork.test.ts src/features/reader/workToggle.test.ts` and `npm run typecheck`.

Terminal-event ordering regression check: `./scripts/test-core.sh -p peer-spec-core async_answers_admitted_after_terminal_continue_once_without_steering --lib`. Capacity-retry answer regression: `./scripts/test-core.sh -p peer-spec-core async_answers_queued_during_capacity_retry_continue_without_replaying_delivered_answers --lib`.

## Question navigation

Agent question requests show one question at a time with Previous/Next arrows and a position count. Selecting an option or pressing Return in a nonempty custom answer advances; Previous retains answers for editing. Send answers remains explicit.

## Review unresolved comments

In a global discussion, choose **Agent** and ask “Look at all my unresolved comments and notes and refine the spec.” Codex receives lookup instructions and can read a fresh snapshot of that specification’s unresolved posted discussions, including historical inline anchors. Other discussion bodies are not injected into every prompt. Archived/deleted discussions, unposted drafts and discussions without a posted message (one whose only message was taken back to edit) are excluded; later replies/corrections belong to the next request. Agent proposes changes across existing supported files for **Accept**; Ask only answers. Accept does not archive discussions. The lookup is bounded to 100 discussions, 2,000 messages and 8 MiB; exceeding a limit reports an unavailable lookup rather than a partial review.

## Skill selection

Type **`$`** in any discussion composer to choose a skill of the selected model's provider. Each provider lists its own skills: Codex reports its catalog (metadata discovery; needs Codex and its Skills switch on); Claude Code's are the packages in `.claude/skills` of the specification's folder and every folder above it up to the repository root, and in `~/.claude/skills`; OpenCode's are those in `.opencode/skills`, `.claude/skills` and `.agents/skills` (same walk) and in `~/.config/opencode/skills`, `~/.claude/skills` and `~/.agents/skills`. Each package is a folder with a `SKILL.md` whose front matter names it (`name`, else the folder's name) and describes it (`description`). Claude Code's and OpenCode's skills are read directly, so neither needs Codex. Choosing a model of another provider lists that provider's skills the next time you type `$`. The catalog is discovered when the first `$` is typed and kept while the composer is open. A suggestion overlay floats outside the comment card, above the composer or below it when space requires, without changing the chat layout, filters as you type, lists project skills first with the project name, and labels personal origins. Arrow keys navigate, Enter/Tab selects, and Escape dismisses the menu. Compact selected names retain exact paths through draft saves, copy/paste and submission, including same-name skills.

A skill name typed without the list (`$grill-me`) is taken as that skill when you send a message to your agent and the provider lists a skill of exactly that name (a project skill first): the draft is saved with the selection, so the transcript shows it like a chosen one. A `$word` the provider does not list (`$HOME`) stays text; code, quotes and links are never read as names.

Ask and Agent activate selected skills: Codex through its structured input, Claude Code and OpenCode by receiving the captured SKILL.md instructions and package folder in the message (their own skill loading stays off); Comment only saves them. Send checks every selection against the provider's current catalog, so a skill chosen for one provider is refused after switching to another that does not list it. Changed, missing, disabled or inaccessible packages produce a diagnostic without substituting another skill. Discovery starts no model turn. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core skill` (macOS: `./scripts/test-core.sh -p peer-spec-core skill`); in `desktop/`, `npx vitest run src/features/composer`.

## Draft refinement

Discussion composers include a small **Refine** button for rewriting an unsent draft in place. Settings → Models → Default models chooses the refiner's model and reasoning (**Same as Discussions** by default); its instructions are built in and not editable (the earlier editable instructions were removed with the Prompts page, SPEC-035 D11). Refinement runs in a separate background turn (the core's `refine_prompt` operation), shows a spinner and a cancel while it runs, preserves the draft on errors or cancellation, and cancels if you type or send. **Undo refinement** remains available until the draft changes. Review and send the replacement yourself. The model preference is stored in `prompt-refinement.json` in the app data directory (version 3; version 1 and 2 files keep their model and lose their instructions when read).

The composer sends through the core's idempotent `submit_and_act` with a submission identity and, after an uncertain outcome, reads `submission_receipt` before sending again; whether Send is available comes from `composer_state`. See [Discussions in the desktop app](discussions.md#discussions-in-the-desktop-app).

## Diagram repair

Hovering or keyboard-focusing a failed Mermaid diagram in a specification document reveals a Fix diagram control in the upper-right corner. Configure its independent model and reasoning in Settings → Agent → Default models (Diagram repair). Clicking sends the rendering error and verified diagram location to Codex in an inline Agent discussion; any proposed source correction still requires review and acceptance. If no repair model is set, an alert asks you to choose one in Settings. A model that is set but unusable (no longer offered, or without the chosen reasoning effort) is not checked in advance: the request goes through the same admission as any other send, is refused with the reason shown in the diagram discussion, and keeps the discussion open.

Run `./scripts/test-core.sh -p peer-spec-core composer` for the core's send rules.

## Auto-accept and held changes

Ordinary local discussions already write their files directly and have no acceptance stage. Isolated editing workers and joined specifications still produce a copy result, which is applied after a successful turn when its captured authority permits it. Design Variations always wait for the person to keep one alternative. Historical captures retain their original approval authority. Conflicting copy results stay available for review; there is no automatic reconciliation turn.

Two kinds of change are held for review even then, so a person decides them: a change that **deletes or renames a file**, and a **large change** (at least a quarter of a document's lines, and at least ten lines, added or removed, or a comparison too large to tell). Design documents (`design.md` and files under `design/`) follow these same rules; changing one no longer causes a hold by itself. Conflicts still leave changes for review. The first held rule that applies is the reason. Auto-accept records the reason with the proposal when it holds one, in the `held_proposals` table, and the change card reads that record: only a change auto-accept actually held says "Held: …", never a change from a run that did not use auto-accept. Existing pending changes remain pending until a person decides them (schema 35 removed the retired design-document hold records). The large-change thresholds have not been tested against recent applied changes.

**Schema 33** adds `held_proposals` with one transactional upgrade from schema 32 that keeps existing data. Older builds cannot open the upgraded store. The composer's saved choices store the recipient (To) in place of the earlier mode; there is no migration, and a saved choice without a valid recipient is refused with an error instead of defaulting (SPEC-020 D13), which older builds cannot read either.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review::held storage conversations::preferences`; see also the change card scenarios in [Change cards](discussions.md#change-cards).

A design request's change is also decided on the design itself (Keep, Discard, Try again; an auto-accepted one shows the design bar's **Applied** chip, whose popover has Undo and Changes); these use the same accept, reject and undo as the change card. See [Results in place](design.md#results-in-place).

On macOS, validate the auto-accept policy with `./scripts/test-core.sh -p peer-spec-core --lib review::held` and `./scripts/test-core.sh -p peer-spec-core --lib agent::output::tests` (design edits, deletion holds, conflicts and retained held reasons).

## Agent workspace

Ordinary turns in a discussion on your own specification use its folder directly. A design Variations request, an explicit revision of an existing suggestion, an editing worker, or a turn on a joined specification uses a private workspace under the app data folder. When you select a suggestion to revise, PeerSpec checks its entries against the current specification and prepares the copy with those changes before the agent starts. If a target changed, the revision stops and identifies the file. The revised suggestion waits for your review. A project discussion normally uses its selected project directly. [Creation proposals](#creation-proposals-from-project-discussions-core-and-host) describes explicit revision of historical project proposals.

The following rules apply to private specification workspaces.

- **Before each turn** the copy is reset to the specification's current files with the entries of the discussion's pending suggestion applied, so the agent revises it. Files whose size, time and file identity did not change are not read again. Edits held by a decided (accepted, partly accepted or rejected) suggestion are reset. Edits no suggestion holds (for example a change set too large to publish) are discarded.
- **A stopped turn keeps its edits.** When you stop a turn that already changed files, the core compares the copy with its base as after a completed turn and publishes the result as a normal suggestion of the stopped turn ("The agent was stopped before it finished; these are the changes it had made."), which you accept or reject; it is never applied automatically, even with automatic approval on. The next turn continues on it. Core: `pwsh scripts/test-core.ps1 -p peer-spec-core a_stopped_turn_keeps a_decided_proposal`.
- **After the turn** the core compares the copy with the files it was made from, whatever the agent used: modified, added and deleted files, and a deleted and an added file with identical bytes are one rename. Entries must be valid specification paths of UTF-8 text without links, at most 2 MiB each; links, non-text and larger files, folders the core never collects, names it cannot use and a file replaced by a folder (or the reverse) are left out. A set above 2,000 changed files or 4 MiB gives an answer without a suggestion and says why. Incidental large files and a specification above 2,000 files or 200 MiB do not prevent starting an agent turn. Private workspaces hash and copy large files in bounded chunks; files above 20 MiB are available on disk but are not retained as review objects, and their changes are excluded from suggestions even if the replacement is small. Traversal remains bounded to 10,000 entries and 20 directory levels.
- **Acceptance** installs deletions, then changes, then additions through the same journalled steps, with the same conflict and recovery rules per file kind (see [Recovery blockers](#recovery-blockers)); an accepted deletion refreshes the specification's documents.
- **Cleanup.** The workspace is removed when its context closes (Start new agent context, Start fresh, discussion deletion). Storage maintenance removes the workspaces of contexts that are no longer current and, beyond 2 GiB or 20 idle copies, the oldest idle ones; one with a running turn or changes not yet decided is kept. Settings → Storage shows **Agent workspaces**.
- **Staging.** Acceptance stages files inside each specification's `.peer-spec/<operation ID>/` directory. After the source result commits, verified redundant copies and the empty operation directory are removed automatically; interrupted cleanup retries on restart or source recovery. Source history stays in the app's object store. Changed files, unknown contents and unresolved recovery are retained with diagnostics. `.peer-spec` is excluded from document discovery and source captures.

Specification files are not automatically inserted into model context. The agent receives the
working-folder path and reads the files it needs with its tools. Source manifests and undo
snapshots are local audit/recovery records, separate from the prompt. Explicitly selected
passages, references, attachments and repository instructions still provide their requested
context. Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib
agent::workspace::tests`, `pwsh scripts/test-core.ps1 -p peer-spec-core --lib
a_request_edit_turn_works_in_its_workspace` and `pwsh scripts/test-core.ps1 -p peer-spec-core
--lib agent::in_place::tests`.
- **Diffs.** Proposal diffs support documents up to the 2 MiB UTF-8 limit, including files over 2,000 lines, in inline suggestions and full review. Matching has a 250 ms budget; difficult comparisons may show broader replacement blocks while retaining every source byte. Exact Before/After views remain available.
- **Schema.** SPEC-016 raises the schema to 28 with one transactional upgrade from 27; retained proposals keep their replacements and digests. Older builds cannot open upgraded state.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::workspace review::source_changes review::preview review::recovery_tests` (macOS, which also runs the atomic-exchange rows: `./scripts/test-core.sh -p peer-spec-core review::recovery_tests review::source_changes review::preview workspace`). See the [SPEC-016 evidence](../../.specs/SPEC-016-agent-workspace/evidence/README.md) for what ran and what did not.

## Changed targets during review

Suggestions validate only their affected documents. Changes to other files do not warn or block acceptance. When an affected file changes, review recalculates non-conflicting line edits against its current bytes and shows a warning with the updated diff. Accept binds that exact preview; another target change requires refreshed review. Overlapping or ambiguous passages remain blocked. Original proposal evidence and journalled application bytes remain separate for recovery.

**Your own changes are not proposals.** A direct edit to a design (see [Direct edits](design.md#direct-edits)), its Undo, Redo and a restore from Version history are written to the file at once, without a change card or review, and kept in local history on this device. They do not pause or reorder the agent's queue. When an agent suggestion is pending for a file you then changed, its target has changed like any other: review recalculates it against the file's current bytes and shows the refreshed preview, and **Keep** (accept) binds that preview. A suggestion whose passages overlap your change stays blocked. An accepted agent change is also recorded in local history, so Version history lists both.

## Suggestion history

Suggestions appear after the message that proposed them. Posting another message does not reject anything (SPEC-016): outstanding suggestions collapse into expandable history but stay pending, so Accept and Reject remain available. The agent's next turn starts from the pending suggestion's files in its workspace and its suggestion replaces the pending one as a revision; the earlier one stays in history. In the ordered modes (**Separate sessions, edits in order** and **One session**), a follow-up whose earlier request is waiting for review is a revision job: it runs next, and when it publishes it marks the waiting request **Replaced by a newer request**; requests that required the earlier one then wait for the revision. If the revision publishes nothing, the earlier suggestion stays pending. A suggestion that started from changes of one rejected meanwhile says it may still contain them. Rejecting is always an explicit action. Accepted suggestions also collapse. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations::post agent::scheduling agent::workspace`.

## Automatic proposal refresh and block review

Completed proposing runs automatically refresh inline diffs and review controls, including unopened conversations. Accept beside a changed block applies only that block; Accept all applies all remaining changes in that proposal across its files. Reject preserves already accepted blocks, and Archive changes only discussion status. These actions share current previews across chat, reader and full review, with visible application errors.

## Editing modes

Each specification has an agent mode: **Parallel** (the default), **Sequential** or **Single worker** (the desktop app names them Separate sessions, Separate sessions with edits in order, and One session). In Parallel the discussions' agents edit the specification at the same time (see In-place edits and Undo). A mode change takes effect immediately when idle, or after existing queued work, active sessions and review finish. The first editing request in a new chat waits during the transition; updates to already queued chats and personal Ask remain available. PeerSpec allows ten active provider turns across the app. A specification submission that would start a turn at capacity posts once and waits in the specification's queue, including a Design request or an Ask. It starts when a slot and its queue are available. Project-page chats use direct admission. Sequential and Single worker capture fresh source and the latest bounded originating-chat context at dispatch, including comments and Ask replies. In Single worker the worker receives the explicitly submitted request and its originating-chat context while keeping its provider context separate from the personal session. Posting a Comment starts no provider.

Deleting a discussion that held the last outstanding review lets the selected mode take effect. To check this behavior, run `pwsh scripts/test-core.ps1 -p peer-spec-core --lib scheduling_one_session_activates`.

Focused capacity check: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- a_specification_ask_queues_at_ten_active_turns`.

## Activity history and queue control

Activity shows the selected request's retained changes alongside submitted instructions, dates and times, original chats, questions, source outcomes and review decisions, newest first; queue position stays explicit and independent of chronological history. Waiting requests can be revised or removed; revision retains the original input. Review and partial acceptance hold subsequent requests. Failed work pauses the queue and identifies the request needing attention (rejected, removed and stopped work does not; see [Blocked queues](#blocked-queues)); **Skip and resume** does not satisfy a declared prerequisite. Restored queues require **Resume**. Admission is limited to 100 unsettled requests and 8 MiB of retained input per specification. Waiting requests consume no provider slots.

## Next context commands

Fresh/Compact context commands apply to the next explicit worker submission and do not launch work themselves. Conflict handling and the Activity **Options** were removed (SPEC-035 D6): an automatic change whose file was edited since is always left for review.

## Blocked queues

If a queued request blocks later work, Activity identifies the blocking status and offers **Show request**. **Skip request** marks only the first blocking failed or unanswered request as skipped and keeps the queue paused; its posted messages and original run history stay. After the last blocker is skipped, the pause becomes a voluntary pause and **Resume** starts waiting work. **Skip and resume** marks the listed blockers as skipped and resumes other queued work. Old parallel-session failures remain in history and do not trigger this queue warning. The core decides the blocker: a request that needs attention, needs recovery, or needs resubmission each blocks the queue with its own explanation, and **Skip and resume** is offered only for requests that need attention.

Only a failure, a request that needs your answer or a source recovery pauses the queue (since 2026-10-06, SPEC-008 D41). Rejecting a result is a regular end, like applying it: the request ends as Rejected without Retry, the queue continues, and the agent learns of the rejection from the discussion's proposal history in its next turn (since 2026-11-02). Removing a waiting request skips it ("Removed before it started"), and stopping a running one (Stop, or Quit) ends it as stopped; neither pauses, and the next request starts. A new message you send to your agent continues a queue that a failure, a restart or a dispatch that could not start paused, or that waits on that discussion's own unanswered question: those requests are skipped as **Skip and resume** skips them, and their messages stay in the discussion for the new turn. A pause you chose, a recovery, a resubmission and another discussion's question keep it paused (since 2026-11-02). A failed, stopped or unanswered request can be retried (`retry_editing_job`): the same instruction runs again at the same place, and the queue resumes when nothing else holds it and you did not pause it. A request whose required result can no longer arrive (its prerequisite was removed, skipped or ended without a result) fails with that reason when it reaches the head, so Retry (without the prerequisite) or Skip and resume is offered instead of a silent hold. An unavailable specification, a closed project or a source change in progress makes the next request wait rather than pause; a waiting request whose discussion was deleted is withdrawn. The pause carries a typed reason (paused by you, after a restart, the queue could not be restored, a request failed, a request needs an answer, recovery, resubmission, or a dispatch failure with its diagnostic), and a restart or quit keeps an earlier reason. Resuming a queue also clears "The editing queue could not be restored".
**Retry** is available in the request details and the originating composer's receipt. Stopped requests
remain in history as **Stopped**; removed requests remain **Skipped**. The Activity toolbar shows
an attention indicator for the core's `needsAttention`, including a restart pause. **Compact before
next request** is disabled with an explanation when no worker provider is configured or the provider
cannot compact; fresh context remains available.

Run `./scripts/test-core.sh -p peer-spec-core agent::scheduling` (Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::scheduling`) for these rules.

## Quit warning

Quit and Restart ask the core what is in flight before they do anything. When Codex turns or editing jobs are running or queued, or a Git operation, a source change, a message being sent, a prompt refinement or an unsaved draft exists, a warning lists each kind of work. **Keep working** changes nothing. **Stop sessions and quit** (or **Quit anyway** when no Codex session is involved) stops the running turns, saves drafts, pauses queues instead of cancelling them, waits a few seconds for the stopped turns to settle, closes the data folder so a relaunch can open it at once, and then quits. Paused queues stay paused after the next launch until you press **Resume** in Activity. Stopping a session returns at once; its final state arrives as a normal run update.

## Blocked decisions

When a suggestion cannot be decided, its disabled Accept, Accept all, Reject and Refresh controls explain why in their tooltips: it was already accepted or rejected, a source change for it is still being applied, a source change needs recovery first, or no current preview exists (refresh the suggestion). The core decides what the displayed evidence permits and still revalidates every decision, so a stale control is refused rather than applied. Accepted and rejected suggestions are collapsed history; they are opened and read only when you expand them, and the reader places only outstanding suggestions. Run `./scripts/test-core.sh -p peer-spec-core presentation` for the rules.

## Sending from the composer

Send posts the draft and acts on it in one core command, so a message is never posted without its action. Retrying a send reuses the same identity, and the core returns the original receipt instead of posting twice. If the outcome of a send is unknown, PeerSpec asks the core whether it recorded the message before offering another send; "nothing was posted" keeps your draft and lets you send again. If the draft changed elsewhere, the current text is sent once under a new identity. The receipt decides what you see:

- **Ask** or **Agent** in Parallel sessions starts a Codex turn.
- **Agent** in Sequential sessions or Single worker shows **Queued · Queue position N**; a later send for the same chat replaces its waiting request at the same position.
- With a running turn selected, the message steers it and the composer shows the delivery state. When that turn has ended, the message is not posted, your draft is kept and the reason is shown; steering never starts another turn.
- While a mode change is pending, a first editing request is refused and the draft is kept; Ask stays available.

A new chat shows the same notices before its first post. The core answers for the unposted chat from its draft, so the **Submit work** label, the queue help ("Queue this chat for the specification's worker") and the pending-mode and provider notices appear as soon as the composer opens, not after the first message. Models discovered in Settings count: when the provider is usable but no model list is known yet, the composer does not hold Send back and the model is checked when you send. Reading the answer never starts Codex.

The model and effort are the chat's own choice; the core adds the Settings defaults and, for Single worker jobs, the specification's worker override when it dispatches the job, so an unavailable worker model fails that job rather than disabling Send. The composer's **Continue conversation** button, which asks Codex about an already posted comment, still sends that comment's own action. Run `./scripts/test-core.sh -p peer-spec-core composer` for the core's rules, including a new chat's answer and Settings-only discovery.

## Agent runs in the desktop app

The desktop app (`desktop/`, [Discussions in the desktop app](discussions.md#discussions-in-the-desktop-app)) shows the agent's work in the composer of every presentation (the Discussions panel, the floating composer at a target and the detached window); everything shown is the core's, delivered by `RunChanged` and `SteeringChanged` notices, never polled.

- **Run line.** The composer keeps actionable active states such as preparing, waiting for answers and applying changes, plus retained interrupted partial text (a stopped turn keeps its partial text in its transcript line). Running work and completed answers belong to the transcript. Failed turns keep their reason and actions in the transcript's failed work line. Completed turns add no result caption or info button above the composer.
- **Questions.** A turn that asks shows the question form: **The agent is waiting for your answer**, **Answer when ready · agent is continuing** or **Answer requested**, one question at a time with "n of m" in its header, the provider's options as numbered rows (keys 1 to 9 choose), **Something else…** as the next numbered row when the question takes free text, which opens the answer field, and **Previous** on the left with **Next** on the right once the question is answered (Enter in a nonempty answer also advances, never during IME composition). Answers are saved after a 150 ms pause through the core and kept through navigation; **Retry save** appears after a failed save. **Send answers** (or **Post answers**, when the turn ended and an asynchronous question's answers become a comment) sends exactly the saved revision, **Stop** stops the turn, and the caption says where the answers stand (queued, delivered, delivery uncertain, posted).
- **Stop and steering.** While the discussion's turn runs (its own run, or One session's worker running the request it queued, also after **Resume**) and nothing is written or attached, the round send button is **Stop** (a square, tooltip "Stop" with Esc); as soon as there is something to send it is Send again, so stopping and sending both stay one button away. There is no separate Stop or Steer button beside the composer. Enter (Return on macOS) and Send steer the running turn by default. Ctrl+Enter (⌘Return), or holding Ctrl/Command while clicking Send, keeps the message for the next turn. Where steering is unavailable (the provider session takes no messages or a stop is under way), sending queues instead. The empty field’s placeholder names both shortcuts while the draft can steer. It disappears as soon as you type, adds no extra row, and is never inserted by Tab or submitted. Shift+Enter still adds a line. Once Stop is pressed, or the core has a stop pending, Stop shows "Stopping…" disabled and steering is unavailable. Stopping is a regular ending and shows as one neutral line in the transcript ("Stopped after 41s", or "Stopped" under a second), never as an error, with the partial answer the agent had written muted below it and any files it had changed as a suggestion. A stopped request offers no Retry above the composer: continuing (Enter) is the way on. When the turn ends while a steer or Send now was being prepared, the message is judged again against the discussion as it is then (a new turn, or the next one) instead of being refused. A steer the turn cannot take yet (stopping, ending, not ready) shows a short information notice and keeps the draft. Its row reads **Sending** until the agent confirms it; a delivery that was not confirmed is held and never sent again automatically. A refused Stop shows the core's reason.
- **Continue conversation.** With To on Your agent and an empty draft, **Continue conversation** (a play button) replaces Send: it asks your agent to respond to what was written since its last turn without posting another message, under its own run identity. Nothing is retained in the interface: while the core admits it the play button is busy, and a refusal (for example while the discussion's turn or a compaction still runs) is shown above the composer and can be dismissed; refusals read "Not possible now: …". The core's state says whether a turn runs.
- **Instructions sent.** Each own-agent message has a hover-only control beside Copy that opens its exact recorded input and explains what is sent on session setup, on every turn and when changed (see [Instructions sent](discussions.md#instructions-sent)).
- **Refusals.** A turn the core refuses is shown with its text and never retried around: Codex not set up, an untrusted project, or the property of the containment policy that failed its probe. On Windows, sandboxed Codex turns require its elevated sandbox (see Agent file access).
- **Agent status (SPEC-014 T3, SPEC-015).** One title-bar button replaces the bell and Activity button. It is a quiet glyph when idle and otherwise reads "N need you · N working" (shortened to the counts in a narrow window). Its popover, **Agent work** (all projects, **Ctrl+Shift+A**), lists **Needs you · N** (questions and changes to review together, plus Failed and Paused), **Working · N** (Stop for active runs), and **Replies** (unread agent replies; the prototype's Done today needs a completion time the core does not report yet), each only when it has rows, using Home's row component and wording. Selecting a row opens the discussion where it lives: a project discussion on its project page, a specification discussion selected in the Discussions panel, or an anchored discussion at its passage. Replies only refresh state; they never open anything or steal focus. Reduce Motion uses a static glyph.

Not in the desktop app yet: refining a suggestion, and the Start new agent context entry and the newer-protection notice. Validate with `npm test` in `desktop/` (`runPresentation.test.ts`, `questionSession.test.ts`, `agentStatusModel.test.ts`, `AgentStatus.test.ts`, `composerAdvice.test.ts`, `entityCache.test.ts`), `cargo test -p peer-spec-desktop` (the command list, capabilities and generated bindings) and `cargo test -p peer-spec-core --lib wire`; none of it has been checked on screen.

## Agent runs in project discussions

A discussion owned by a project (SPEC-014, no specification yet) takes agent turns. The desktop app starts one from Home's start composer or a project's page (SPEC-014 T5).

- **Working directory and authority.** The run starts in the selected registered project. Agent mode changes files directly within that folder: create, edit, rename and delete project files, subfolders and specifications. A project nested inside a Git repository does not gain write access to its parent or siblings. Skills create ordinary files under the configured specification roots; normal discovery uses each folder's name, and the discussion stays with the project. Existing manual specification names remain unchanged. Keep PeerSpec's data directory outside the project; otherwise the turn is refused before provider dispatch.
- **Trust.** An untrusted project refuses the turn with "Trust project" guidance before anything is posted and before any provider starts; skill discovery for it is refused the same way. A removed project refuses new turns until it is added again.
- **Capture.** The capture freezes the discussion, selected project path and identity, write authority and specification roots; it copies no source. Direct project changes use the filesystem and normal discovery rather than proposal acceptance or an editing queue. Source review for an already running specification agent remains unchanged: its private-copy proposal survives a project edit or deletion, and acceptance checks the current source and folder identity.
- **Turn lifecycle.** Questions, Stop, Steer, follow-ups, provider titles and restart recovery work as in a specification discussion.
- **Repository instructions.** Each direct project turn captures the repository’s and selected project’s ancestor `AGENTS.md`/`CLAUDE.md` files through the existing bounded, descriptor-checked reader. Changed text is delivered once through the existing instruction digest; this does not grant the provider writes or additional directories outside the selected project. This is the agent's only copy: Codex's own loading of the same `AGENTS.md` files is off for these turns (its user-level `AGENTS.md` stays), and Claude Code and OpenCode run with theirs off already. Real check without a model turn: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored real_project_thread_loads_no_repository_instructions`.
- **Skills.** Discovery runs at the repository root, so the provider lists that repository's skills (labelled with the project's name) and the personal ones; a `$` mention is validated and pinned at send as usual.
- **Citations.** A cited path is repository-relative (an absolute path inside the repository also works); a file inside a registered specification of the same project opens in that specification. Paths outside the repository, excluded directories and symbolic links are refused; bare filenames are not searched in a specification.
- **Agent mode and Ask.** Agent turns make the requested project changes directly; no Create specification review is required. `/ask` retains the existing answer-only instruction, with no requested file changes; it is not a separate read-only sandbox. A worker request is still refused. The project composer sends to your agent. Provider command settings still apply: Claude Code needs commands enabled to rename or delete folders. OpenCode commands and Claude Code on Windows retain their existing unsandboxed-command limits.
- **Inbox and Agent Status.** A project run's question, failure, work and unread reply place its discussion in the same groups as a specification discussion's, announced by a group notice that names the project and no specification (SPEC-014 T4c).

A context opened under the previous creation-only boundary is refused on its next turn; the run explains the boundary change, and the next message starts a fresh context rather than silently expanding the old session's authority.

Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::project_run_tests agent::repository` and `pwsh scripts/test-core.ps1 -p peer-spec-core --test project_trust --test references` (macOS: `./scripts/test-core.sh -p peer-spec-core project_run_tests`). Real-window direct project creation/deletion and folder naming: `node scripts/e2e/run.mjs project-direct-edits` on Windows after a debug build. The fake-provider scenario checks integration and filesystem effects, not real-provider containment.

## Follow-ups: send after this turn

Each confirmed steering message separates earlier agent activity from later activity in the same run. Commentary and command groups keep their observed order while the run is active, after completion and when reopening the discussion. The current work status and streamed answer appear below the latest steer, followed by the posted answer when the run finishes. A command that spans a steer stays where it began.

Focused steering validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- steering follow_ups capture::attachments steer`; from `desktop/`, `npx vitest run src/features/composer src/features/discussions/transcriptMarkup.test.ts src/features/discussions/useTranscriptWork.test.ts`; rebuilt Windows app: `node scripts/e2e/run.mjs default-steering composer-attachments-send steer-now stop-turn`.

While the agent works on a discussion's turn you can keep writing (SPEC-008 D42, `desktop/DESIGN.md` 61). In the desktop app **Enter** and **Send** steer the running turn by default; **Ctrl+Enter** (⌘Return), or Ctrl/Command-clicking Send, queues for the next turn. When steering is unavailable, sending queues instead. Follow-ups belong to the discussion, not to the window: the core keeps them in order across navigation and windows. The discussion's turn is its own run, and in One session also the worker's run of a request it queued (SPEC-016 D22): a message written while the worker edits for this discussion follows that run instead of queueing another request.

- **One row per message.** Every message waits as a follow-up of its own and is posted as its own message and turn; follow-ups never merge, so each pending row shows exactly what will be posted. A discussion keeps at most 20 follow-ups of at most 64 KiB each. With no turn running and nothing waiting, Enter sends as usual.
- **Delivery.** When the turn completes, the first waiting follow-up is posted as your message and acted on as its mode says (Ask starts a turn; Agent follows the specification's agent mode and may wait in its queue); the others wait for that turn. A turn that failed for a passing reason or without answering (`Transient`, `NoOutput`) delivers the first waiting follow-up as well (it continues the discussion in place of a retry), once per chain of failures: when that follow-up's turn fails too, or automatic retries end in a failure, the remaining follow-ups are held, so a provider that stays down or rate-limited never turns every queued message into a failing turn. Any other failure (the provider is not set up, the agent context refused the turn, or an unrecognised error) holds them, since the next turn would likely fail the same way. When the turn is stopped, fails that way or is interrupted, ends with a question for you, or PeerSpec restarts, waiting follow-ups are held with a **Not sent** badge (the reason is its tooltip) and are never sent automatically; a delivery the core refuses (for example all agent slots busy, an untrusted project or a pending mode change) is held with the refusal.
- **Actions.** Each follow-up is a row above the composer with **Edit** (takes it back into the composer, after what you typed), **Steer** (on every row, waiting or held, while the turn runs; unavailable with the reason as its tooltip while a stop is under way) or **Send now** (when no turn runs), and **Remove**. **Up** in the empty composer edits the newest one; **Esc** in the empty composer stops the turn.
- **Steer** (SPEC-016 DD-13a, every provider). It hands that row to the running turn, which takes it at its next step without being interrupted. The row shows **Sending** and cannot be edited, removed or sent again; the message is posted (with the row's identity, at that point of the discussion) only when the agent confirms it took it: Codex's acknowledgement of `turn/steer`, or Claude Code's `started` event for the message. A message Claude Code had not started when the agent began its final answer is cancelled, and a confirmed cancel returns the row to the list, where it starts the next turn as any waiting row does. Once the message was written to the provider the row reads **Sent, waiting for the agent** until it is confirmed; OpenCode confirms a steer only when its loop ends, so that can take the rest of the turn. A delivery that was never confirmed (an unanswered or refused cancel, a start after the turn ended, a stop while sending) holds the row as **Not sent**, with the reason on hover; it is never sent again automatically. A Claude Code session that reports no message lifecycle events takes no messages: Steer is disabled with the core's reason as its tooltip and the row waits for the next turn.
- **Steer while the turn starts.** A message steered while the provider session is being prepared is kept as **Sending** and handed to the turn as soon as its provider session is ready; a session that takes no messages returns it to the list, where it waits for the next turn.
- **Steer while an approval waits.** OpenCode takes another prompt while an approval card waits for you, so Steer stays available then and the message is delivered while the approval still waits. Codex and Claude Code turns keep refusing messages until the approval is answered ("The agent's turn is not taking messages now"), as does any turn waiting for answers to the agent's own questions.

A queued send keeps skill validation, the saved draft revision and the frozen submission identity; after an uncertain acknowledgement, Send checks the same request again. Core delivery checks use `./scripts/test-core.sh -p peer-spec-core follow_ups` (Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- follow_ups steering providers::claude`). In `desktop/`, use `npx vitest run src/features/composer`. On the real window: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs steer-now` and `stop-turn` (fake Codex and fake Claude Code; captures at 1200×800 in light and dark).

## Asks beside a running turn

An ask (`/ask`, **Answer only**, or the **Ask** mode) never waits for the discussion's work turn. While that turn is cooking, stopping or queued, in every editing mode, an ask runs at once in its own short-lived agent session beside it.

- **Isolation.** The ask gets the discussion as PeerSpec records it, the same for every provider (no provider-native fork). It does not continue the discussion's agent context: its fence, its agent workspace and its proposals are untouched, and the ask is read-only (no workspace, so it writes only to its scratch folder). Its session ends with the run. The discussion's next turn later receives the ask and its answer like any other messages.
- **Capacity.** An ask running beside a discussion's turn holds its own slot and counts toward the ten active turns. A new specification Ask submitted at capacity waits for dispatch.
- **One at a time.** A discussion answers one ask at a time. An ask written while another is answered waits as a follow-up (**Queued · Ask**) and runs as soon as that ask ends, even while the work turn still cooks; a follow-up for the turn keeps waiting for the turn.
- **In the composer.** The ask being answered is the first row above the composer, **Answering**, with **Stop** for the ask alone. The question and the answer appear in the transcript ordered by time, like other answers.
- **Queued messages.** A follow-up waiting for the turn (or held after a stop) has an **Ask** action: it leaves the queue and runs as an ask at once (or waits for the ask being answered). An ask row's **Ask now** does the same. A new message in Ask mode during a turn runs as an ask immediately, with Enter or Ctrl+Enter.
- **Composer modes.** A message to your agent either may make changes or asks for an answer only; nothing sits under the field for it. The To chip adds **answer only** after the agent's name while that is the mode. The mode is the text: a message holding `/ask` as a word of its own is answer only, and `/ask` stays in the posted message like other commands. Choosing **Answer only** in the To menu, or pressing **Shift+Tab** in the message field, adds `/ask ` at the start or removes every `/ask`; deleting the word ends answer only. Outside the message field, and where the mode cannot switch (Chat, a discussion that offers answers only, while sending), Shift+Tab moves the focus back as usual. Nothing else in the composer uses Shift+Tab.

Not covered: presence activity and the context meter follow the discussion's turn only, so an ask beside it shows no working state there. Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- asks:: follow_ups steering storage::tests::schema_39` (macOS: `./scripts/test-core.sh -p peer-spec-core asks`), `npx vitest run src/features/composer` in `desktop/`, and on the real window `node scripts/e2e/run.mjs ask-beside-turn ask-queued-follow-up composer-mode-toggle` after `pwsh scripts/run-desktop.ps1 -BuildOnly`.

## Editing coordination in the desktop app

After an interrupted application step, restart releases the abandoned run and dispatcher leases, pauses the queue, and marks the interrupted ordered request as **Recovery required**. It retains its captured input and leaves subsequent requests queued; it does not replay the interrupted edit. Focused core check: `./scripts/test-core.sh -p peer-spec-core scn_251` (on Windows, use the MSVC and reviewed SQLite core-test wrapper).

The desktop app shows a specification's agent mode and request queue in Activity and beside each composer; every eligibility value (which request may be revised, retried or removed, why the queue is paused, whether it needs attention) is a field the core returns, and the view follows `EditingChanged` and `RecoveryChanged` notices (and the runs of its requests) without polling. Since 2026-10-06 (SPEC-008 D41, `desktop/DESIGN.md` 60) the desktop queue works like Claude Code's queued messages.

- **Agent mode.** Chosen in the Discussions panel's ⋯ menu, the only place that offers it: **Separate sessions** (each discussion's agent edits independently and at the same time; the default), **Separate sessions, edits in order** (edit requests wait in a queue and run in order, each after the previous result is reviewed) or **One session** (see Durable agent status below). Ask always runs at once in the two separate-session modes.
- **Pending requests.** A discussion's waiting requests appear right above its composer as compact items ("Queued · n") that run on their own when the queue reaches them. **Edit** takes a request back: in one step it leaves the queue, its message leaves the discussion, and its text and attachments go into the composer (after anything already typed), so sending again posts it once (`take_back_queued_edit`). Edit is unavailable, with the reason as its tooltip, for a message others may already have (a discussion visible to everyone of a shared or joined specification), one the agent answered or another run uses. **Remove** takes a request out of the queue and keeps its comment in the discussion. Neither pauses anything. A request's state is not repeated above the composer as text ("Waiting for review", "Stopped" and the like): the transcript, change cards and questions show it. Only **Retry** appears there, when the core allows it. While the agent waits for an answer or an approval, the transcript's work line reads "Waiting for you" without a clock and the question or approval card says what it waits for (no separate status line above it); a starting turn names the provider being prepared when known, and reads "Cooking…" once it runs, and an ended turn adds nothing. Edit history opens from **Agent work** in the toolbar, not from the composer. A waiting request's position is also a small badge on its row in the discussion list and on its tab on a block. Focused checks: `pwsh scripts/test-core.ps1 -p peer-spec-core take_back`; from `desktop/`: `npx vitest run src/features/editing src/features/agent/AgentRunArea.test.ts`.
- **Paused queue.** A failure, a question, a recovery, a restart or your Pause pauses the queue; a rejected result does not, and a new message to your agent continues a queue that only a failure, a restart or its own discussion's question paused. The indicator stays in Activity and above every composer the pause affects, with the reason ("Queue paused: a request failed", "Queue paused after restart", …), how to continue, **Show request**, **Retry** (the failed request runs again; the queue resumes), **Skip request** (skip one settled blocker while keeping the queue paused), and **Skip and resume** (skip the blockers and continue); a pause without skippable blockers offers **Resume**. Agent Status counts discussions held by the queue in Needs you; a voluntary Pause without a blocking request is shown in the specification footer. Stop on a running request does not pause the queue.
  When a paused queue resumes, an open discussion with waiting or active work scrolls to its newest work and follows the streamed activity, even if you had scrolled up. Resuming another discussion's work leaves your reading position alone. Focused checks: from `desktop/`, `npx vitest run src/features/discussions/useResumedWork.test.ts`; after building, `node scripts/e2e/run.mjs resumed-agent`.
- **Edit history.** The shown specification's Agent work footer and the Discussions panel's ⋯ menu offer **Edit history…**; the footer also has **Pause** / **Resume**. Edit history opens the existing queue and history in a 720 by 520 dialog, with Options, paused reasons, job instructions, streamed output, retained changes, questions, Retry, revision, Stop, Remove and Go to chat. A running request in Agent work's **Working** list offers it as an icon on hover or focus, opened on that request, and Ctrl+Shift+N opens the same dialog (Ctrl+Shift+A opens Agent work). Close or Escape dismisses it. On Home there is no specification footer.

- **Options.** **Options** opens Activity settings for the specification: conflict handling. Changes are a draft until **Save**; **Cancel** discards them and **Use app default** removes the override.
- **Settings.** Settings › Agent › Edits holds only the app defaults (auto-accept, conflict handling and the default mode for new specifications); the shown specification's own mode is in the Discussions panel's ⋯ menu.

Activity and edit history can read older agent admissions whose captured messages do not record a person's identity. Those identities stay unrecorded; reading never rewrites the admission or its digest. Validate with `./scripts/test-core.sh -p peer-spec-core --lib scheduling_activity_reads_admissions_without_captured_authors_without_rewriting_them` and `./scripts/test-core.sh -p peer-spec-core --lib legacy_message_authorship_stays_unrecorded`.

Not offered in the desktop app (the core keeps them): choosing a prerequisite, the Single worker settings, and sending a live update to a running request. Validate with `npm test` in `desktop/` (`editingModel.test.ts`, `editingStore.test.ts`, `PendingRequests.test.ts`, `composerSession.test.ts`) and `cargo test -p peer-spec-desktop` (the command list, capabilities and generated bindings); none of it has been checked on screen.

## Reviewing suggestions in the desktop app

A discussion's suggestions appear under its transcript, above the composer, in every presentation (the Discussions panel, the floating composer and the detached window), oldest first, as change cards (see [Change cards](discussions.md#change-cards): a row for each changed file with "+n −m" that opens the review on that file, applied cards folding once the chat has moved on, held changes with their reason); **More suggestions** loads the rest of a long history. A rejected suggestion is a one-line record with **Review exact source**. Detached discussion windows retain exact-source review; they have no cross-window document navigation. A diagnostic or failed decision stays visible. Archiving a discussion remains separate from deciding its source changes.

The document shows nothing of a pending change until a review starts (SPEC-020 D8). **Review** on a card (or a click on a file's row) opens the review page; its **In document** button opens the first changed file at the change and starts the review. While it lasts, outstanding suggestions from the specification's Review-attention discussions appear at the blocks the core placed them on. Placement must name the exact shown document revision; outdated or unplaceable passages offer **Review exact source** instead. Compact buttons accept one block when the core offers that decision, otherwise the whole suggestion. **Reject** beside a block rejects its whole suggestion across all files; already accepted blocks stay. The core has no block-rejection operation. Inserting and removing slots uses the reader's live-refresh anchor to retain the reading position. Source mode has no slots.

The desktop finds a specification's suggestions through the core's `outstanding_proposals` read
(current pending or conflicted versions and the files they still change, including resolved
discussions, from one database snapshot and without reading source), not through discussion
attention. The same read puts the change dots on the document bar's tabs. Focused check:
`pwsh scripts/test-core.ps1 -p peer-spec-core outstanding_proposals`.

While a review lasts the review bar floats at the bottom of the document as a pill: "Change N of M" with "k left · file" under it (its tooltip names the changes by file, for example “4 changes in requirements.md
· 2 changes in design.md”), **Reject R** and **Accept A** for the focused change, **Accept all**, **Done** (which ends the review) and **Reject all** in its ⋯ menu. **Previous** and **Next** move through core span order within document
inventory order, opening another document when needed. `[` and `]` do the same when focus is in
host reader controls and outside a text field; today's sandboxed document frame cannot forward
those shortcuts. **Accept all N** names all outstanding changes and files in this specification;
**Reject all** names its outstanding suggestions. These are sequential existing core decisions,
not one transaction: a refusal stops the remaining decisions and stays visible. **Show in Read**
switches out of Source. Controls use semantic buttons and polite decision announcements, with no review animation;
an inline change is a ring card with "Agent · suggested change", **In discussion**, **Reject** and **Accept**.

**Review** (and **Review exact source** on a one-line record) opens the review page (SPEC-035 D8). Its toolbar names the state and what changed ("3 files changed", "+n −m", "n left", "Revised suggestion" for a reconciliation successor) and holds the whole-change actions: **Reject all**, **Refresh** and **Accept all**, or **Undo all** once applied, and **Close**. Below the rationale, the file list on the left shows each file with its icon, name and dimmed folder, "+n −m" and its A, D or R mark; the arrow keys move between files. The shown file has a header (its name, counts, **Accept** for an added, deleted or renamed file, **In document**) and a view: **Preview** for a design or a file an extension draws, **Changes**, **Before**, **After** and (when retained) **Current**, then **Unified** or **Side by side** and zoom. Changes show each changed passage with its context, a small **Accept** on the passage, the unchanged lines between passages folded behind **Show n lines** and the part of a line that differs marked. `[` and `]` (or `K` and `J`) step to the previous and next change across files. Activity's changes view remains available as well.

Which decisions are possible, and why not, comes from the core (`proposal_presentation`); every
decision carries the exact evidence shown, and the core checks it again. After a decision the
suggestion is read again. A failed decision is reconciled by reading it again, but never advances
review navigation or continues bulk decisions. When the core refuses an acceptance because the
volume cannot be written safely, accepting is unavailable with its reason; Reject stays available
and exact-source Refresh asks again. Not in the desktop app yet: a per-file Undo,
cross-window Show in document, frame-focused bracket shortcuts, and write availability before
an acceptance is tried (SPEC-008 T1.8).

Focused validation, from `desktop/`: `npm run typecheck`, `npm run lint`, and
`npx vitest run src/features/review src/features/reader src/features/discussions`. No app or e2e
harness was run for this increment, and the SPEC-020 scenarios (`review`, `review-added-deleted`, `change-card-folding`, `change-card-held`) pass on Windows (2026-10-16); light/dark appearance, narrow windows, focus, accessibility
and reading-position behavior still need a mounted check. The `review` e2e scenario uses the
repository's scripted fake Codex executable, with no real provider; see
[the harness prerequisites](../../scripts/e2e/README.md).

The card and review page are checked with `npx vitest run src/features/review` from `desktop/`. On Windows, `node scripts/e2e/run.mjs review review-added-deleted design-review design-create change-card-refresh` exercises applied text and binary edits, before and after views, and guarded Undo after `pwsh scripts/run-desktop.ps1 -BuildOnly`.

### Added, deleted and renamed files in review (desktop)

A suggestion can add, delete or rename files besides changing them (SPEC-016). Every review surface
names the kind: **New file**, **Deleted file** and **Renamed from {old name}**. An added or deleted
file is one whole-file block that shows its full text (tinted like added or removed lines), and a
rename is one block with both names; each is accepted as a block with the block's **Accept**, while
**Reject** still rejects the whole suggestion. The review bar counts and steps over these blocks
after the document's passages (`[`, `]`, `J`, `K`, **A**, **R** and **Accept all N changes in M
files** all include them) and, while one is focused, shows its kind, path and **Review exact
source** under the position. An added file has no document yet, so it is reviewed in the bar and
Full review without a tab. A deleted file's document shows “Deleted file: accepting the pending suggestion
removes this document”, a renamed one “renames this document to …”, and a document that no longer
exists is closed once the acceptance is applied. The Activity changes view lists the same kinds. A
suggestion that started from changes of one that was rejected meanwhile says “May still contain
changes from the rejected suggestion”.

### Rendered review of design changes (desktop)

A change to a design (an `.html` file of the specification, SPEC-024 REQ-186) is shown as a **Preview**
first in the review page: its before and after side by side, filling the page. The change card lists the
design as a file row and renders nothing itself. The view of a design file is **Preview**, **Changes**, **Before**
and **After**. Both sides show the same size:
the size the design opens at in the reader (the one chosen for it, else the width its viewport meta
declares, else the size last used in its specification, else Fit width, which lays the design out
at least 960 px wide) and the size menu beside it changes it for that review. Scrolling either side
scrolls the other to the same place. Changed elements are outlined: green in the after view (changed
and added elements), red in the before view (changed and removed ones), at most 24 per side. A new
design shows only its after side and a deleted one only its before side. Each side is a design frame
under the design view's rules, rendering the proposal's recorded bytes for the files it contains and
the project's current files for the rest; in a project that is not trusted no script runs, so there
are no outlines and no scroll sync. Accept, Reject, Undo and the per-block **Accept** (in Changes)
work as for any file.

### Preview of extension files (desktop)

A file an extension draws has
a **Preview** in the review page, next to **Changes**, **Before** and **After**: the extension's own viewer for the
file's before and after side by side (an added file shows only its after side and a deleted one only its before side).
**Changes** stays the first view; Preview runs the extension's program only when you choose it. Each side is the viewer in
review mode: it is given that side's text, cannot save, edit or ask your agent anything, and the file is not read from
disk. Its requests go to the core (`plugin_review_request`), which reads that side's retained text from the suggestion
and runs the extension's program on it, but only for the request methods the extension names in `preview_methods` of its
viewer in `plugin.toml` (each method must be read-only). Anything else the viewer asks, such as starting a render or changing the extension's
settings, is answered with an error. An extension whose viewer makes requests but names no preview method has no
Preview, nor does a file no enabled extension draws; the text views remain. The same page opens for a pending
suggestion and for a change the agent made in place; the sides are the recorded ones, whatever the file holds now.
Focused validation: `node scripts/e2e/run.mjs review-extension-preview` (after `pwsh scripts/run-desktop.ps1 -BuildOnly`);
`pwsh scripts/test-core.ps1 -p peer-spec-core plugins::`; from `desktop/`, `npx vitest run src/features/review/extensionPreviewModel.test.ts src/features/reader/PluginViewerFrame.test.ts`.

Focused validation: `node scripts/e2e/run.mjs design-review design-create` (after
`pwsh scripts/run-desktop.ps1 -BuildOnly`); `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- design_protocol design::review`.

A direct turn's change includes regular files of any type. Text within the presentation bounds has a line diff; binary or larger content has a whole-file entry with review and Undo. Source bytes remain exact, including CRLF and null bytes. Text displayed in one detail is bounded to 4 MiB without excluding the remaining files from the change. Local history remains a separate device-local record, and ordinary Git commits and branches are unchanged. Historical suggestions and genuinely isolated workflows retain their own review rules.

The app warns when an isolated agent copy was recreated or when an earlier suggestion's changes could not be carried over. A replaced request reads **Replaced by a newer request**.

Focused validation for the run display: `npx vitest run src/features/agent/AgentRunArea.test.ts` from `desktop/`;
`node scripts/e2e/run.mjs review` after `pwsh scripts/run-desktop.ps1 -BuildOnly`.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core in_place` (binary additions, modifications and deletions, contact cards, restart, exact-byte Undo and preserving newer edits); from `desktop/`, `npx vitest run src/features/review src/features/composer src/features/agent/AgentRunArea.test.ts`.

**Undo** on its change card, as **Undo all** in the review page's toolbar and in
Activity's changes. The core decides (`proposal_revertibility`): it is enabled while every file still
holds what the suggestion wrote, and otherwise disabled with the core's reason as its tooltip
(“Can’t undo: {files} changed after this was applied”, “Can’t undo: the saved copy of the earlier
text is missing”, “Nothing to undo: no file was changed”, “Only the host can undo”, “Can’t undo yet: this change is
still being applied or needs recovery”). The answer is shared by every Undo of the suggestion and asked
again when its state changes or a file of its specification changes. A case-only rename reverts as a rename
back to the earlier spelling. Reverting
(`revert_proposal`) publishes the inverse as an accepted suggestion of the same discussion and the
original reads **Undone** (`reverted_by` on the proposal summary, set when the summary is loaded);
reverting the revert makes the original current again. While an inverse waits for a decision (it could not
be accepted at once), Undo shows that inverse instead of publishing another. No time or person is shown for the revert.

Focused validation, from `desktop/`: `npx vitest run src/features/review src/features/agent
src/features/editing src/features/settings`; core: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib
-- review::revert`; real window: `node scripts/e2e/run.mjs review-added-deleted` (see
[the harness prerequisites](../../scripts/e2e/README.md)).

## Quitting the desktop app

The desktop app asks the core what is in flight before it quits, (see [the quit warning](#quit-warning)): the same warning lines, **Keep working** (the default) and **Stop sessions and quit** or **Quit anyway**. Confirming stops every agent (queues are paused, not cancelled), saves the window's drafts and answers, stops again for a message admitted meanwhile, then releases the data folder within the core's bound and quits. If draft text could not be saved, **Quit without saving** or **Keep working** is offered; if Codex has not confirmed it stopped, the app stays open; if the data folder could not be released, **Quit anyway** (quitting releases it) or **Keep working**. With nothing in flight the app quits at once.

- **What starts it.** **Quit PeerSpec** in the menu and Ctrl+Q (Cmd+Q on macOS) everywhere. On Windows and Linux, closing the main window (its close button or Alt+F4) quits through the same flow. While the window is still loading or shows a startup refusal screen, Ctrl+Q and the menu's Quit release the data folder and quit at once: nothing can be in flight yet. When the interface itself fails, the window shows the error and **Reload** instead of going blank, and Quit still asks as above.
- **Bounded exit.** Once the data folder is released, the app ends its process if the web engine has not finished closing within 5 s, and logs it (`desktop.exit`). Quitting while the launch's model discovery waits on Codex cancels it and ends the Codex process tree. On macOS, closing the window keeps the app running in the menu bar; the window comes back from the Dock icon or any menu command, with its selection and drafts.
- **Not part of it.** Closing a detached discussion window closes only that window. Signing out of or shutting down the OS ends the app without the flow (the web engine reports no session end); the core recovers interrupted work at the next launch. A detached window's drafts are saved by its own autosave (1 s after typing pauses) and when it closes, not by the quit flow.

Validate with `npm test` in `desktop/` (`quitFlow.test.ts`, `StartupGate.test.ts`, `WindowFailureBoundary.test.ts`), `cargo test -p peer-spec-desktop` (the shutdown commands, the release of the data folder, the exit deadline, capabilities and generated bindings) and `node scripts/e2e/run.mjs quit` (quitting a relaunched window while its discovery waits on a provider that does not answer); the warning dialogs have not been checked on screen.

## Recovery blockers

If a source change or a specification creation is interrupted and the core cannot settle it by itself, PeerSpec shows a persistent notice instead of failing silently. It never blocks the window.

- **Source change partly applied** appears at the top of the specification's reader with **Complete** (install the remaining files), **Revert** (swap the installed files back to their original content) and **Abandon (keep files)** (release the specification and touch no file, which can leave old and new content mixed). When PeerSpec cannot observe which files were installed, only **Abandon (keep files)** is offered.
- **Specification creation failed** appears in the project's overview, in the Add Specification sheet and as a caution symbol on the project row, with **Discard**, which removes the creation's private staging folder when it holds only the generated README and keeps any other file as found.
- **A Codex run could not be recovered** appears in the discussion's composer and **The editing queue could not be restored** on the specification. Neither offers an action: PeerSpec tries again at the next launch, and the queue stays paused until you resume it in Edit history (**Show edit history** opens it).

Every action asks for confirmation and explains what it does to the files. A refused action keeps its notice and shows the core's reason. Notices update from the core's recovery and catalog changes and disappear when the core settles the operation. The interruptions themselves are covered by the core's recovery tests (`./scripts/test-core.sh -p peer-spec-core recovery`); a mounted check of an interrupted operation on screen is not automated.

### Recovery blockers in the desktop app

The desktop app shows the same blockers from the core's `recovery_blockers`, re-read on recovery and catalog changes and after missed notices, never polled. Each failed record is isolated to its own place, so the window opens and every other specification keeps working:

- A specification's blockers sit in a bar above its document (or under its summary when no document is open), and its row in the sidebar shows a caution symbol that is also part of the row's spoken name.
- A project's failed creation sits under the project's summary, in the **Add specification** dialog, and as a caution symbol on the project row.
- A discussion's unrecovered run sits at the top of its composer, in every presentation.

Each blocker shows the core's diagnostic (which files were installed, moved aside or not installed) and buttons for exactly the actions the core offers. On Windows, where a file is replaced by moving the original into the specification's private staging folder and then installing the new file, an interruption between the two steps is a partly applied change: **Complete** installs the new file, **Revert** moves the original back, and **Abandon (keep files)** leaves the original in the staging folder, so the file can be missing from the specification. Each action opens a confirmation with what PeerSpec found and what the action does; Revert, Abandon and Discard start on **Cancel**. The confirmation stays until the core answers; a refusal keeps the blocker with the core's reason, and a blocker disappears only when the core no longer reports it.

Validate with `npm test` in `desktop/` (`recoveryModel.test.ts`) and `cargo test -p peer-spec-desktop` (the command list, capabilities and generated bindings); none of it has been checked on screen, and no interrupted operation has been resolved through the desktop app.

## Creation proposals from project discussions (core and host)

Historical creation proposals from earlier versions remain readable, reviewable and explicitly revisable. The following workflow applies to that retained evidence; ordinary new root-chat turns now write project files directly and do not create these proposals.

A historical Agent turn in a trusted, open project discussion proposed a new specification under a
configured discovery root (SPEC-026 D2). Each project discussion's agent context has a
`new-specification` folder that survives across turns and that both providers edit with their own
tools; nothing is pasted into the reply and no digests are computed. The agent writes the files at
`new-specification/<root>/<folder>/…`, where `<root>` is one of the configured specification roots
and `<folder>` the new specification's folder; the core reads the destination from that path.
Subfolders such as `adrs/` are allowed. Limits are 2 MiB per file, 4 MiB total and 2,000 files, with
at least one Markdown file. Before every turn the folder is made equal to the discussion's pending
creation, so a revision changes only what the agent edits; files elsewhere in the folder are ignored
and named in the run's details. A set that breaks a limit fails the run without publishing an answer
or proposal.

The core retains exact object bytes and digest-verified evidence. Review reads source and rendered
Markdown, and previews the live destination with an optional folder override. Conflicts name the
folder and keep the proposed source readable. A revision must name the Pending version captured
by that turn; it supersedes that version atomically. Reject records a decision and keeps evidence.
Pending creations appear in Ready for review and in Agent work. **Creation is always reviewed**,
including when automatic edit approval is enabled: no project folder or file is written by a run.

Core/host APIs: `list_creation_proposals`, `read_creation_proposal`,
`preview_creation_proposal`, `reject_creation_proposal`, `create_specification_from_proposal`.

**Creation review in the desktop app (SPEC-014 T8).** Between a project discussion's transcript and
its composer, each proposal is a one-line card: the proposed title, its revision, file count and
state (Waiting for review, Replaced by a newer revision, Rejected, Created). **Review** (**Show**
for a decided one) opens the review: every proposed file listed as the document switcher groups
a specification (folders such as `adrs/` as sections), shown rendered (Read) or as exact text
(Source), the agent's rationale, and for a Pending proposal the destination: an editable folder
name under the discovery root, checked again by the core as you type (resolved path, parent
folders it would create, a conflict naming the folder) with Create specification available only
while the core's plan is current. **Reject** records the decision; nothing is written to the project
by viewing, previewing or rejecting, and no proposal is ever created automatically. **Create
specification** writes the folder and files, registers the specification and moves the discussion
into it; the window then selects the new specification at `requirements.md` (else its first
Markdown file) with the moved discussion selected first in its list, its card now Created. Errors
(a destination that appeared meanwhile, a failed write) stay in the review, and the plan is checked
again. Decided proposals stay read-only history.
Schema 16 preserves schema 15 data in one transaction; older builds refuse the upgraded store.
Focused Windows validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review::creation
agent::output agent::capture creation storage conversations::summaries change_feed wire`, and
`pwsh scripts/test-core.ps1 -p peer-spec-core --test baseline_store --test agent_runs`.
On macOS run `./scripts/test-core.sh -p peer-spec-core review::creation`. Historical review interface checks: from `desktop/`, `npx vitest run src/features/review src/features/composer`. The former fresh-creation `creation-review` e2e scenario was retired because ordinary root turns now write directly. Its replacement is `node scripts/e2e/run.mjs project-direct-edits` (needs `pwsh scripts/run-desktop.ps1 -BuildOnly` first); it covers direct creation, folder naming, root-chat retention and deletion. Historical pending-proposal acceptance and revision retain their focused core coverage.

## Durable agent status in the desktop app

The title-bar button reads **3 need you · 3 working** and opens **Agent work** (all projects). The popover reads the durable inbox and bell. **NeedsInput** alone counts as "needs you" in the button, on Home, the bell and specification marks; the popover's **Needs you** section lists those questions together with the changes ready for review. Unread human comments do not count as agent replies. Pending review and unread agent replies survive reopening the same data directory. Attention disappears when its cause is resolved; **Mark replies read** acknowledges the displayed versions atomically, so a newer reply remains unread. Archived discussions never appear. Nothing is dismissed just by opening the status popover.

In a discussion transcript your agent's work appears as an inline timeline under its name, with
**Cooking… 0:42** while the turn runs. The clock ticks live; it is status text, not a disclosure.
Commentary stays visible and separates groups of consecutive internal activities (thinking,
commands, file operations and tool calls). Each group starts collapsed under a short count such as
**2 commands** or **3 activities**. Its native disclosure opens the group; individual command
disclosures inside it open independently. Notices, failure reasons and required decisions stay
outside groups. This follows the adjacent-activity pattern in [T3 Code](https://github.com/pingdotgg/t3code/blob/main/apps/web/src/components/chat/MessagesTimeline.logic.ts)
and the nested group/tool disclosures in [OpenCode](https://github.com/anomalyco/opencode/blob/dev/packages/session-ui/src/tools/tool-renderer.tsx).
Each command has a compact **Running a command** or **Ran a command** disclosure; opening it
shows the full invocation and retained metadata. When the turn settles, duration joins the name
line’s metadata (**Sonnet 5.5 · Low · Worked for 1m 12s**) above the timeline and answer. Only provider-reported activity is shown; it updates with run notices.

Only the agent's **last** message of a turn becomes the posted answer (SPEC-034 D5). Earlier messages
are commentary steps (`RunWorkStepKind::Commentary`, up to 16 KiB each),
shown in order between other steps, with rendered Markdown and no italics, verb or status.
During the turn, recorded commentary stays in the timeline and only the current message streams
below it. A stopped or failed turn keeps its activity groups and visible status/reason; a stopped turn keeps its partial message muted
below its line. Except for Codex's explicit commentary phase, a message becomes commentary once a
later message has text; whitespace alone is neither an answer nor commentary.

Message boundaries follow the provider: OpenCode over ACP ends a message when other output
(thinking, a tool call or its update, a plan) follows it or a chunk names another `messageId`;
OpenCode 2.x keys each text part; Claude Code starts a message with each text block (the answer is
still its `result`), and its progress updates between tool calls are commentary too; Codex reports `commentary` and `final_answer` messages, and each completed
commentary message is a row. Optional titles and suggested replies arrive through `set_reply_metadata`, separate from answer text. They are bounded, scoped to the live run and frozen before publication. No structured Markdown or metadata comment is required.

Claude Code delivers [progress updates](https://platform.claude.com/docs/en/build-with-claude/thinking/progress-updates)
as thinking blocks with text, beside the empty blocks of the reasoning it hides. Once a model has
delivered a block that ended without text, its later blocks with text are commentary, also in the
next turns of the same process and in subagents on that model. Text from a model that has not is
kept as a reasoning summary: with summaries shown, nothing tells the two apart. A block's first text
decides, so a row never changes from one to the other, and an empty block has no row. Steps recorded
earlier keep their kind.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core segments`, then the filters `acp::tests`,
`opencode::server::tests`, `claude::stream`, `codex::work_steps` and `codex::output_items`; from
`desktop/`, `npx vitest run src/features/discussions/transcriptMarkup.test.ts src/features/agent`;
on screen `node scripts/e2e/run.mjs agent-timeline people-trace-privacy default-steering streaming-answer stop-turn`.
Native command disclosures are keyboard reachable. The renderer announces the running
state once, excluding the ticking clock. The clock starts at the first reported step; duration is
the span of reported step observation times, since the core has no turn timestamps. Missing
capture, duration and step completion stay explicit. Remote replies have no local work evidence.
Replies carry their owner's initials and a stable colour; threads with several people also say
**for <name>** (the local person is **you**).

Reasoning (Codex reasoning summaries and Claude Code's thinking summaries) reads in italics in the opened steps of a transcript with its Markdown rendered by the core the way a proposed file is (bold, lists, code; raw HTML stays text and an options block stays a plain code block), at read time and never stored (`RunWorkStep.html`, filled for thoughts and commentary only); compact rows with no extra spacing. Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core thoughts_and_commentary_read_as_rendered_markdown`. The answer streams below the work line as Markdown, rendered by the core like the posted message (headings, lists, code, tables as far as they have arrived), so the posted message replaces it without a visible jump. Validation: `node scripts/e2e/run.mjs streaming-answer` (SCN-428, SCN-429; after `pwsh scripts/run-desktop.ps1 -BuildOnly`).

Streaming work evidence is saved about every 250 ms, and immediately on reported step completion
and turn teardown, before the terminal outcome. A transcript reads all its local runs in one
`conversation_work_steps` batch and follows conversation/run notices. Focused regression checks:
`pwsh scripts/test-core.ps1 -p peer-spec-core work_steps --lib` and
`pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib`.

Questions use vertical numbered choices, Previous / Next and a free-text field when the provider permits one. Number keys choose options while focus is outside the answer field. Home, Agent work and the thread share saved answers. `@agent` switches Comment to Ask and always addresses the sender's own agent. Ask and Edit need no mention; Home and project-page messages always address the agent.

**One session** is available as a specification mode and as the default for new specifications in Settings › Agent › Edits; the panel's ⋯ menu changes one specification's mode (a change waits for running work). It preserves the core's `SingleWorker` value. Ask and Edit queue in one worker context and their replies return to their origin discussions. Pending requests say **In session · 2nd in line** and the core's session position includes the active request; the composer shows no place label. Removal remains available until dispatch; Stop targets only the current run. A strip above the discussion list shows the session's current request, queue length, the shared session's context pie (see [Context usage and account limits](#context-usage-and-account-limits-core-and-host)) and a ⋯ menu with the requests in line, **Context for next request** (compact or start fresh) and the agent mode (SPEC-015 REQ-099.4).

Focused Windows validation: `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::inbox:: --lib`, `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::marks:: --lib`, `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::summaries::bell_tests:: --lib`; bindings: `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib`. In `desktop/`: `npm run typecheck`, `npm run lint`, `npx vitest run`. Real-window scenarios: `node scripts/e2e/run.mjs project-direct-edits one-session project-discussions` after a desktop build and the fake-codex build. These scenarios were written but not run for this increment.

The selected specification's mode is also in the Discussions panel's ⋯ menu, and Settings › Agent › Edits holds the defaults. Queue/history details are available through **Edit history…**. No new dependency or schema upgrade is needed.

Focused Windows checks: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib conversations::`, `pwsh scripts/test-core.ps1 -p peer-spec-core --lib change_feed`, `pwsh scripts/test-core.ps1 -p peer-spec-core --lib wire`, `pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib`; in desktop, `npm run typecheck`, `npm run lint`, `npx vitest run src/features/agent src/features/editing src/features/home src/app`. On screen: `node scripts/e2e/run.mjs toolbar` shows the idle item and empty popover; rows and restart persistence not seen.

## Compact now (`/compact`)

Sending `/compact` on its own (`/summarize` is accepted too) compacts your agent’s context for the discussion at once, outside a turn; it posts no message. The `/` list offers it as "Compact your agent’s context", greyed out with the reason while it cannot run: no context yet, a provider that cannot compact, or the discussion's turn still running. While it runs the composer shows "Compacting…" with a spinner where a turn's status line appears, and its Stop cancels it; success leaves nothing behind, and a refusal or failure is shown like a failed send. Meanwhile the discussion's next turn is refused ("Your agent is compacting its context"), as compacting is refused while the turn runs. In One session, `/compact` instead sets **Compact before next request** of the shared session.

The core (`compact_agent_context`, a cancellable long operation, at most 120 seconds) resumes the context exactly as its next turn would (same paths, policy and model) and records that the context's received facts are unknown before asking the provider, so the next turn states everything again even after an uncertain outcome. Providers:

- **Codex:** `thread/compact/start` on the resumed thread; done on its compaction item and turn.
- **Claude Code:** its `/compact` command as the user message of the context's session, in the context's process (which then serves the next turn). A `compact_boundary` before the result is the compaction; a successful result without one means there was nothing to compact. Tested against the fake Claude Code only, not yet against a real Claude Code.
- **OpenCode 2:** the server's `POST /api/session/{id}/compact` (OpenCode 2.1.4), followed through the session's `session.compaction.*` events. OpenCode 1.x over ACP cannot compact.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core compact`; on the real window `node scripts/e2e/run.mjs compact`.

## Context usage and account limits (core and host)

SPEC-012 Increment 1 gives the core and the desktop host read-only context usage and account limits; the desktop app shows them as the context pie, its popover and the Usage limits of each provider in Settings › Providers (below).

- **Context usage.** `context_usage` reads a discussion's agent context: its own, or in One session the specification's shared worker context. The figure is the last usage a run of that context reported: Codex's `thread/tokenUsage/updated` (exact), or Claude Code's last main-conversation request against the window its result reports for the model (approximate). An unknown window, a provider that does not report, no run yet, a reset context and an unreadable report each stay explicit; nothing reads as zero. The figure survives restart in the run's record (no schema change); Start new agent context makes it disappear. Reading starts nothing.
- **Account limits.** `provider_limits` returns the limits held in memory (none after a restart). `refresh_provider_limits` reads Codex's limits once: it checks the sign-in type first (an API key or Amazon Bedrock has no subscription limits, signed out says so), then reads the limit buckets, and never starts a thread or turn. Opening a usage view reuses a read made within the last minute; an explicit Refresh reads again; a refresh that is already running is joined, not repeated. A failed refresh keeps the last good figures marked stale with the reason; saving a provider's settings marks them stale too, and the next opened view reads again. Codex's limit updates during a turn and Claude Code's limit events in your own runs update the held figures; Claude Code limits are never read separately. The sign-in e-mail, tokens and raw account responses are never kept or logged. Compact now (`compact_now`) is available for Codex and Claude Code, and per context for OpenCode: on a context its 2.x server opened, not over ACP (see [Compact now](#compact-now-compact)).
- **Notices.** `ProviderLimitsChanged { provider }` announces a started or settled refresh and merged updates; a recorded context figure arrives as the run's `RunChanged`.

**Desktop app (SPEC-012 T10 to T12, SPEC-015 REQ-095).** A small pie beside the model chip of every agent composer of an existing discussion shows how full its agent context is (Home's and the project page's start composers have none: no discussion exists yet). In One session the strip above the discussion list shows the pie of the shared session instead. An unknown figure is an empty outline with the reason in its tooltip, never a zero fill; a figure above the window is drawn full in the warning colour with its number kept; Claude Code's fill is approximate (dashed rim, "About 24%"). Selecting the pie opens a card with the used share and bar, "65k of 272k tokens", the model and report time, and the account limits of the context's provider (else the discussion's selected model): per bucket and window the share, a bar, the reset in words and as a local time, the plan, and when they were read. A stale read keeps its last good figures marked "Stale" with the reason; a failed refresh shows its reason beside them. Claude Code's limits show each bucket "as of" the time a run reported it, unreported shares as "Unavailable", and Refresh limits is disabled with the reason (the core refuses it). Opening the card, or a provider's Usage limits in Settings › Providers, refreshes the limits once with `Opened` (the core reuses a read within a minute and joins a running one); **Refresh limits** reads again with `Requested`; closing the card or leaving Settings cancels a refresh still running. Rendering the pie never refreshes anything, and a provider that is off in Settings is listed as off and not started. The pie follows the discussion's runs through the change feed (`RunChanged`) and the limits follow `ProviderLimitsChanged`.

**Reported cost.** Claude Code (`total_cost_usd` on each turn's result, in US dollars) and OpenCode (`usage_update.cost`) report what a session has cost so far; Codex reports no cost, so nothing about cost is shown for it, never zero (`UsageCapabilities.cost`). Both figures are cumulative for the provider session: a probe of Claude Code 2.1.296 showed `total_cost_usd` growing across the turns of one process and continuing across `--resume`. Each figure is recorded with the run's context observation in the core's cost ledger (schema 38, table `reported_costs`, one row per run and currency): a later run of a session adds only what the session grew by, so a cumulative figure is never counted twice, and a lower figure than the session's last is taken as the provider counting from zero again and adds itself. Amounts are summed as exact decimals and never across currencies. The ledger has no link to runs or discussions and nothing prunes it, so deleting a discussion keeps its cost in the provider's total. The upgrade fills the ledger from the session costs already stored on runs; a schema 37 build refuses the upgraded store. For a provider that reports cost, the context meter shows the session's cost rounded to cents beside the pie ("$1.27", "<$0.01" below a cent), and its card has a **Reported cost** section with every figure in full: this session (in One session, the shared session), this discussion (all its sessions), and all of the provider's sessions; a figure with nothing reported says "Not reported yet". Settings › Providers shows the provider's total per currency as **Cost**. Both follow `RunChanged`. Not covered: a resumed Claude Code session that restarts its count but whose first turn costs more than the session had before is undercounted by that difference. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core cost`; in `desktop/`, `npx vitest run src/features/usage` and `npm run typecheck`.

Real-provider figures are pending the user's own runs (SPEC-012 T13). Focused validation (Windows): `pwsh scripts/test-core.ps1 -p peer-spec-core -- agent::limits agent::usage agent::providers wire::` and `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`; from `desktop/`, `npm run typecheck`, `npx vitest run src/features/usage src/features/discussions src/app/entityCache.test.ts` and `npx eslint src/features/usage src/features/settings`; in the real window `node scripts/e2e/run.mjs usage discussions-panel one-session settings-page comment-anywhere` (needs the fake-codex binary: `pwsh scripts/test-core.ps1 -p peer-spec-core provider_cache`).

Failed-request cancellation regressions: `./scripts/test-core.sh -p peer-spec-core scheduling_cancel_settled_request` checks version conflicts, retained history, one-item scope, paused admission and unfulfilled prerequisites without a model call. In `desktop/`, run `npm test -- src/features/editing/editingModel.test.ts src/features/editing/editingStore.test.ts src/features/editing/PendingRequests.test.ts` for the distinct cancellation/continuation commands, labels and busy states.


### Work display and failure guidance in the desktop app

The response shows commentary, reasoning summaries, commands and other activity in reported order
while the agent works. Consecutive internal activities form collapsed groups; commentary separates
them and stays visible. Commentary is an update addressed to you, not a reasoning summary: it uses
the answer's text size, line spacing, color and left alignment, without an activity rail. Reasoning
summaries and tools retain their compact expandable groups. This distinction follows provider
message types and phases, not guesses about the wording. Focused real-window validation:
`node scripts/e2e/run.mjs streaming-answer` checks live and posted commentary in light/dark appearances
at normal and minimum window sizes, alongside separately folded reasoning and Markdown answers.
Group headers show a count and expand/collapse with a click, Enter or Space.
Cooking remains a turn status, without a global disclosure. The current message streams below the timeline without
repeating commentary already recorded there. Commands appear as compact **Running a command** / **Ran a command** rows. Enter, Space or a click
opens each command’s full invocation and retained metadata, such as the reported exit status.
Commands without a completion report say **Command**. Long invocations wrap inside the opened
details; raw command output is not retained. Opening a group does not open its commands, and
closing a group preserves its command choices. Group and command choices survive live updates,
regrouping around late commentary, transcript refreshes and settlement. A new discussion starts
collapsed; restoring a group never shares it with another person. Internal traces remain local and visible only to the agent owner; shared
participants see presence and posted answers, never another person’s commands or reasoning.

Each subagent the agent starts has a row with its name, what it does now and how long it has worked.
It stays where the agent started it, so rows started together read as a small table, and ends with
**Done** (or how else it ended) and its duration. A message likewise stays where it began when work
follows it. A row opens
into the subagent's own steps: its messages and final report, reasoning summaries, commands and files.
This works with Codex, Claude Code and OpenCode 2.x. Subagents have the access of the turn that started
them. With Claude Code they run in the foreground, so the turn ends after them.

A subagent's work is kept under the rules of the agent's own and is visible only to the agent owner: its
prompt, raw reasoning, command output and file contents are not retained. All subagents of a run
share 256 KiB; beyond that their oldest steps are dropped and the row says how many. Up to 32
subagents get a row. A subagent started by a subagent is one of its steps, without steps of its own.
States are provider observations: without a reported end a settled row says **Completion not reported**,
and stopping or completing the turn never invents a result. Codex tool calls that name subagents without
a row, as in older records, show each identity and its last reported status.


Completed turns leave their answer and any suggested changes in the transcript, with no extra composer caption.

Failed turns keep their reason in the failed state of the transcript's work line and offer **Retry**
and **Dismiss**, with **Open settings** when the provider is not set up (the renderer posts `runFailureAction`; a worker run's line in Activity
offers **Open settings** only). A queued request's failure (Sequential or One session) offers
**Retry** when the request can run again, and **Open settings** when the provider needs setup. Retry runs the
request again at its place and resumes an eligible queue. **Start new session** on a refused context starts the new context and
then does the same. A dismissed or retried failure no longer pauses the queue. Core:
`pwsh scripts/test-core.ps1 -p peer-spec-core dismissing_a_queued_failure`. Codex authentication, usage or rate
limits, full context, sandbox and connection errors have specific guidance when Codex reports a
recognized structured error category or HTTP status. Unknown errors keep an explicit failure;
provider messages and additional details stay out of diagnostics. If Codex confirms a saved thread
is missing before it receives the request, an eligible discussion turn gets one automatic retry
with its posted history in a fresh context. If Codex reports a full context during the turn, the
next discussion turn gets a fresh context. Retrying the failed action after that error requires an
explicit request because work may already have run. Codex handles its own retry events; draft refinement
uses the same guidance and keeps the original draft.

Focused checks from `desktop/`: `npx vitest run src/features/agent/AgentRunArea.test.ts
src/features/agent/WorkLine.test.ts src/features/agent/workLineModel.test.ts
src/features/discussions/useTranscriptFailure.test.ts
src/features/discussions/transcriptMarkup.test.ts
src/features/reader/workToggle.test.ts`.
Subagent evidence and preview ownership: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib --
subagent output::segments providers::codex::output_items`.
Real Windows window: `node scripts/e2e/run.mjs agent-timeline people-trace-privacy default-steering streaming-answer stop-turn`.
Core: `CARGO_BIN="$(command -v cargo)" ./scripts/test-core.sh -p peer-spec-core
codex_error_guidance --lib`. Real-window scrolling, wrapping and hover controls must also be
checked in the rebuilt Tauri app.
