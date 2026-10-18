# SPEC-017 — Pull and merge request review through code host plugins: design proposal

Status: **Draft design proposal, 2026-10-13; unchanged and not implemented as of 2026-10-16.** (2026-10-18: the plugin
host of section 3 is generalised for every extension in [SPEC-022](../SPEC-022-extensions/requirements.md), and GitLab
review is the first extension built on it.) Not reviewed by the user, not authorized, no code exists. No requirements, design or tasks
exist yet; they follow once the user has answered the decisions in section 9.

## 1. Goal

Peer Spec learns to review pull requests (GitLab: merge requests) in general. Each code host — GitLab first, then
Bitbucket, GitHub or others — is a plugin installed from a file, and every plugin drives the same screens, the way
IntelliJ shows GitHub and GitLab reviews with one look (user, 2026-10-13). The goals below use GitLab as the first
host.

1. Review someone else's specification in a GitLab merge request (MR) as a rendered document, comment on any block, and
   have the comments appear in GitLab as ordinary diff threads on the lines of that block.
2. See GitLab threads beside the document, per block, with replies, resolved and outdated state, the way the IntelliJ
   GitLab plugin shows them beside a diff.
3. See the comments on your own MRs on your working copy, reply, resolve, and ask the agent to address a comment.
4. Make MRs easy to open: one navigator entry, a pasted link, and a tag on a specification that has an open MR.
5. Installed like a plugin from a file, not shipped with Peer Spec: without it there is no GitLab code, UI or traffic.

Out of scope for SPEC-017: building plugins other than GitLab (the protocol and screens are host-neutral and are
checked against GitHub and Bitbucket on paper), creating or merging MRs, pipelines beyond a
status glyph, non-Markdown files (listed and linked to GitLab only), webhooks, and the native macOS UI (the Swift app and FFI
crate are unmaintained).

## 2. Research summary

| Topic | Finding | Source |
|---|---|---|
| Diff threads | `POST /projects/:id/merge_requests/:iid/discussions` with `position` {`base_sha`, `start_sha`, `head_sha`, `position_type=text`, `old_path`, `new_path`, `new_line`/`old_line`, optional `line_range`}. Unchanged lines need both line numbers. | docs.gitlab.com/api/discussions (verified) |
| Lines outside the diff | GitLab normally rejects positions outside a diff hunk (3 lines of context). Needs a spike against gitlab.com and the user's self-managed version. | Recall, unverified |
| Pending review | Draft notes API: create with `position` or `in_reply_to_discussion_id`, then `bulk_publish` with optional summary note and `reviewer_state` (`reviewed`, `requested_changes`). Free tier. Minimum self-managed version unknown; feature-detect. Approval is a separate call. | docs.gitlab.com/api/draft_notes (verified) |
| Outdated threads | Compare a note's `position.head_sha` with the latest MR version (`/versions`); original position kept. | Recall |
| Login | PAT (`api` scope), OAuth with PKCE (gitlab.com; self-managed needs an instance app), device flow (17.9+). | docs.gitlab.com/api/oauth2 (verified) |
| **glab** (official CLI) | MIT, v1.123.0, released 2026-10-13. `glab api <path>` sends any REST or GraphQL call with the stored login; `--hostname`, `--paginate`, `-X`, `-F` JSON bodies, `--output json/ndjson`. `glab auth login` supports OAuth (`--web`), device flow and tokens, and stores them in the OS keyring. | gitlab.com/gitlab-org/cli, docs.gitlab.com/cli (verified) |
| GitLab MCP server | ~70 tools, MR review tools only from GitLab 18.3–19.5, no draft notes. Too new for self-managed. | docs.gitlab.com MCP tools (verified) |
| `gitlab` Rust crate | MIT/Apache, 0.1904.0, active; discussions yes, **no draft notes**, no login. | crates.io, rust-gitlab tree (verified) |
| VS Code GitLab Workflow | MIT, v7.2.1. Reference implementation of MR review comments; its queries and position code can be ported. | gitlab.com (verified licence; source not read) |
| JetBrains GitLab plugin | Apache-2.0, in intellij-community `plugins/gitlab`. Reference for the review flow (start review, pending comments, submit with state, resolve, version selector). | Directory verified; source not read |
| Peer Spec today | No HTTP client in any crate. Anchors are UTF-8 byte ranges plus evidence (`anchors.rs`), reader spans have byte ranges (`domain.rs` `SourceSpan`), `similar` line diff exists (`source_diff.rs`), git runs as a subprocess under policy (`repository/`), Windows credential store exists, macOS is a stub. Optional capability pattern: collaboration on/off switch (`collaboration.rs`, `IntegrationSwitchRow.tsx`). Schema version 27. | Code |

