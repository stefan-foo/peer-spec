# Collaboration

In the Tauri app, **Settings → General → Collaboration** has an **Enable collaboration** switch
and **Your name**.
It is off for a fresh installation and works without Codex or another configured agent. Its info
icon opens the app's accessible help popover. The section shows Off, Ready, Active, Turning off,
or a visible failure. Sharing a specification and joining one are described under
[Sharing and joining](#sharing-and-joining) below.

Enabling saves the choice and makes the capability ready. It starts no session, listener,
discovery browser, connection or provider. Restart keeps the choice and starts idle. Turning it
off fences callbacks and stops registered hosting, joined connections, discovery and retries.
Re-enabling never restarts those resources. Local copies, history, drafts, source recovery and
your collaboration key remain available.

A failed preference commit leaves the runtime off with an error; the previously committed
choice may still be read after restart. Retry the setting before restarting. Missing or invalid
stored state is a typed failure, never treated as a fresh default.
The Retry button repeats the original choice, including a failed turn-off whose switch now
shows Off.

Schema 17 upgrades schema 16 transactionally and preserves local data. Older builds cannot open
the upgraded store. Copying/restoring an installation is not a supported authority resume.

Others recognise you by your collaboration key, not by your name. The first Share or Join
creates it as the owner-only file `user-key` in the data directory (`~/.peerspec` by default),
on Windows and macOS alike; agents are denied reading it. Both apps on a Mac that use the same
data directory are the same person. Copying the file to another computer makes that computer
you as well, but only one of them can be connected to a session at a time: a new connection
replaces the other. Removing the file makes you a new person whom hosts admit again. Builds
before 2026-10-13 kept the key in Windows Credential Manager; that key is not carried over, so
hosts see your name with a new key and you pair again once.

The SQLite known-people/known-hosts adapters are bounded to 1,000 entries each and borrow the
owning security transaction. Durable session admission, membership and the independent restore
fence remain P0/P2 integration work; these tables alone do not authorize restored sessions.

## Sharing and joining

With Collaboration on, up to five people (the host and four guests) work in one specification
over the local network (SPEC-009 revision 2026-10-10). Nothing is shared, searched or announced
until someone chooses it. A window with Collaboration off, and a specification that is neither
shared nor joined, shows no sharing controls.

**Your name** (Settings → General → Collaboration) is what the others see in the people list and
as the author of your messages. Until you choose one the field suggests your operating-system
user name; the Share and Join dialogs use the same name and save it.

**Share.** A specification with Collaboration on has a **Share** button immediately to the right of
the title-bar search field. It opens **Share "‹specification›"**:

- Before the first share: **Your name**, **General access** (`Only people with access` or
  `Anyone nearby can ask to join`), **Join mode** (Secured by default, or Open; the info icon
  explains the code), **Apply agent edits automatically** (on by default), **Include existing
  discussions**, and **Start sharing**.
- While shared: **People with access** (you as Owner, then each person with a Viewer, Commenter
  or Editor role, a connected dot, the file they have open, and **Remove**), **Asking to join**
  (the person's name, their key fingerprint, the warning `Not the device you know as ‹name›`
  when another device uses a known name, **Show code**, the code with `Do these codes match?`,
  a role, **Admit** and **Decline**), **General access**, the fixed Join mode, **Apply agent
  edits automatically**, **Copy invite link** (valid for 10 minutes and one device) and **Stop
  sharing**, which asks first. In a Secured share **Admit** is available only after **Show
  code**.
- A share that was active when the app closed, or Collaboration turned off, is **paused**: the
  dialog offers **Resume sharing** and **Stop sharing**; nothing resumes by itself.

While a specification is shared its title bar shows an avatar row (initials in the person's colour, a dot for people
connected now, greyed for people who are not; the tooltip reads `‹Name› · viewing ‹file›`) after the Share button; it
lists the people with access, those connected first, and you alone only while nobody else has access. In a joined
specification you come last, without a dot. The row overlaps its circles like a discussion's participants. Clicking an avatar opens a
small popover with the person's full name, the file they view and their checkout. A person has one colour
and their own initials everywhere (title bar, people popover, Share dialog, discussion participants,
transcript), on every device; you are shown under your own name, never as "You". In narrower
windows the Share button keeps its icon, then the avatar row leaves.

**Join.** **File → Join shared specification…** (Ctrl+Shift+J, Cmd+Shift+J), the command palette
and Home (with Collaboration on) open **Join a shared specification**: **Your name**, the shares
found **Nearby** (searched only while the dialog is open) and **Join with link**. A join shows
Connecting, `Check that ‹host› sees the same code: 123 456` with **Codes differ** (cancels),
`Waiting for ‹host› to admit you…`, then opens the specification. A failed join says whether the
host could not be reached, its key changed, it declined or the request expired.

A joined specification is an ordinary specification in the navigator whose files only the host
changes. Its title bar shows one control with the host, the link state while it is not Connected
(Connecting…, Reconnecting…, Paused, Left, Sharing ended) and the other people. It opens a popover
with `Shared by ‹host›` and the link state, the people with their role and the file each views,
and **Reconnect** and **Leave** where the link state offers them. **Reconnect** is also a button
beside the control while the link is paused or you left. A Viewer reads: the composers and the
new-discussion controls are replaced by a short note.

**Discussions.** A message shows its author: `You`, `‹Name›`, `Agent` for your own agent and
`‹Name›'s agent` for another person's. In a joined
specification a message shows **Sending…** until the host confirms it and **Not sent** if the host
refused it; **Retry** under the messages sends your own refused message again. When the host only
could not store it right now (for example its storage was unavailable), the message stays
**Sending…** and is sent again on its own after a short wait. Only the host deletes the
discussions of a shared specification: a joined specification offers Delete only for your own
**Only me** discussions, which never left your device (the core reports it per discussion as
`may_delete`).

**Agent edits.** An Editor's agent suggestion in a joined specification goes to the host when it
is accepted, with every file it changed, added or deleted (a rename is a deletion and an
addition). The host checks each file against its own: a changed or deleted file must still be the
version the agent read, and an added file must not exist yet. If any file fails, the whole
suggestion is refused as out of date and the agent runs again on the latest version; nothing is
applied in part. With **Apply agent edits automatically** off it waits in the host's review. Only
the host reverts an applied suggestion; a joined specification offers no Revert. Both sides need
this version of Peer Spec.

**Same code for everyone's agents.** The specification files are the host's, so they are the same
for everyone; the code each person's agents read comes from their own checkout. The host shares
its repository's identity (its root commit, never a remote URL or path). Everyone's branch, commit
and whether they have uncommitted code changes travel with their presence and are never stored.
Avatar tooltips add `‹branch› @‹commit›` and `uncommitted code changes`. In the people rows a
checkout on another commit than the host's says how far it is, for example `feature/x · 2 commits
ahead`, `main · 1 commit behind` or `main · 2 ahead, 1 behind`, counted by Git in your own
repository (the host's project, or your linked checkout); when your repository does not have one
of the commits, the histories are unrelated or you have no linked checkout it says `different
commit`, and `same as host` when the commits are equal. When people's code
differs, a warning under the title bar names who is on what, for example `Different code: Ana is
on feature/x @abc1234 · you are on main @def5678`, with an info icon explaining why; nothing is
blocked. Code matches when the commits are equal, whatever the branch names (a new branch from
`dev` with no commits of its own matches `dev`); uncommitted changes count only outside the
project's specification roots, so editing specification files never warns. In a joined
specification the navigator footer shows **Link your checkout…** (your local projects of the same
repository first, then **Choose folder…**); once linked it shows the checkout's branch, and its
menu shows the path with **Unlink**. A different repository is refused, and so is a folder that is
not the checkout of a local project you trust: add it as a project and trust it first. Your agents
then read the linked checkout as their read-only code; without a link they read no code. They stop
when that project is no longer trusted or is closed, as for the project itself. The state is read off
the agent lanes, at most every 10 seconds and after file changes.

**Another person's code.** Each other person's row whose branch or commit is known has a **…**
menu at its end (shown on hover and keyboard focus; a right-click on the row opens it too), and
their avatar's popover has the same menu beside the name:

- **Open ‹branch› in new worktree…** fetches first when your repository has a remote (with
  progress and **Cancel**), then opens the Git dialog's worktree sheet on the ref at their commit
  (your local branch or the remote's), or on their commit itself when your repository has it
  without such a branch. Your current checkout and its uncommitted work are never touched. A
  person on a detached HEAD has **Open commit in detached worktree…** instead, offered only when
  your repository already holds the commit (no fetch can name it).
- **Switch to ‹branch›** fetches the same way and switches your checkout. It is disabled with the
  reason while you have uncommitted changes, an agent is working in the checkout, you are already
  on the branch, another worktree has it, or they are not on a branch.
- **Copy branch name** and **Copy commit hash** (the full hash; the row shows the short summary).

Before anything runs, the menu says what cannot work: an untrusted project (trust it first), a
specification outside a project or Git, their commit missing from a repository with no remote, or a
detached commit your repository lacks. Whether their branch was on the remote is known from your last
fetch, without network: when it was not, Open and Switch say "Their branch is not on the remote" and
still try, and when the fetch finds neither their branch nor their commit the action stops with
"Their branch isn't on the remote. Ask them to push it." Opening or reading the menu never touches
the network; only the chosen action fetches. Every failure shows the reason. A worktree that opens is
shown as from the Git dialog.

As a guest, the menu is in the rows of the joined specification's popover and acts on your linked
checkout, through the trusted project it was linked with. Without a linked checkout it offers
**Link your checkout…** (choose the folder, as in the navigator footer); a checkout linked by an
older version, or whose project was closed or folder replaced, is linked again the same way. When
the host shares no repository nothing can be checked out, and the menu says so.

The interface holds no sharing rules: roles, access, codes, presence, code context and message
states are the core's. The title bar reports the file you have open so the others' avatars can
show it.

Validation: from `desktop/`, `npx vitest run src/features/collaboration src/features/settings
src/features/discussions`; `pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib` (commands and
bindings); code context: `pwsh scripts/test-core.ps1 -p peer-spec-core collaboration repository
storage`; another person's code: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- person_code
commit_ code_context a_guest_acts` and, from `desktop/`, `npx vitest run src/features/collaboration
src/features/repositories`; agent edits with entry kinds: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib --
collaboration::hosting collaboration::replica`; on screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs
share share-join` (the second needs two apps on one computer and the host's listener allowed by
the firewall).

Validation of the settings switch: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- storage collaboration change_feed
wire`; `pwsh scripts/test-core.ps1 -p peer-spec-core --test baseline_store`; in `desktop/`,
`npx vitest run src/features/settings`, `npm run typecheck`, `npm run lint`. Native Swift Settings
adoption and real app visual checks are tracked in SPEC-008's mac-session record, section 35.

## Join requests, joining and presence (desktop)

**Join requests.** While requests are pending the Share button takes the accent tint and shows its
icon and the number of people asking, in place of the word Share; its tooltip reads `‹Name› is asking to join` (or `‹Name› and n others`). The main part of the
split button opens the people popover, which lists the requests, the people with their role and
open file, and **Copy invite link**. A Secured request shows its code in the popover, and
**Admit** is enabled once that code is on screen. Each request raises one toast, with **Review**
(opens the popover) and **Close**; it leaves with the request or after 12 seconds. While the
window is not focused, a new request requests taskbar attention. A specification you are not
viewing gets a dot on its navigator row, and Home lists the request under **Needs you**.

**Joining.** The Join dialog lists nearby shares first, then the invite link, then **Your name**;
it searches for nearby shares only while it is open. Closing the dialog during a join keeps the
join running: the title bar shows a short status that reads `Connecting to ‹Host›…`, then
`Waiting for ‹Host›` and the code to compare (the tooltip says it in full), with **Cancel**. A failed join stays in the chip until
**Dismiss**.

**Presence.** The avatar row, the Share dialog, the people popover and a discussion's participants
show who is connected and which file each person has open. Presence is read from memory and
updates when it changes; an open file may take about a second to appear. A peer that vanishes
without leaving disappears within about 6 seconds, and one that leaves or disconnects disappears
at once.

**Cooking and typing.** In a shared discussion, while another person's agent works on a turn, a
grey line under the transcript reads "‹Name›'s agent is cooking… 12 s" and counts up on your
device; while that agent waits for its owner's answer it reads "‹Name›'s agent is waiting for
‹Name›". The line leaves when the turn ends and its answer arrives. While someone writes a reply,
"‹Name› is typing…" shows; it leaves about 5 seconds after they stop or when they send. Only the
fact of a turn, its discussion and its age travel, and typing carries no text. Nothing is shown for
discussions that are not shared, and a peer on an older build neither sends nor receives either
line.

**Talking to another person's agent.** Which agent a message asks and the owner's outcome
(approved, declined, steered) travel between builds that both support it (capability
`agent-requests`); the shared history itself is unchanged, so older builds keep reading it. The
host refuses a message for an agent its owner has not brought into that discussion, accepts an
outcome only from the agent's owner and sends outcomes to the others when they change and when
they reconnect. A host or guest on an older build never sees either: a message to another person's
agent sent to an older host goes as a plain message, and an outcome is not sent. Requests concern
shared discussions only; a private discussion is never shared, so nobody can ask an agent there. See
[Discussions](discussions.md#talking-to-another-persons-agent).

Validation: from `desktop/`, `npx vitest run src/features/collaboration src/features/home`;
`npx vitest run src/features/discussions/peerActivityModel.test.ts src/features/composer/typingReport.test.ts`;
`pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- collaboration::`; on screen, after
`pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs share share-join`.

## Native macOS settings

Native Settings → Collaboration exposes the existing core capability independently of provider
configuration. The switch, typed status, visible failures and info popover work without Codex;
enabling only saves the capability and starts no listener, discovery or session. Restart retains
the choice and stays idle. Share/Join UI remains unavailable in the native app.

Focused native check: `scripts/test-native-storage.sh --collaboration-only` after
`scripts/build-app.sh`.
