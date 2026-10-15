# SPEC-018 — People and agents in shared specifications

Status: **Design proposal and plan approved by the user on 2026-10-15. Implementation not yet authorized; each task
needs its own authorization.** Open questions Q1–Q8 take their proposed defaults unless the user says otherwise.
Background and measurements: [analysis.md](analysis.md). Design: [design.md](design.md). Tasks: [tasks.md](tasks.md).

Interactive design proposal (mockups in light and dark, side panel and popped-out window):
The offline copy is at [desktop/design/people-and-agents/index.html](../../desktop/design/people-and-agents/index.html).

## Outcome and scope

Working on a specification with other people becomes visible and calm. Someone asking to join is impossible to miss,
and joining a nearby share takes two clicks. In a discussion you can tell at a glance who wrote each message, whose
agent answered, and who a message was for. Your agent takes part only when you tag it, the same way whether you work
alone or with others. Private discussions with your agent stay on your computer. Another person's agent shows only
that it is cooking, never its output. Agent edits arrive as change cards you can accept in place, and messages can
point at a requirement with `#`.

Presence (who is here, what they have open, whose agent is cooking, who is typing) is delivered from memory with a
dedicated change notice and no database reads, trading a little freshness for much less work on the host.

In scope: the Rust core (`crates/peer-spec-core`: collaboration hosting, guest, replica, presence protocol, change
feed, discussions read model, agent run publication), the Tauri interface (`desktop/`: title bar, collaboration,
discussions, composer, home, review cards), the generated desktop bindings, the FFI change mapping, the feature
documentation and the e2e scenarios.

macOS: core and FFI changes are written alongside, best-effort and unvalidated; the Swift app's screens are a later
increment.

Out of scope: suggested next steps under an answer (5C, later idea); streaming another person's agent output; a shared
"team" agent; cursors and Follow (SPEC-009 D14 deferral stands); "Share with everyone" for a private discussion
(SPEC-009 REQ-044.3–6 stay deferred); QR codes; a new provider.

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| [SPEC-009](../SPEC-009-lan-collaboration/requirements.md) and its [revision 2026-10-10](../SPEC-009-lan-collaboration/revision-2026-10-10.md) | Foundation. D13 stands: nobody starts another person's agent; REQ-114 and REQ-115 build on it. REQ-044.1–2 (private conversations stay local) gain their control in REQ-116. The presence protocol (`protocol.md` §6) is corrected and extended by REQ-118 and REQ-119 through capability negotiation (§8). |
| [SPEC-014](../SPEC-014-chat-first-discussions/requirements.md) | The Comment / Ask / Agent composer modes are replaced in the interface by the agent tag with Ask / Edit (REQ-114). The stored submission modes keep their meaning. |
| [SPEC-015](../SPEC-015-desktop-app-redesign/requirements.md) D8 | Stands: agents are named "agent", never by provider; the provider and model appear only as metadata. |
| [SPEC-016](../SPEC-016-agent-workspace/requirements.md) | Edit turns and proposals come from the agent workspace; change cards (REQ-120) are a front for that review. The user's own agent status "The agent is working" is unchanged. |

## Decisions

### Recorded with the user — 2026-10-14 and 2026-10-15

