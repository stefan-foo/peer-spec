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

Copying/restoring an installation is not a supported authority resume.

Others recognise you by your collaboration key, not by your name. The first Share or Join
creates it as the owner-only file `user-key` in the data directory (`~/.peerspec` by default),
on Windows and macOS alike; agents are denied reading it. Copying the file to another computer makes that computer
you as well, but only one of them can be connected to a session at a time: a new connection
replaces the other. Removing the file makes you a new person whom hosts admit again. Builds
before 2026-10-13 kept the key in Windows Credential Manager; that key is not carried over, so
hosts see your name with a new key and you pair again once.

The host saves a first-time guest’s identity, role and session membership together before
confirming admission. Recognising a guest from another specification still requires checking
their access to the specification being shared.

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

The host checks each new peer change against the role stored for that specification and session
when it writes the change. After a downgrade or removal, an earlier connection cannot keep its
previous editing rights. A first-time guest gets access after the host saves the admission.
Stopping a share ends its authority to accept changes while peers receive the final session event.
If **Stop sharing** reports a storage error, the host still closes its listeners. Retry after
storage is available so the host can save the end of the session. Removing a guest stops new
access. Files and messages that have already reached their device can remain in its local copy.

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
applied in part. A suggestion that adds or changes an agent instruction file (`AGENTS.md`,
`CLAUDE.md` and their local overrides, in any folder) or anything in `.agents`, `.claude`, `.codex`
or `.opencode` is refused whole: the host's own agents would load it as trusted instructions.
With **Apply agent edits automatically** off it waits in the host's review. Only
the host reverts an applied suggestion; a joined specification offers no Undo. Both sides need
this version of PeerSpec.

**Agent edits in a shared specification.** The host's agent edits the specification in place. When its turn ends every guest gets the changed files at
once, and the host's Undo reaches them the same way. A guest's agent never edits a joined
specification in place. It works in its own copy and sends its change to the host at the end of the turn. The
host's **Apply agent edits automatically** and the checks above decide it. Edits the host's app
writes while the host's agent works (a guest's edit, an accepted suggestion, the host's own typing)
stay out of that agent's change and its Undo, unless the agent had already changed the same file. A request from a guest that the host's agent takes
always runs in Ask on the host's computer, whatever the discussion's mode (Full access or Auto review),
so the host answers its commands. Focused validation: `node scripts/e2e/run.mjs people-in-place`.