Answer to "there is probably code we can reuse": **yes for transport and login, no for the review logic.** glab does
everything network- and credential-related that we would otherwise write and get approved (HTTP client, TLS, OAuth,
keychain on three OSes, self-managed hosts, pagination). No library implements "Markdown block ↔ GitLab diff
position"; that part is ours, ported from the VS Code extension's position code where it applies.

## 3. Shape: a plugin installed from a file

**Decided by the user (2026-10-13, prototype comment):** GitLab review is installed like a plugin and is **not
included in the Peer Spec executable**. Option C below, with glab as the plugin's transport.

- **Plugin program.** `peer-spec-gitlab` is a separate Rust binary (its own crate in this repository, released as its
  own per-OS package: `peer-spec-gitlab-<version>-<os>-<arch>.zip` with a `plugin.toml` manifest). It holds all GitLab
  knowledge: API paths, JSON shapes, diff positions, draft notes, version detection. It reaches GitLab only by running
  `glab api --hostname <host> …`, so neither program stores or sees a token.
- **Plugin host in the core.** Peer Spec gains a small, provider-neutral *code review* host: install from a file
  (verify the manifest, protocol version and SHA-256, show them, copy into the data directory), enable or disable,
  uninstall, start the plugin process on demand and stop it when idle, and speak **plugin protocol 1** (JSON-RPC over
  stdin/stdout, the same pattern as the Codex app-server). With no plugin installed this code is inert and the
  interface shows no merge-request UI at all.
- **What stays in the core.** Everything about documents, so rules have one owner: block ↔ line range, mapping a
  thread across versions, outdated detection, pending-review state, refresh scheduling, change notices, the link
  from a GitLab thread to a local agent discussion. The plugin answers in host-neutral terms (files at revisions,
  threads with a path, revision and line range, notes, states); the core never parses GitLab JSON.
- **Protocol 1 (sketch).** `initialize` (versions, capabilities such as pending reviews and request-changes),
  `hosts.list`, `repository.match` (remote URLs → host project), `reviews.list` (filter), `review.get` (versions, files),
  `file.read` (path, revision), `threads.list`, `thread.create` (path, revision, line range, side, body, pending),
  `note.reply`, `thread.set_resolved`, `review.submit` (summary, state), `review.approve`, `review.discard`. Errors are
  typed (not installed, glab missing, not signed in, forbidden, not found, stale version, rate limited).
- **Trust.** Local trust model: the user installs the file deliberately; the dialog shows publisher, version, checksum
  and what the plugin does. Signed packages are a later option (Q9). The plugin runs with the user's rights, like glab.
- **Host-neutral by design (user, 2026-10-13).** The core, protocol and screens speak of *pull requests*, *threads*,
  *pending reviews* and *revisions*; nothing in them names GitLab. A plugin declares its host's terms and abilities in
  `initialize`, and the screens follow:

  | | GitLab | GitHub | Bitbucket |
  |---|---|---|---|
  | Navigator and list wording | merge request, `!482` | pull request, `#123` | pull request, `#57` |
  | Login and network | `glab api` | `gh api` | no official CLI: the plugin keeps an API token in the OS keychain |
  | Pending review, submitted at once | draft notes + bulk publish | pending review + submit | to be checked (Cloud and Data Center differ) |
  | Resolve a thread | yes | yes (GraphQL) | to be checked |
  | Approve / request changes | yes / yes (newer versions) | yes / yes | yes / yes |
  | Comment outside changed lines | file comment (spike) | file comment (`subject_type=file`) | to be checked |

  Where a host lacks an ability, the matching control is absent (no disabled clutter). The navigator entry reads
  *Pull requests* (the common term), or *Merge requests* when only GitLab is installed; rows keep the host's own
  numbering. Several plugins can be installed at once and their requests share one list.