| ID | Decision |
|---|---|
| D1 | A pending join request shows on the Share button as a count badge with the accent tint; no pulsing or animated dots. |
| D2 | Share becomes a split button: the main part shares, the arrow lists nearby shares, Join with link and Share settings. |
| D3 | The Join dialog has no step indicator; waiting for the host is shown by a title-bar chip with the comparison code. |
| D4 | Chat layout B (hybrid): people's messages are bubbles, your own on the right; agent answers are unboxed full-width text with a square agent avatar; separation by spacing, not lines. |
| D5 | Your own agent is named "Agent"; another person's is "‹Name›'s agent". The model and reasoning level are in the grey metadata ("Opus 5.5 · High"); the time shows on hover or focus below the message (REQ-113.8). |
| D6 | One message box for alone and shared: the agent tag decides whether your agent takes part; Ask / Edit says what it does; the Comment mode is removed from the interface. Alone, your agent is tagged by default; shared, nothing is tagged by default. |
| D7 | The tag is a chip in the bar below the text; it always shows whether your agent takes part and with Ask or Edit. Choosing your agent from `@` inserts an inline token where you typed it (mid-sentence too) and turns the chip on; the token and the chip stay in sync. `/ask` / `/edit` and the chip itself tag without a token, except that `/edit`, and the first message that brings your agent into a shared discussion, start with the agent tag. Tags look like GitHub's `@copilot`: link-coloured `@` text with no icon; "@agent" for your own, "@Alex's agent" for others', "@Jana" for a person (also to Jana); clicking one opens that person's card. `@` means who, `/` means what, `#` means about what. No handling for older app versions (2026-10-15). |
| D8 | A message sent to an agent carries a small label at the top of its bubble: "Asked agent" / "Edit by agent" for your own, "Asked Alex's agent" / "Edit by Jana's agent" for others'. Until the answer arrives, a status line stands where it will appear. While the tag is on, the send button says what happens: "Ask agent", "Edit with agent", "Start with agent"; untagged it says "Send" / "Start". The square agent avatar with the ›_ glyph in the owner's colour stays on agent answers. (2026-10-15, replaces the corner glyph.) |
| D9 | The model picker is unchanged: same control, same place, same look, always visible. |
| D10 | Superseded by D18 (2026-10-15). |
| D11 | Private discussions ("Only me"): the host may Ask and Edit; a guest may only Ask. |
| D12 | Another person's running agent shows one quiet grey line: "‹Name›'s agent is cooking… 12 s". Your own agent keeps "The agent is working". |
| D13 | Another person's agent answer shows only its duration ("Worked for 6 s"); your own shows commands and opens to its reasoning summary. |
| D14 | Presence trades freshness for resources: delay up to about a second and debouncing are acceptable; typing is kept but debounced; the presence path never reads SQLite. |
| D15 | Change cards (5A) and `#` references (5B) are in the plan; suggested next steps (5C) is a later idea. "Ask your agent to continue" is dropped. |
| D16 | Typing `@`, `/` or `#` opens an autocomplete list (who, action, reference), filtered as you type, keyboard-first. |
| D17 | A message sent while another person's agent is cooking can steer that agent, but only when its owner chooses to: the owner gets "Steer my agent" on the message (D13 stands). |
| D18 | (2026-10-15, replaces D10.) What matters is who owns the agent, not who owns the specification. Others can tag your agent only in a discussion where you have introduced it (your first tagged message there). After that, anyone in the discussion can tag it with Ask or Edit to continue the conversation with it on their own, and the tag stays on for their follow-ups like your own (REQ-114.4). Whether it answers without you depends on "Let others talk to my agent": **Ask me each time** (default) or **Without asking**, a global setting in Settings › Agents that you can override for one person in that person's card; the override applies in every specification. Untagged messages never reach your agent. |
| D19 | (2026-10-15.) Discuss on a selection stays as it is. A separate Reference in message item puts a passage chip in the open discussion's message box; without an open discussion it is unavailable, with a tooltip. The chip shows the passage's first words ("#retries stop on a hard…") and the whole passage on hover. It is stored as a self-contained link (path, quoted text, surrounding context; no schema change), stays valid while the text exists and shows as missing once it is gone. Design §10. |
$line

### Open questions for the user (proposed defaults apply until answered)

| ID | Question | Proposed default |
|---|---|---|
| Q1 | While your agent is not tagged, do Ask / Edit disappear or stay greyed out with a tooltip? | Greyed out with the tooltip "Tag your agent to ask or edit", so the box keeps its shape. |
| Q2 | Should the tag sit as a token in the text field, or as a chip in the bar below it? | **Answered 2026-10-15:** both — an inline token where you typed it, kept in sync with the chip in the bar (D7). |
| Q3 | Should Edit messages get a distinct glyph (for example a pencil badge)? | **Answered 2026-10-15:** no glyph; the label says "Asked" or "Edit by" (D8). |
| Q9 | Does the leading agent tag appear once per discussion, or again whenever your agent returns after only people have written? | Once per discussion: the first message that brings your agent in. |
| Q4 | When someone's agent stops to ask its owner a question, what do others see? | "‹Name›'s agent is waiting for ‹Name›". |
| Q5 | Show another person's agent reasoning summary? It must then be shared with the answer (a format change). | No: reasoning only on your own agent's answers. |
| Q6 | System notifications for join requests while the window is in the background need `tauri-plugin-notification`. | No new dependency: taskbar / dock attention request only. |
| Q7 | Invite links that open the app (`peerspec://`) need `tauri-plugin-deep-link` and an invite format change. | Not in this specification. |
| Q8 | Cut idle transport wakeups with a readiness-based dependency (for example the `polling` crate)? | No new dependency: longer built-in waits (design §7 T1). |