**Same workspace for everyone's agents.** The specification files are the host's, so they are the same
for everyone; each person's agents read their own workspace. The host shares
its repository's identity (its root commit, never a remote URL or path). Everyone's branch, commit
and whether they have uncommitted workspace changes travel with their presence and are never stored.
Avatar tooltips add `‹branch› @‹commit›` and `uncommitted workspace changes`. In the people rows a
checkout on another commit than the host's says how far it is, for example `feature/x · 2 commits
ahead`, `main · 1 commit behind` or `main · 2 ahead, 1 behind`, counted by Git in your own
repository (the host's project, or your linked checkout); when your repository does not have one
of the commits, the histories are unrelated or you have no linked checkout it says `different
commit`, and `same as host` when the commits are equal. When people's workspaces
differ, a warning icon appears beside the people in the top bar and discussion header, including
expanded and detached chats. Hover or activate it for the complete status, for example
`Different workspaces: Ana is on feature/x @abc1234 · you are on main @def5678`, and why it
matters. The warning takes no document space, and nothing is blocked. Workspaces match when the
commits are equal, whatever the branch names (a new branch from
`dev` with no commits of its own matches `dev`); uncommitted changes count only outside the
project's specification roots, so editing specification files never warns.

**Your checkout of a joined specification.** A guest's checkout is found by repository identity:
when exactly one trusted local project has the host's repository, the app links it by itself and
your agents read it as their read-only workspace. The navigator footer shows its branch (or `Detached ·
abc1234`), and its menu shows the folder, **Use ‹project›** for your other checkouts of the same
repository, and **Add your checkout…**. Without one the footer says why and offers the fix: **No
checkout** (**Add your checkout…** opens Add project), **Checkout not trusted** (**Trust
‹project›**), or **Choose checkout** when several trusted projects qualify. A folder of another
repository, or one that is not a trusted local project, is never linked. Without a checkout your
agents have no workspace. They stop when that project is no longer trusted or is closed, as for the
project itself. The state is read off the agent lanes, at most every 10 seconds and after file
changes; nothing runs Git when a menu opens.

**Your copy of the shared specification is read only.** When your checkout also holds the host's
specification folder (a local specification with the same folder name inside the linked checkout),
that local copy shows **Read only** in the document bar, with a tooltip naming the host. Its agent
edits are unavailable ("This copy of a shared specification is read only") and accepting or
applying a suggestion there is refused: suggest the change in the shared specification instead. Git
operations and edits outside PeerSpec are not blocked.

**Match another person's version.** On a guest whose commit differs from the host's, the
workspace icon’s popover in the main window has a **Match ‹host›'s version** split button; its arrow lists every way.
Each other person's row whose branch or commit is known also has a **…** menu at its end (shown on
hover and keyboard focus; a right-click on the row opens it too), and their avatar's popover has the
same menu beside the name. The ways, in order:

- **Use your worktree ‹name›**: a worktree of yours already on their commit, or one that has their
  branch checked out (then moved forward to their commit). It is opened as a project when it is not
  one yet; on a guest it becomes the checkout your agents read.
- **Switch to ‹branch›**: switches your current checkout. **Update your ‹branch›** instead when you
  are on a branch of their branch's name: it moves it forward to their commit (never a merge; a
  branch with commits of its own is refused).
- **Open ‹branch› in new worktree** (or **Open ‹commit› in new worktree** for a detached HEAD):
  never touches your current checkout. It creates a worktree on the branch at their commit, or a
  detached copy when that branch name is already taken here, or on the commit itself.
- **Copy branch name** and **Copy commit hash** (the full hash).

The default is the first available of: an existing worktree; on a guest, Switch or Update when your
checkout has no uncommitted workspace changes and no agent is working in it; a new worktree. On the host
a new worktree is always the default, because the host's branch is what everyone in the shared
specification reads (Switch says so in its tooltip). Uncommitted changes inside the specification
folders never decide it: before Git runs, the flow asks which of them would come along. Those whose
files are the same in both commits come along and the confirmation says so; any that their version
changes stop the flow ("Your uncommitted changes to ‹file› differ in their version. Commit them
first, or open their version in a new worktree."). Nothing is stashed, reset or overwritten.

The chosen way runs with progress and **Cancel**. It fetches only when your repository lacks their
commit or a branch at it and has a remote; when the fetch brings neither it stops with "Their
branch isn't on the remote. Ask them to push it." (or "Their latest commit isn't on the remote").
Every stop says what to do, and one that a new worktree avoids offers **Open in new worktree**.
When it succeeds the warning becomes "You're on feature/x, same as Ana." (with "in a worktree" and
**Show worktree** for a worktree) and **Switch back**, which switches back to your previous branch
or, on a guest that moved to a worktree, makes the previous checkout the one your agents read again.

Before anything runs, the menu says what cannot work: no checkout (with the fix, as in the
navigator footer), their commit missing from a repository with no remote, or a detached commit your
repository lacks. Whether their branch was on the remote is known from your last fetch, without
network: when it was not, the ways say "Their branch may not be pushed yet" and still try. Opening
or reading the menu never runs Git or touches the network. When the host shares no repository the
menu says so.

The interface holds no sharing rules: roles, access, codes, presence, code context and message
states are the core's. The title bar reports the file you have open so the others' avatars can
show it.

**Attachments in shared discussions.** The files the host attaches to a message reach everyone who
joined: the `attachments` handshake adds notes beside the shared history (name, type, size, image
size and digest per file, in order), sent after the batch that posts the message and again when a
member reconnects. The bytes stay on the host until a guest first opens, previews or saves the file;
the guest then fetches it over the object connection (up to 20 MB, above the 16 MB of source files),
checks it against the digest and size of the message's record and keeps it. The host serves only
files of messages it shared: never an owner-only discussion, a draft, or another digest. A peer
without the handshake sees the message text only. Guests do not send attachments yet: the paperclip
is unavailable in a shared discussion you joined (`AttachmentsUnavailableReason::JoinedSharedDiscussion`),
and a discussion visible only to you takes files for your agent as usual. When the host is not
connected an unopened file answers "unavailable" (`WorkbenchError::Unavailable`, retry later); one the
host no longer serves is `NotFound`. The one exception is a design request's pictures: with the
`design` handshake a guest uploads them over the object connection before the message is sent, and
the host keeps only pictures that match their digest and are PNG or JPEG images within the design
picture limits (see [Designs](design.md#shared-specifications)). Design requests in a shared discussion follow the same roles and handshake rules, including Viewers and members without `design`.

Validation: from `desktop/`, `npx vitest run src/features/collaboration src/features/settings
src/features/discussions`; `pwsh scripts/test-core.ps1 -p peer-spec-desktop --lib` (commands and
bindings); code context: `pwsh scripts/test-core.ps1 -p peer-spec-core collaboration repository
storage`; your checkout, matching and the read-only copy: `pwsh scripts/test-core.ps1 -p
peer-spec-core --lib -- local_code code_context checkout repository collaboration::replica
collaboration::hosting review` and, from `desktop/`, `npx vitest run src/features/collaboration
src/features/repositories`; on screen, after `pwsh scripts/run-desktop.ps1 -BuildOnly`, `node
scripts/e2e/run.mjs share share-join match-version` (the last two need two apps on one computer and
the host's listener allowed by the firewall).

Validation of the settings switch: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- storage collaboration change_feed
wire`; `pwsh scripts/test-core.ps1 -p peer-spec-core --test baseline_store`; in `desktop/`,
`npx vitest run src/features/settings`, `npm run typecheck`, `npm run lint`.