- **Familiar layout.** The screens follow the IntelliJ pattern: a list with *waiting for my review / mine / assigned*,
  a details view with the file list, the file with comments in the margin, a pending review submitted at once with a
  state, resolve, and a version selector.

| Option | What the user installs | Cost | Status |
|---|---|---|---|
| A. Built into Peer Spec, off by default, runs glab | glab | Smallest | Rejected: GitLab code would ship in every build |
| B. Built in, own HTTP client and token storage | nothing | Login screens, OAuth, TLS, new dependencies | Rejected |
| **C. Plugin program installed from a file, runs glab** | the plugin package and glab | Protocol, packaging, install/uninstall, plugin release | **Chosen** |

## 4. User experience

The prototype shows each screen; this section names the decisions behind them.

**Way in.** A **Merge requests** row under Home in the navigator (badge = MRs waiting for your review + MRs of yours
with new comments; shortcut Ctrl+Shift+M). It opens a page with three tabs: *Waiting for my review*, *My merge
requests*, *Assigned to me*, filtered by default to MRs that change specification files. Each row shows title,
project, author, age, how many specification files changed, unresolved threads, your review state and pipeline.
The entry is global rather than per project, because MRs you review often belong to
projects you have not opened in Peer Spec. Each project header in the navigator also shows its own MR count, and
clicking it opens the same page filtered to that project; the page has a project filter too. Pasting an MR link
anywhere (page, Ctrl+K) opens it. A specification you own whose branch has an open MR shows an
`!471` tag in the navigator and an MR chip in the document bar.

**Reviewing someone else's MR.** Opening an MR shows its Overview (description, branches, version, unresolved
threads, your review, approvals, file list, overview comments). Each changed specification file is a tab in the
document bar with `+48 −9` and its unresolved count. A file opens as the normal rendered reader, read-only, at the
MR's latest version, with change bars in the left margin (green added, amber changed), a *Whole file / Changes* switch
that folds unchanged runs, and a version selector. Thread pins sit in the right margin as author avatars; pending
comments of yours are dashed. The right panel becomes **Threads on !482**: your pending comments, unresolved, then
resolved and outdated. Opening a thread shows its notes, Resolve/Reopen, Open on GitLab, and a reply composer with
*Reply now* and *Add to review*.

**Commenting — one model in Read and Source (user, 2026-10-13).** Host comments belong to source lines (GitLab,
GitHub and Bitbucket all anchor diff comments to one line or a line range), never to a word. Both views of a pull
request file, and of your own specification, therefore work the same way:

- *Start a comment:* a `+` appears in the left gutter on hover, beside a block in Read and beside a line number in
  Source; or press C and click a block or line (shift-click for a range). The word and selection modes of SPEC-015
  are not offered for host comments.
- *Write it:* the same inline composer opens under the target, naming the line range and version, with *Comment now*
  and *Add to review*. If the lines did not change, it says GitLab will show the comment on the file.
- *See threads:* each thread is the same compact card under the last line of its range (in Read: under its block),
  with author, state, line range, reply count and first sentence; an open thread marks its lines with a bar. Pending
  comments are dashed cards. The Threads panel lists all of them and holds the full conversation.
- *How many show inline:* by default unresolved threads show as cards and resolved or outdated ones collapse to an
  author avatar in the left gutter; clicking it opens that card, and the card's × puts it back. A *Comments* menu in
  the document bar switches between *All comments*, *Unresolved comments* and *Gutter icons only*, remembered per
  user. This follows JetBrains' review mode, where gutter icons show or hide each comment (IntelliJ help, "Work with
  GitLab merge requests", 2025.2); which threads IntelliJ expands by default in its diff viewer is not documented.