## Terms

- **Agent tag** — the control in the message box that says your agent takes part in the message.
- **Plain message** — a message sent without the agent tag; stored as today's Comment.
- **Cooking** — another person's agent turn is running in a discussion you can see.
- **Presence** — ephemeral, in-memory state about connected people: open file, repository state, agent activity,
  typing.
- **Request card** — a message asking another person to run their own agent.
- **Change card** — the in-thread view of a proposal produced by an Edit turn.
- **Reference** — a `#` chip that points at a requirement, heading or anchored passage.

## Requirements

### REQ-111: Join requests are impossible to miss

1. While a shared specification has pending join requests, its Share button SHALL show the accent tint and a count
   badge with the number of pending requests, and its tooltip SHALL name the first requester ("Mina is asking to
   join"). Nothing on it SHALL animate.
2. Clicking the Share button while requests are pending SHALL open a popover listing each request with the
   requester's name, whether the device is new or known, its age, and the actions Admit (with a role) and Decline.
   For a Secured share the comparison code SHALL be shown in the request itself, and Admit SHALL be available only
   while the code is visible (SPEC-009 REQ-084.3 unchanged).
3. The popover SHALL also list the people in the specification and offer Copy invite link and Share settings; Share
   settings opens today's Share dialog.
4. When a request arrives, a non-modal toast SHALL appear once per request with Review, which opens the popover. It
   SHALL NOT take focus.
5. A pending request for a specification that is not open SHALL put a dot on that specification's row in the
   sidebar and a row under Home's "Needs you" ("‹Name› is asking to join ‹Specification›") with Review.
6. While the window is not focused, a new request SHALL request taskbar / dock attention (Q6 default).
7. A request that expires SHALL change to "Expired" and leave the lists; known people who rejoin without a request
   (SPEC-009 REQ-084.5) SHALL produce no badge.
8. The core SHALL provide the pending-request count per shared specification without the interface reading each
   specification's share status.

### REQ-112: Joining and nearby shares

1. The Share button SHALL be a split button. Its main part keeps today's Share action; its arrow SHALL open a menu
   with the live list of nearby shares (title, host, join mode, Join), Join with link… (Ctrl/Cmd+Shift+J) and Share
   this specification….
2. The Join dialog SHALL list nearby shares first, with the invite-link field below them, and SHALL NOT show a step
   indicator.
3. After Join, the dialog MAY be closed. A title-bar chip SHALL show "Waiting for ‹Host› to admit you · ‹code›" with
   Cancel until the host admits or declines, then become today's "Shared by ‹Host›" control.
4. When the share is visible to nearby devices, the people popover SHALL show "Visible nearby".
5. Home's "Shared with you" section SHALL remain as a second entry point.

### REQ-113: Who wrote each message

1. In a shared specification, the discussion transcript SHALL use layout B: people's messages as bubbles with
   avatar and name, your own on the right without avatar; agent answers as unboxed full-width text with a square
   agent avatar in the owner's colour; consecutive messages by the same author within a few minutes grouped without
   repeating avatar and name; separation by spacing.
2. Each person SHALL have one colour derived from their key, identical on every device, used for avatar, name,
   presence, document pins and their agent's avatar. The palette SHALL hold at least five colours that meet contrast
   requirements in light and dark.
3. Agent answers SHALL be labelled "Agent" (your own) or "‹Name›'s agent"; the provider SHALL NOT be named (SPEC-015 D8);
   the model and its reasoning level SHALL appear in the grey metadata of the answer header ("Opus 5.5 · High"),
   for your agent and for other people's agents. A message from a peer or an older run that lacks the level SHALL
   show the model alone, never a guessed level.
4. Your own agent's answer SHALL show "Worked for ‹duration› · ‹n› commands" as a disclosure that opens to its
   reasoning summary. Another person's agent answer SHALL show only "Worked for ‹duration›" (Q5 default).
5. The thread header SHALL show the avatars of everyone who has written in the discussion, with presence.
6. When a specification is not shared, no avatars, participant row or person colours SHALL appear; your messages are
   on the right and agent answers on the left, labelled "Agent".
7. The layout SHALL work in the side panel and in the popped-out discussion window.
8. A message's time SHALL appear only while the message is hovered or focused, just below its bottom-right
   corner, for people's messages and agent answers alike. Spacing between messages SHALL leave room for it without
   overlapping the next message, and bubbles SHALL have comfortable inner padding. Keyboard focus SHALL reveal it too.

### REQ-114: One message box for alone and shared

1. The message box SHALL have an agent tag. With the tag, the message goes to your agent; without it, the message is
   a plain message. The interface SHALL NOT offer a Comment mode.
2. While your agent is tagged, Ask and Edit SHALL be selectable, Ask by default; while it is not tagged, they SHALL
   follow Q1.
3. Typing `@` SHALL open an autocomplete list of who can be addressed: "Agent" (yours) first, then (in a shared
   discussion) the people in it and each other person's agent introduced there (REQ-115). Typing `/` at the start of the
   message SHALL open an autocomplete list of actions (`/ask`, `/edit`) with a one-line description each. Typing
   further letters filters either list; Up/Down move, Enter or Tab choose, Escape closes and leaves the typed text.
   Choosing "Agent" (or typing `@agent`) anywhere in the text, including mid-sentence, SHALL replace the typed
   `@…` with an inline agent token at that position and tag your agent (Ask unless Edit is already selected); choosing
   a person SHALL insert a person token the same way, which notifies that person and runs nothing. A message SHALL
   hold at most one agent token. Choosing `/ask` or `/edit` SHALL tag it with Ask or Edit and remove the command from
   the text; `/ask` SHALL add no token, while `/edit` SHALL put the agent token at the start of the message unless
   one is already in the text. Alt+1 SHALL toggle the tag; Alt+2 and Alt+3 SHALL select Ask and Edit and tag the
   agent if needed; neither adds a token.
3c. In a shared discussion, the first message that brings your agent into that discussion SHALL start with the
   agent token, however the tag was set, unless one is already in the text (Q9). Later tagged messages, and every
   message when not shared or in a private discussion, SHALL get no automatic token.
3a. The chip in the bar SHALL be the tag's single state. Deleting the agent token SHALL turn the chip off; removing
   the tag (✕ on the chip) SHALL remove the agent token too and make the message plain. Tagging from the chip SHALL
   leave the text unchanged. Ask / Edit SHALL be set only in the bar, never by the token's position.
3b. Tokens SHALL be drawn by the app from stored identities, not stored as display words: your own agent reads
   "@agent", another person's agent reads "@‹Name›'s agent", and a person reads "@‹Name›" for every reader, that
   person included (highlighted for them). Tokens SHALL look like link-coloured `@` text on the text baseline, with
   no icon. Clicking or activating a token SHALL open that person's existing card (for an agent token, its owner's
   card with the agent's model and state). No fallback for older app versions is required.
4. In a specification that is not shared, and in a private discussion, a new message SHALL start with your agent
   tagged; in a shared discussion it SHALL start untagged. After you send a tagged message, the tag SHALL stay on for
   your next message, so follow-up questions need no re-tagging. When another person writes in the discussion after
   your last tagged message, the tag SHALL stay on but be shown dimmed, with the tooltip "Still asking your agent", so
   a reply meant for that person is noticed before sending (the accident described in analysis §2). Sending, removing
   the tag (✕) or toggling it (Alt+1) SHALL clear the dimmed state. The tag SHALL never switch off by itself.
5. The model picker SHALL be unchanged (D9).
6. A plain message SHALL be submitted as today's Post, a tagged Ask as Ask, a tagged Edit as today's Agent (edit)
   request. Receiving a message SHALL never run a provider (SPEC-009 unchanged), except as REQ-115.8 allows.
7. A message sent to an agent SHALL carry the label of D8 at the top of its bubble for every reader ("Asked agent",
   "Edit by agent" for your own; "Asked ‹Name›'s agent", "Edit by ‹Name›'s agent" otherwise); a plain message carries
   none. Until the answer arrives, a status line SHALL stand where it will appear ("The agent is working… ‹s›" for
   your own, the cooking line of REQ-117 for others').
7a. While the tag is on, including when dimmed, the send button SHALL read "Ask agent" or "Edit with agent" (and
   "Start with agent" when starting a discussion); untagged it SHALL read "Send" (or "Start").
8. An agent answer that suggests a change SHALL offer "Make this change", which starts an Edit turn from that answer.

### REQ-115: Talking to another person's agent

1. Another person's agent SHALL be offered in the `@` list, and accepted as a tag, only in a discussion where its
   owner has introduced it: the owner has sent at least one message tagged for their own agent there (REQ-114.3c).
   Before that it SHALL NOT be listed and SHALL NOT be taggable. Who owns the specification SHALL NOT matter; only
   the agent's owner does (D18).
2. Once introduced, any person in the discussion MAY tag that agent with Ask or Edit. The tag SHALL follow the
   REQ-114 rules for its author: one agent tag per message, sticky for follow-ups, dimmed when someone else writes.
   An untagged message SHALL never reach the agent. The message SHALL carry the D8 label ("Asked Jana's agent",
   "Edit by Jana's agent") for every reader.
3. The owner's setting "Let others talk to my agent" SHALL decide what happens on the owner's machine when a tagged
   message from another person arrives:
   - **Ask me each time** (default): the message SHALL show Approve and Decline to the owner only, and SHALL light
     the owner's attention badge like a join request. Nothing SHALL run until the owner approves. Others SHALL see
     "Waiting for ‹Owner›" where the answer will appear, and "Declined" if the owner declines.
   - **Without asking**: the owner's core SHALL start the agent on receipt, through the same path as the owner's own
     Ask or Edit, with the author's message and attribution and the owner's current model choice for that discussion.
4. The setting SHALL be a global choice in Settings › Agents. The owner MAY override it for one person in that
   person's card ("Talk to my agent without asking" on or off). The override SHALL be stored with the person's
   identity and apply in every specification. There SHALL be no per-specification setting.
5. An Edit requested by another person SHALL produce a proposal on the owner's machine that arrives as a change card
   (REQ-120) and needs the normal review; tagging never changes canonical files directly.
6. While the owner is offline, their agent SHALL be greyed out in the `@` list with a tooltip.
7. While a person's agent is cooking in a shared discussion, a message another person posts there SHALL offer that
   owner "Steer my agent" (beside the message, and in the owner's composer status). Choosing it SHALL send the
   message, attributed to its author, into the running turn with the existing Steer now action (SPEC-016 REQ-110);
   when Steer now is unavailable for that turn, it SHALL be added to the owner's follow-ups instead and say so. Nothing
   SHALL steer without the owner's action. The author SHALL see "Jana steered her agent with your message" once it
   happens. A message tagged for that agent while it cooks SHALL be added to the owner's follow-ups: with "Without
   asking" it SHALL run after the current turn; with "Ask me each time" it SHALL wait for Approve (or Steer my agent).
8. This is the only case where receiving a message runs a provider (overriding REQ-114.6 and SPEC-009 "receiving
   never runs a provider" for this case only): it requires the owner's prior introduction and the owner's explicit
   "Without asking" choice. With the default, receipt runs nothing.
9. Tagging another person's agent and the owner's outcome SHALL be negotiated as the `agent-requests` capability
   (SPEC-009 protocol §8); a peer without it SHALL NOT be offered as a tag target.

### REQ-116: Private discussions

1. Starting a discussion in a shared specification SHALL offer "Visible to: Everyone / Only me". "Only me" creates an
   owner-only discussion (SPEC-009 REQ-044.1–2).
2. A private discussion SHALL show a lock in the list and its header and SHALL start with your agent tagged.
3. A private discussion SHALL never appear to others: not in lists, counts, presence, cooking or activity.
4. The host SHALL be able to Ask and Edit in a private discussion; an accepted edit is visible to others as the
   host's change, never with the conversation behind it.
5. A guest SHALL be able to Ask in a private discussion; Edit SHALL be greyed out with the tooltip "Edits need a
   shared discussion".
6. In a specification that is not shared, no visibility choice SHALL be shown. When sharing starts, existing
   discussions SHALL stay private unless included in the Share dialog.

### REQ-117: Cooking

1. While another person's agent turn runs in a discussion you can see, the transcript SHALL show one grey line where
   the answer will appear: "‹Name›'s agent is cooking… ‹elapsed›", and the discussion's row SHALL show the same state.
2. The line SHALL be replaced by the answer when it arrives, and SHALL disappear when the turn ends or the person's
   presence ends.
3. When that agent waits for its owner's answer, the line SHALL follow Q4.
4. Only the fact of the run, its discussion and its start SHALL be shared; never its text, commands, files or
   provider state. Turns in private discussions SHALL never be shared.
5. The elapsed time SHALL be counted on the receiving device from the start it was given; no per-second traffic.
6. Your own agent's status SHALL stay as today ("The agent is working").

### REQ-118: Presence without waste

1. The host SHALL keep the latest presence update per member instead of dropping an update that arrives within the
   rate window, and SHALL deliver it once the window allows.
2. Presence workers SHALL compare a version before locking or copying presence state.
3. The core SHALL publish a dedicated, versioned presence change notice, separate from share-status changes, and
   SHALL serve presence from memory through a dedicated read. Presence SHALL NOT be read from or written to SQLite,
   and presence changes SHALL NOT cause share-status or replica-status reads.
4. The hosting runtime SHALL perform no SQLite reads while idle; checks that need the database SHALL run only after
   a relevant notice.
5. A guest SHALL NOT read the database or publish a share change for its own presence echoed by the host.
6. The interface SHALL re-render only presence consumers (avatars, cooking and typing lines, code context) on a
   presence notice.
7. The FFI SHALL NOT turn a presence notice into a full resync.
8. Tolerances: open file up to about 1 s late; cooking start/stop under 1 s; a vanished peer's presence may linger
   up to the idle limit (10 s today, 6 s once the protocol's presence expiry is implemented).

### REQ-119: Activity on the wire

1. Agent activity and typing SHALL travel as optional presence fields behind a negotiated capability; a peer without
   it SHALL neither send nor receive them, and the host SHALL omit them for that peer.
2. Agent activity SHALL carry the shared discussion and the elapsed time at send; it SHALL be derived from the local
   agent run lifecycle, never from interface events, and only for shared discussions.
3. Typing SHALL carry only the shared discussion: sent when typing starts, refreshed at most every 3 s while typing
   continues, and expired by the host 5 s after the last refresh. It SHALL carry no draft content. Others SHALL see
   one grey line "‹Name› is typing…".
4. A maximum-size presence state with activity SHALL fit the protocol's frame limit.

### REQ-120: Change cards

1. When an Edit turn produces a proposal, the agent answer SHALL include a change card: the file and section, the
   first changed lines as removed/added rows, a "+n −m" count, and Accept, Reject and Open in review.
2. Accept and Reject SHALL use the existing review decisions (SPEC-016); acceptance rules, auto-accept, conflict
   detection and journalled installation are unchanged.
3. In a shared specification everyone sees the card; only people allowed to decide the proposal see Accept and
   Reject.
4. A card SHALL show at most a few lines; larger changes are reviewed through Open in review.

### REQ-121: References with `#`

1. Typing `#` in the message box SHALL open the same kind of autocomplete list (REQ-114.3) with the
   specification's requirements, headings and files, filtered as you type; choosing one inserts a reference chip. Selecting text in the document and choosing Discuss SHALL attach the passage as a
   reference. (D19, design §10: Discuss stays as it is; a separate Reference in message item adds the passage to
   the open discussion's composer.)
2. A reference SHALL point at a stable target (requirement ID, heading anchor or anchored passage) and survive edits
   that keep the target; a reference whose target is gone SHALL show as missing, never silently re-point.
3. A tagged agent SHALL receive the referenced content as context. People SHALL see the chip and be able to open the
   target.
4. A reference SHALL be stored in the message text in a form that older builds display as readable text.

### REQ-122: Compatibility, platforms and dependencies

1. No new dependency SHALL be added without the user's approval (Q6–Q8).
2. Every wire change SHALL be a negotiated capability; older peers keep working without the new behaviour.
3. Any schema change SHALL come with a transactional upgrade from the previous version that preserves data, and a
   note that older builds cannot open upgraded state (AGENTS.md).
4. Generated Tauri bindings SHALL be regenerated, never edited; the FFI SHALL be updated best-effort for macOS.
5. `docs/features/collaboration.md` and `docs/features/discussions.md` SHALL describe the changed behaviour with
   their focused validation commands.

## Acceptance scenarios

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-335 | 111 | Alex shares a Secured spec and is reading another spec | Mina asks to join | The Share button shows the tint and "1"; a toast appears once; the shared spec's sidebar row has a dot; Home lists "Mina is asking to join" |
| SCN-336 | 111 | A pending Secured request | Alex opens the popover | The code is shown in the request; Admit is available; admitting removes badge, dot and Home row |
| SCN-337 | 111 | A pending request | It expires | The row shows "Expired" and leaves; the badge count drops |
| SCN-338 | 111 | Jana is a known person | She rejoins | No badge, toast or Home row |
| SCN-339 | 112 | Two nearby shares | Alex opens the Share arrow and clicks Join on one | The join starts; closing the dialog leaves the waiting chip with the code in the title bar |
| SCN-340 | 113 | A shared discussion with Alex, Jana and both agents | Alex opens it in the side panel | His bubbles are right; Jana's left with avatar; agent answers unboxed with square avatars named "Agent" / "Jana's agent", model and reasoning level in metadata; times appear only on hover |
| SCN-341 | 113 | Jana's agent answered after 2 commands | Alex reads it | It shows "Worked for 6 s" without commands; Alex's own agent answer opens to its reasoning summary |
| SCN-342 | 113 | A spec that is not shared | Alex opens a discussion | No avatars or participant row; agent answers labelled "Agent" |
| SCN-343 | 114 | A spec that is not shared | Alex types and sends | The message goes to his agent as Ask (tagged by default) |
| SCN-344 | 114 | A shared discussion where Alex last sent an Ask | Alex asks a follow-up; then Jana writes | The follow-up goes to his agent without re-tagging; after Jana writes the tag is still on but dimmed with the tooltip "Still asking your agent"; removing it makes Alex's reply a plain message and no agent turn runs |
| SCN-345 | 114 | A shared discussion | Alex types `/edit tighten REQ-012` | The tag shows with Edit selected; the text no longer contains `/edit`; sending starts an Edit turn |
| SCN-363 | 114 | A shared discussion with Jana | Alex types `@` then `a` | A list shows "Agent" and "Jana's agent (request)"; Enter on "Agent" replaces the typed `@a` with an agent token and turns the chip on with Ask |
| SCN-364 | 114 | Any message box | Alex types `/` at the start | A list shows `/ask` and `/edit` with descriptions; Escape closes it and keeps `/` as text |
| SCN-367 | 114 | A shared discussion, chip off | Alex types "Can @agent check REQ-012, and @Jana confirm 57?" choosing both from the list, then deletes the agent token | While the token is there the chip is on with Ask and the sentence keeps its words in place; deleting the token turns the chip off; turning the chip on again adds no token |
| SCN-368 | 114 | Alex sent SCN-367's message with the agent token | Jana views it | She reads "Can @Alex's agent check REQ-012, and @Jana confirm 57?" as link-coloured tags with no icon, her own name highlighted; clicking "@Alex's agent" opens Alex's card; she is notified; only Alex's agent runs |
| SCN-346 | 114 | Alex sent an Ask in a shared discussion | Jana views it | The bubble starts with the label "Asked Alex's agent"; Alex sees "Asked agent" on the same message |
| SCN-369 | 114 | A shared discussion where Alex's agent has not yet taken part | Alex turns the chip on with Alt+1, sends, then asks a follow-up | The first message starts with "@agent" (Jana reads "@Alex's agent"); the follow-up gets no automatic tag; `/edit` later adds the tag again at the start |
| SCN-370 | 114 | Any message box with the tag on | Alex sends an Ask | The send button read "Ask agent" (Edit: "Edit with agent"; untagged: "Send"); until the answer arrives a status line "The agent is working… ‹s›" stands where it will appear |
| SCN-347 | 114 | Any message box | Alex changes the model | The model picker looks and behaves as before |
| SCN-348 | 115 | Jana introduced her agent in a discussion; her setting is Ask me each time | Alex tags "Jana's agent" and asks | Alex's message reads "Asked Jana's agent" and "Waiting for Jana"; only Jana sees Approve / Decline and her badge lights; nothing runs until she approves; after Approve her agent answers in the discussion |
| SCN-371 | 115 | Jana has not tagged her agent in this discussion | Alex types `@` | "Jana's agent" is not listed; typing "@Jana's agent" makes no tag |
| SCN-372 | 115 | Jana's setting is Ask me each time, but her card for Alex has "Talk to my agent without asking" on | Alex tags Jana's agent and asks, then asks a follow-up without re-tagging | Both run on Jana's machine with no approval; another person's tag in the same discussion still waits for Approve |
| SCN-373 | 115 | Alex owns the specification; Jana is a guest who introduced her agent | Mina tags Jana's agent with Edit | Jana's approval rule applies (not Alex's); the proposal arrives as a change card for normal review |
| SCN-374 | 115 | Jana's agent is cooking; her setting is Without asking | Alex sends a message tagged for her agent | It is added to Jana's follow-ups and runs after the current turn; nothing steers |
| SCN-365 | 115, 117 | Jana's agent is cooking in a shared discussion | Alex posts "also check 51" | Jana sees "Steer my agent" on Alex's message; nothing reaches her agent until she chooses it; then it steers the running turn and Alex sees "Jana steered her agent with your message" |
| SCN-366 | 115 | Steer now is unavailable for Jana's running turn | Jana chooses "Steer my agent" | The message is added to her follow-ups and the action says so |
| SCN-349 | 115 | Jana introduced her agent, then went offline | Alex opens the tag picker | "Jana's agent" is greyed out with a tooltip |
| SCN-350 | 116 | A shared spec | Alex starts an "Only me" discussion and asks his agent | Jana sees no row, count, cooking or activity for it |
| SCN-351 | 116 | Jana is a guest in a private discussion | She opens Ask / Edit | Edit is greyed out with "Edits need a shared discussion" |
| SCN-352 | 117 | Jana asks her agent in a shared discussion | Alex has it open | One grey line "Jana's agent is cooking… n s" counts up locally and is replaced by her answer |
| SCN-353 | 117 | Jana's agent is cooking | Jana's machine drops off the network | The line disappears within the idle limit |
| SCN-354 | 118 | A guest sends open-file updates A then B within 200 ms | The host settles | The host presence shows B |
| SCN-355 | 118 | A shared spec, nobody acting | The host runs for a minute | No SQLite reads from the hosting runtime or presence path |
| SCN-356 | 118 | A guest opens a file | The host's interface updates | Only presence consumers re-render; no share-status or replica-status read is issued |
| SCN-357 | 119 | Jana types continuously for 20 s | Alex watches | He sees "Jana is typing…"; the wire carried at most one update per 3 s; it disappears 5 s after she stops |
| SCN-358 | 119 | Alex's peer lacks the activity capability | Jana's agent cooks | Alex sees no cooking line and nothing fails |
| SCN-359 | 120 | Alex sends an Edit | The proposal is ready | A change card shows the changed lines with Accept / Reject / Open in review; Accept applies it through the normal review |
| SCN-360 | 120 | Jana is a Commenter | She views Alex's change card | She sees the card without Accept / Reject |
| SCN-361 | 121 | Alex types `#REQ-0` | He picks REQ-012 and asks his agent | The chip shows; the agent receives REQ-012's text; Jana can open REQ-012 from the chip |
| SCN-362 | 121 | REQ-012 is deleted | Alex views an old message referencing it | The chip shows as missing |

## Out of scope

Suggested next steps (5C); streaming other agents; a shared team agent; cursors and Follow; Make public of private
discussions; QR codes; system notifications and deep links unless Q6 / Q7 change; the Swift app's screens.