## Join requests, joining and presence (desktop)

**Join requests.** While requests are pending the Share button takes the accent tint and shows its
icon and the number of people asking, in place of the word Share; its tooltip reads `‹Name› is asking to join` (or `‹Name› and n others`). The
button (the only Share control: no arrow and no menu; Join with link… is the Join command) opens the people popover, which lists the requests, the people with their role and
open file, and **Copy invite link**. A Secured request shows its code in the popover, and
**Admit** is enabled once that code is on screen. Each request raises one toast, with **Review**
(opens the popover) and **Close**; it leaves with the request or after 12 seconds. While the
window is not focused, a new request requests taskbar attention. A specification you are not
viewing gets a dot on its navigator row, and Home lists the request under **Needs you**.

**Joining.** The Join dialog lists nearby shares first, then the invite link, then **Your name**;
it searches for nearby shares only while it is open. Nearby lists on Home and in
the Join dialog exclude sessions hosted by this installation, including paused or ended sessions
still advertised nearby. A pasted own invitation is refused before any join starts: open the local
specification instead. Ownership uses the stored session or the invitation's host key, never a
display name. A failed automatic nearby join stays failed until dismissed or taken **Back**; Back
returns to the choices without starting it again. Retrying requires an explicit Join. Closing the dialog during a join keeps the
join running: the title bar shows a short status that reads `Connecting to ‹Host›…`, then
`Waiting for ‹Host›` and the code to compare (the tooltip says it in full), with **Cancel**. A failed join stays in the chip until
**Dismiss**.

Rejoining a retained session reopens its existing replica project, even if it was removed from the
navigator. Its specification, discussions and verified history are reused. The host confirms the
saved checkpoint by replaying that exact record once before sending newer events; the guest verifies
the replay before completing the join. Source files continue to arrive through the existing object
transfer. Admission or an open connection alone does not reopen the project. No local checkout of
the host's repository is required to receive and read the specification. Both devices need this
resume-confirmation behavior when there are no newer events. A changed history, revoked access or
cancellation does not reopen the removed project.

Focused core checks: `./scripts/test-core.sh -p peer-spec-core --lib collaboration::replica::join`
and `./scripts/test-core.sh -p peer-spec-core --lib collaboration::guest`.