- *Change marks:* Read shows added blocks with a green bar and faint tint, changed blocks with an amber bar and the
  changed words marked, plus a small legend; Source shows diff signs and line backgrounds.

Both views read the same threads from the core, so a comment written in one appears in the other at once. A review
bar at the bottom shows *Your review · N pending* with Discard, Approve and **Submit review**, which opens: summary,
then *Comment / Approve / Request changes*.

**Your own MR.** The Discussions panel of your specification gains a source switch *All · Local · !471*. GitLab
threads are placed on your working copy (mapped from the MR version they were written on) with an `!471` tag, and
behave like discussions: reply, resolve, open on GitLab, and **Ask agent to address**, which starts an ordinary local
agent edit with the comment as the request. Nothing is posted to GitLab automatically; you reply when you have pushed.

**Settings › Plugins.** Empty until a plugin is installed: *Install from file…* opens the package, shows publisher,
version, checksum, compatibility and what the plugin will do, finds glab on PATH (or *Choose…*) with its version and
signed-in hosts (`glab auth status`), and installs. Installed, the page offers turn off, update from file and
uninstall. Signing in
to another host is done with `glab auth login --hostname <host>`; the page shows the command. It also shows which
projects map to which GitLab project (from each repository's remotes) and the list refresh interval.

## 5. Core design sketch

New core module `code_review` (provider-neutral types, plugin host and protocol client), a separate crate
`crates/peer-spec-gitlab` (the plugin binary: GitLab knowledge and the glab runner), a desktop
`commands/code_review.rs` plus `ipc/codeReview.ts`, and feature area `desktop/src/features/merge-requests/`.

- **glab runner (in the plugin).** `glab api` with an explicit `--hostname`, argument vector (no shell), JSON bodies (`-F` with JSON
  values; nested `position` objects to be confirmed in the spike), bounded timeout and output size, its own execution lane (not the interactive lane), cancellable
  through `operations`. Errors map to typed failures: glab missing, not signed in to host, forbidden, not found,
  conflict (stale version), rate limited (with retry-after), GitLab error text.
- **Project link.** A repository's remote URLs (new read in `repository`) are matched to a signed-in host and
  resolved to a GitLab project id. Remote-only MRs (opened from a link, project not on disk) are supported: files are
  fetched through the API, never by checking out a branch.
- **Review snapshot.** For an open MR the core reads the latest version (`base`, `start`, `head` SHAs) and the raw
  bytes of each changed Markdown file at head and base, stores them as immutable objects (existing object store),
  and renders head with the existing reader. Snapshots are read-only: no agent edits, no acceptance.
- **Block → GitLab position.** The comment target resolves to a byte range (existing `resolve_rendered_selection`),
  then to a 1-based line range in head. A line diff base→head (`similar`) classifies each line as added or unchanged
  and gives its old line. Rule: if the range intersects a hunk, post a `text` position on the range (`line_range` for
  more than one line); else post a file-level comment quoting the lines (exact fallback chosen after the spike, Q4).
- **GitLab thread → block.** A thread's position names a version and line(s). If the version is the shown head, the
  lines map to a byte range directly. Otherwise the core maps the lines through the diff between that version's file
  and the shown file; lines that no longer exist make the thread *outdated* (listed with its quote, never placed
  elsewhere). For your own MR the same mapping goes from MR head to your working copy bytes.
- **Pending review.** Draft notes are the store (durable on GitLab, visible in GitLab's own UI as pending). The core
  feature-detects the draft notes API per host and falls back to immediate posting with a clear label. Unsent composer
  text uses the existing durable draft mechanism.
- **State and refresh.** Threads and MR lists are a cache, refreshed when opened, on window focus, every 60 s while an
  MR is open and every 5 min for the list, using conditional requests where GitLab supports them; nothing runs while
  the integration is off. Change notices go through the existing change feed.
- **Persistence.** Installed plugins live in the data directory (`plugins/<id>/<version>/`, manifest and checksum).
  Schema 27 → 28 with a transactional upgrade: plugin settings (enabled, glab path, refresh),
  project ↔ GitLab project links, and the link between a GitLab thread and a local agent discussion it started. Older
  builds cannot open the upgraded store. Cached MR data may live in the object store or memory, not new tables (Q6).
- **Safety.** Comment bodies from GitLab are untrusted content rendered through the renderer's message path. GitLab
  content never starts an agent; "Ask agent to address" is an explicit action that passes the comment as quoted data.
  Peer Spec never reads glab's token or config file. Agents keep their current sandbox (no keychain).

## 6. Delivery increments (proposed)

| # | Increment | Proves |
|---|---|---|
| 0 | Spike: glab runner + positions on gitlab.com and the self-managed instance: added, unchanged-in-hunk, outside hunk, multi-line, draft notes, bulk publish with `reviewer_state` | The API rules in section 5 |
| 1 | Plugin package format, protocol 1, plugin host (install from file, enable, uninstall, start/stop), Settings › Plugins, glab detection, host list, project links | Installable, not built in |
| 2 | Merge requests page, paste link, MR overview, file tabs, read-only rendered snapshot with change bars | Obvious way in |
| 3 | Threads panel and pins for someone else's MR: read, reply, resolve, outdated | Seeing discussions per block |
| 4 | Comment on a block, pending review, submit with state, approve | Writing review comments |
| 5 | Own MR: threads on the working copy, source switch, Ask agent to address | Comments on my MRs |
| 6 | Docs, e2e scenarios with a fake glab (like fake-codex) | Repeatable validation |

## 7. Validation approach

Rust unit tests for position building and thread placement (pure functions over bytes and diffs), a fake `glab`
executable for core integration tests and Tauri e2e scenarios (no network), and one deliberate, manual run against a
real MR (approved per run, like real provider probes).

## 8. Risks

- GitLab may refuse positions outside hunks, so comments on untouched paragraphs become file comments (visible, but
  not inline in GitLab's diff). The spike decides how they look.
- glab output and flags can change between versions; the runner checks the version at setup and the core parses JSON
  from GitLab's API, not glab's own formatting.
- Self-managed versions vary (draft notes, `reviewer_state`); feature detection per host.
- Line mapping across versions can misplace a thread when a block is rewritten; the rule prefers *outdated* over a
  guess.
- Renderer protocol changes (line-range hover label, avatar pins with a GitLab source) touch the frame boundary
  (SPEC-008 D37).

## 9. Decisions for the user

| ID | Question | Proposed default |
|---|---|---|
| Q1 | ~~Plugin or built in?~~ Decided: plugin installed from a file (section 3). Use glab inside the plugin for login and network access? | Yes. |
| Q2 | Pending comments: stored as GitLab draft notes (also visible as pending in GitLab's web UI), with *Comment now* for single comments? | Yes. |
| Q3 | Merge requests list: show only MRs that change specification files by default (`.specs/**` and Markdown), with a switch for all? | Yes. |
| Q4 | Comment on a paragraph that did not change: post it on the file with the lines quoted, or block it and explain? | Post on the file, with the warning in the composer. |
| Q5 | Own MR: put GitLab threads into the same Discussions panel with a source switch, rather than a separate panel? | Same panel. |
| Q6 | Keep MR data as a refreshable cache (no new tables beyond settings and links)? | Yes. |
| Q7 | Self-managed GitLab version to support as the minimum (draft notes availability)? | Ask: which version does your company instance run? |
| Q8 | Wording: *Pull requests* for the navigator entry (*Merge requests* when only GitLab is installed)? | Yes. Spec folder renamed to `SPEC-017-code-review`. |
| Q9 | Should Peer Spec only install signed plugin packages, or accept any package after showing its checksum? | Accept after showing the checksum (your own laptop); add signing when plugins are shared outside your team. |