**Presence.** The avatar row, the Share dialog, the people popover and a discussion's participants
show who is connected and which file each person has open. Presence is read from memory and
updates when it changes; an open file may take about a second to appear. A peer that vanishes
without leaving disappears within about 6 seconds, and one that leaves or disconnects disappears
at once.

**Cooking and typing.** In a shared discussion, while another person's agent works on a turn, the
transcript shows "‹Name›'s agent · Cooking · 0:12" where its answer will appear, styled like your
own agent's running line ("Cooking" shimmers, still with Reduce Motion) but with no steps to open;
the clock counts from the turn age the owner's device reports. While that agent waits for its
owner's answer, a grey line under the transcript reads "‹Name›'s agent is waiting for ‹Name›".
Both leave when the turn ends and its answer arrives. While someone writes a reply,
"‹Name› is typing…" shows; it leaves about 5 seconds after they stop or when they send. Only the
fact of a turn, its discussion and its age travel, and typing carries no text. Nothing is shown for
discussions that are not shared, and a peer on an older build neither sends nor receives either
line.

**Talking to another person's agent.** Which agent a message asks and the owner's outcome
(approved, declined, steered, or unfinished when the approved run failed or was stopped) travel as
notes beside the shared history, which the `agent-requests` handshake still negotiates. The host
refuses a message for an agent its owner has not brought into that discussion, accepts an outcome
only from the agent's owner and sends outcomes to the others when they change and when they
reconnect. Approve starts the agent only on the version of the message its owner read: if the author
corrected it meanwhile, the approval is refused and the owner reads the new text first. Which message an agent's answer replies to (`replies_to`) is part of the answer's own
record, carried by every host and guest with no handshake, so each reader sees "Replying to ‹name›"
under the right question; the host refuses a reply target on a person's message. Older builds are
not served (SPEC-020 D11): the answer's reply target and the unfinished outcome are kept in the
schema 33 store, which older builds cannot open. Requests concern shared discussions only; a private
discussion is never shared, so nobody can ask an agent there. See
[Discussions](discussions.md#talking-to-another-persons-agent).

**Excerpt replies and side chats (SPEC-033).** A message's excerpt replies travel with it: the host
writes them into the shared history right after the message (`ExcerptRepliesRecorded`), so every
participant sees the same quote cards and another person's agent never reads the message without
them. A guest's excerpt replies go to the host with its message; the host accepts only quotes of
messages of the same discussion that the session shares, and a quote of a message that never left
its device (a PeerSpec check) is left out. A side chat visible to everyone carries its link with
its first message (`SideChatLinked`) when its parent message is shared, so everyone sees it under
its parent. An Only me side chat, its excerpt and its link stay on the device, and nothing of an
unposted side chat is sent. These need protocol minor 1: a peer on an older build is refused when
connecting and the join fails with the host's incompatible-version refusal (SPEC-033 D19).
Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core excerpt_share`.

Validation: from `desktop/`, `npx vitest run src/features/collaboration src/features/home`;
`npx vitest run src/features/discussions/peerActivityModel.test.ts src/features/composer/typingReport.test.ts`;
`pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- collaboration:: agent::requests`; on screen, after
`pwsh scripts/run-desktop.ps1 -BuildOnly`, `node scripts/e2e/run.mjs share share-join`.

Workspace indicator validation: from `desktop/`, `npx vitest run src/components/InfoButton.test.ts
src/features/collaboration/CollaborationControls.test.ts src/features/collaboration/codeContextModel.test.ts
src/features/collaboration/matchVersionModel.test.ts src/features/collaboration/MatchVersionFlow.test.ts`.
After rebuilding, verify the icon and full hover popover beside the people in the title bar and
in narrow, expanded and detached discussions; matching remains available in the main window.

Self-join and failed-join recovery validation: `./scripts/test-core.sh -p peer-spec-core --lib
collaboration::replica::join`; from `desktop/`, `npx vitest run
src/features/collaboration/JoinDialog.test.ts src/features/collaboration/collaborationModel.test.ts`.
After rebuilding, verify your shared specification is absent from nearby lists and its own invite
link reports the refusal without a waiting chip or join request.
