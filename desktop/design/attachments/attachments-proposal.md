# Composer attachments: proposal

Status: proposal for review (2026-10-22). Nothing here is implemented. Mockup:
[attachments-proposal.html](attachments-proposal.html) (open in a browser; light, dark and system).

## What people get

- Paste a screenshot (Ctrl+V / ⌘V) into the composer; it appears as a thumbnail before sending.
- A paperclip at the end of the control row, just before Send, opens the system file picker (several files).
- Drag files onto the composer; the composer box shows a dashed accent drop state.
- Pending attachments can be removed (× on hover or focus, Delete/Backspace on a focused thumbnail).
- Sent messages show image thumbnails (click: larger preview, arrows between images, Copy image,
  Open in default app) and file chips (click: open in the default app).
- The message's attachments reach the agent: images as images, other files as readable files.

## Comparable tools (short)

| Tool | Composer | Transcript | How the model gets it |
|---|---|---|---|
| Claude (claude.ai / desktop) | Square thumbnails and file cards inside the box above the text; "+" button; window-wide drop overlay | Thumbnails above your bubble; click opens a lightbox | API image blocks: base64, URL or Files API `file_id`. JPEG/PNG/GIF/WebP, ≤10 MB base64 per image, ≤8000 px; downscaled to 1568 px (2576 px on 4.7+) long edge; 20 images per message on claude.ai |
| ChatGPT | Rounded thumbnails inside the box, file cards with type icon; "+" menu; full-window drop overlay | Large images above the bubble, file cards | Uploaded files; images inline to the model |
| Codex app / CLI | Ctrl+V or `--image`; TUI shows `[image 1 …]` placeholders | Placeholder labels | App-server `UserInput`: `localImage {path, detail}` or `image {url \| fileId}` (verified in the installed 0.160.0 schema); the model list advertises `inputModalities` (`text`, `image`, `audio`) |
| Claude Code | Ctrl+V pastes an image as `[Image #1]`; dropping a file inserts its path | Placeholder | stream-json user `content` blocks: `{"type":"image","source":{"type":"base64",…}}`; files are read by its own Read tool from a path |
| VS Code Copilot chat / Cursor | 22 px context chips above the input (thumbnail or glyph, name, ×); "Add context" / paperclip; drop on the chat view | Chips in the request | Images inline for vision models; files become context by path/content |

Takeaway: thumbnails before sending, removable; images go to the model as images; other files go as
paths the agent reads with its tools. Nobody shows explanatory text in the composer.

## Directions (see mockup)

- **A · Inline tray (recommended).** 48 px thumbnails and same-height file cards in a tray inside the
  composer box; the box is the drop target (the panel draws a quiet dashed ready border while a drag is
  over it). Sent: images above your bubble (one up to 240 × 180, more in a 2-column grid of 132 × 96),
  file chips under them. Preview: window-wide dialog with filmstrip.
- **B · Compact chips.** 22 px chips with a 16 px thumbnail; the whole Discussions panel is the drop target;
  chips inside the sent bubble with a hover peek; preview as a sheet over the right of the window.
- **C · Gallery.** 76 px captioned cards in a strip above the composer box; the box becomes a tall drop
  zone; images as a collage inside the bubble; preview inside the Discussions panel.

**Why A.** Screenshots are the main use, and they must be recognisable before sending and readable
afterwards; B hides them behind 16 px icons and hover, C costs the most height and its in-panel preview
is about 400 px wide. A keeps everything in the one composer frame the app already has (focus ring,
drop, attachments), grows only while something is attached, and the window-wide preview is the only
size at which a full screenshot is readable. It is also what Claude, ChatGPT and the Codex app do.

## Technical design

### Where bytes live

Use the existing content-addressed object store (`storage/objects.rs`: `objects/<2 hex>/<sha-256>`,
immutable, hard-link publish, swept when unreferenced after 24 h). No database blobs: the store already
keeps evidence there, deduplicates repeated pastes, and the LAN object path can serve it later.

New tables (one schema upgrade, `SCHEMA_VERSION` 36 → 37, new tables only, no rebuild; an older build
refuses the upgraded store, as usual):

```sql
CREATE TABLE attachments (            -- one added file; immutable
  id TEXT PRIMARY KEY, digest TEXT NOT NULL, name TEXT NOT NULL,   -- name: display file name, sanitized
  media_type TEXT NOT NULL, bytes INTEGER NOT NULL,
  width INTEGER, height INTEGER,                                    -- images only
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE draft_attachments (draft_id TEXT NOT NULL REFERENCES drafts(id), revision INTEGER NOT NULL,
  ordinal INTEGER NOT NULL, attachment_id TEXT NOT NULL REFERENCES attachments(id),
  PRIMARY KEY(draft_id, revision, ordinal));
CREATE TABLE message_attachments (message_id TEXT NOT NULL REFERENCES messages(id),
  ordinal INTEGER NOT NULL, attachment_id TEXT NOT NULL REFERENCES attachments(id),
  PRIMARY KEY(message_id, ordinal));
CREATE TABLE follow_up_attachments (follow_up_id TEXT NOT NULL, ordinal INTEGER NOT NULL,
  attachment_id TEXT NOT NULL REFERENCES attachments(id), PRIMARY KEY(follow_up_id, ordinal));
```

- **Drafts own pending attachments**, per draft revision, so they survive navigation and restart like
  draft text (invariant: preserve drafts). Adding or removing one is a new draft revision through the
  same expected-revision check as `save_draft`.
- **Submission freezes them.** `submit_and_act` already names a draft revision; in the same transaction
  it copies that revision's attachment rows to `message_attachments`. `SubmitRequest` does not change.
  The interface's `submissionDigest` adds the attachment digests, so a retry with other files is refused.
- **Follow-ups** (queued while a turn runs) carry their attachments and pass them to the message they
  post. Appending text to the last waiting follow-up appends its attachments. *Steer now* with
  attachments is refused in the first increment (Steer now disabled, tooltip says why); Codex
  `turn/steer` accepts input items, so it can follow.
- **Messages:** `Message` gains `attachments: Vec<MessageAttachment>` (`id`, `name`, `media_type`,
  `bytes`, `width`, `height`, `digest`). Message edits (new versions) keep the attachments.
- **Garbage collection:** `storage_maintenance` `REFERENCE_QUERIES` gains the digests of attachments that
  a message, a follow-up or a draft's head revision references. Deleting a discussion deletes its
  message rows (add `message_attachments` to `conversations/deletion.rs`), then the sweep removes
  unreferenced objects after the grace period; superseded draft revisions stop protecting theirs.
- **When bytes are copied:** at add time. Paste and drop give the interface a `File` without a path
  (the window's Tauri drag-and-drop handler is disabled on purpose, `app_windows.rs`), so their bytes go
  over IPC; the paperclip opens the native picker in the host (`rfd`, already a dependency, as Add
  project does) and the host reads the chosen paths itself. Both end in one core call that hashes,
  validates and installs the object, then records the draft revision.

### Limits (core-enforced, typed `limit` refusals; the interface pre-checks for instant feedback)

- Images: PNG, JPEG, GIF (first frame), WebP; recognised by magic bytes, not by name. ≤ 5 MB each
  (fits Claude's 10 MB base64 limit), ≤ 8000 px a side.
- Other files: any type except folders and links, ≤ 20 MB each. Text-like and PDF files are useful; the
  agent decides what it can read.
- ≤ 10 attachments and ≤ 32 MB in total per message.
- Pasted images are named `image.png`, `image-1.png`, … ; dropped and picked files keep their names.

### How each provider gets them

The capture (`agent/capture.rs`) copies the triggering message's attachments into the turn folder the
provider already reaches (next to `turn-context.json`, `TurnPaths`) as `attachments/<n>-<name>`, and the
manifest lists them (frozen run input; the run reference query keeps their objects while the run lives).
The untrusted context gains one entry, `peerspec_attachments`: name, type, size and path of each file.

| Provider | Images | Other files | If the model cannot read images |
|---|---|---|---|
| Codex app-server | `{"type":"localImage","path":…}` input items after the text (thread and steer use the same `input` array as skill items). Verify the schema as `prompt_protocol.rs` does for skills. | Path in `peerspec_attachments`; read with its tools | `model/list` `inputModalities` lacks `image` → Send disabled with a tooltip |
| Claude Code (stream-json) | `{"type":"image","source":{"type":"base64","media_type":…,"data":…}}` blocks before the text block in the user message (`claude/turn.rs`) | Path; its Read tool reads text, images and PDFs | All current Claude models read images |
| OpenCode (ACP) | `{"type":"image","mimeType":…,"data":…}` prompt blocks when `initialize` reports `agentCapabilities.promptCapabilities.image` (not read today: `acp/client.rs` checks `loadSession` only) | Path, or a `resource_link` block | No image capability → Send disabled with a tooltip |
| Fake provider | Records the input for e2e | | |

Earlier messages' attachments are not re-sent: the provider session already holds them. A fresh
context (new session, compaction) lists earlier attachments by name in the captured history only.
Messages to another person's agent: attachments travel only where that person can fetch them (see
guests); in the first increment the To chip's other agents refuse a message with attachments.

### Showing them

- **Composer** (`features/composer`): a `ComposerAttachments` tray rendered by `Composer.tsx` inside
  `.composer-box` above `SkillInput`; paste handling extends `SkillInput.handlePaste` (files in
  `clipboardData.files` are attachments, text keeps today's path); drop handlers on `.composer-box`
  with a panel-level `dragenter` for the ready border. Pending thumbnails use `blob:` URLs of the local
  `File`; after a reload they come from the asset protocol. `ComposerSession` owns the list.
- **Transcript**: `transcriptMarkup.ts` emits the attachments before the bubble as
  `<img data-ps-attachment="<digest>">` and file chips; `renderer_protocol.rs` gains the attribute
  (regenerate `renderer/protocol.json`), `renderer.js` resolves it through `peerSpecHostURL` and posts a
  new `openAttachment {messageID, index}` frame message; `reader.css` styles the gallery and chips.
- **Asset protocol** (`peer-spec-desktop/src/content`): a second route `/attachment/<digest>` served from
  the object store only for digests a message or draft of this store references, with the stored media
  type, `nosniff` and no `Content-Disposition` inline for non-images.
- **Preview**: a native dialog in the main window (`features/discussions/AttachmentPreview.tsx`, top layer
  `<dialog>`), not inside the sandboxed frame: arrows, Escape, Copy image (host writes the image to the
  clipboard), Open in default app (host writes a temp copy and uses the existing opener).
- **CSP**: the main window's `img-src` is `'self'` today; it needs the asset origin and `blob:`
  (`tauri.conf.json`, both CSP blocks).

### Guests (LAN collaboration, SPEC-009/018/019)

Minimum: attachments are kept on the device that sent them.

- A guest's composer has no paperclip; paste or drop of a file shows the standard dismissable notice
  ("Attachments can't be sent to a shared discussion you joined yet").
- In a shared discussion the host's messages replicate with attachment *metadata* (name, type, size)
  behind a new optional hello capability `message-attachments` (as `presence-activity` is negotiated);
  guests show them as file chips that cannot open (tooltip "Only on ‹host›'s device"). Older guests just
  see the text.
- Later: guests fetch image bytes through the existing objects path (`ObjectRequest`, 16 MB per object)
  once the host's authority serves attachment digests; guests' own uploads go with that.

### Deletion

Deleting a discussion or message removes its attachment rows; objects go with the next storage sweep
(Settings → Storage "Clear", or the routine sweep) once no record references them. Clearing a draft
or removing a pending attachment drops the reference the same way. Provider copies in the turn folder
go with the run's folder cleanup.

## Implementation slices (disjoint ownership, parallel after slice 1's types land)

1. **Core persistence** (`crates/peer-spec-core`): `attachments` module (validation, magic bytes, limits,
   install, `add_draft_attachment` / `remove_draft_attachment`, `Message.attachments`), schema upgrade
   to 37 in `storage.rs`, submission and follow-up copying, deletion, sweep references; focused tests.
   Publishes the DTOs first so others can build against `generated/bindings`.
2. **Core providers** (`agent/capture.rs`, `agent/providers/{codex,claude,acp}`, model capability reads):
   copies into the turn folder, input items per provider, image capability checks surfaced in
   `composer_state` (send unavailable reason), fake-provider recording; provider tests.
3. **Tauri host and IPC** (`crates/peer-spec-desktop/src/commands/composer.rs`, `content/`, `tauri.conf.json`,
   `desktop/src/ipc/composer.ts`): add-from-bytes and add-from-picker commands, remove, asset route,
   copy-image and open-attachment commands, CSP, `renderer_protocol.rs` attribute and frame message.
4. **Composer UI** (`desktop/src/features/composer/*`, Paperclip glyph in `components/icons`): tray,
   paste, drop states, picker button, remove, refusal notices, Send tooltip; `submissionDigest`.
5. **Transcript and preview** (`transcriptMarkup.ts`, `renderer/renderer.js`, `renderer/reader.css`,
   `features/discussions/AttachmentPreview.tsx`): gallery, chips, preview dialog.
6. **E2e** (`scripts/e2e/scenarios/composer-attachments.scenario.mjs`, README row): paste an image (CDP
   `Input.dispatchEvent` of a ClipboardEvent with a File built in the page), drop a file via a synthetic
   `DataTransfer`, remove one, send to the fake Codex and assert the `localImage` input item, open the
   preview, Escape; light and dark screenshots. Docs: `docs/features/discussions.md` entry.

Slices 4 and 5 touch only `desktop/src` and `renderer/`; 1 and 2 only the core; 3 only the host, its
config and `ipc/`. Order: 1 (types) → 2, 3, 4, 5 in parallel → 6.

## Decisions (user, 2026-10-22) — these override the text above

1. **Direction A**, with many attachments looking good:
   - Composer tray: one row of 48 px tiles that wraps to a second row when narrow (max 10 attachments, so
     at most two rows at typical widths); never a horizontal scrollbar hiding tiles.
   - Sent message: images in the 2-column grid, at most 4 tiles shown; when there are more, the 4th tile
     shows the image dimmed with a "+N" overlay and opens the preview at that image. File chips wrap
     under the images; more than 4 files collapse behind a "+N files" chip that expands in place.
   - Preview filmstrip shows all images of the message.
2. **Big screenshots shrink on add**: images longer than 2576 px on either side are scaled down in the
   interface (canvas) before their bytes are sent, keeping the type (PNG stays PNG; JPEG/WebP re-encode at
   high quality). The core still validates and refuses anything over the limits.
3. **Guests see attachments from the start**: a shared discussion replicates attachment metadata, and the
   guest fetches the image/file bytes from the host through the existing object path, so guests get
   thumbnails, preview and open-in-app like the host. Guests *sending* attachments is not in this
   increment: the guest's paperclip is disabled with a tooltip, paste/drop of files is ignored with the
   standard dismissable notice.
4. **Models that can't read images**: Send is disabled with a tooltip while the tray holds an image;
   non-image files still work for every provider (the agent reads them by path), so the paperclip stays
   enabled. If the chosen provider/model can take no attachments at all, the paperclip is disabled with a
   tooltip. Image tiles get a small warning badge when the current model can't read them.
5. **Switching provider or model in a discussion that already has images**: earlier images stay visible
   in the transcript unchanged. They are never re-sent as images; a fresh provider context (other provider,
   new session, compaction) lists earlier attachments by name, type and file path in the captured
   history, so any agent can open them with its own tools. Nothing blocks the switch.
6. **Steer now** with attachments is disabled (tooltip) in this increment; the message waits for the turn.
7. **Picker**: the paperclip uses the interface's own file input so all three entry points (paste, drop,
   picker) give `File` objects and share one path (shrink → bytes over IPC → core). If the CEF window
   can't open the web file dialog, the host's `rfd` picker returns the chosen files' names and bytes to
   the interface instead.
9. **Remove (×) control on pending tiles must look polished** — the mockup's version is not good enough:
   an 18 px circle anchored on the tile's top-right corner (centre slightly outside the tile, about
   −5 px), solid neutral fill that contrasts with any image (dark translucent in light mode, light on
   dark), a 1.5 px-stroke SVG cross centred optically (not a text "×" glyph), a 1.5 px ring in the
   composer background colour so it separates from the image, shown on tile hover/focus, and its own
   hover state; hit target ≥ 24 px. Verify it at 100 % and 150 % scale in light and dark screenshots.
8. **No new dependencies.** Image header parsing (type, width, height) is hand-written in the core;
   base64 for Claude Code uses an existing encoder in the codebase or a small local one.

## Open decisions (plain language) — resolved above

1. **Big screenshots:** shrink images wider or taller than 2576 px when you add them (what the models do
   anyway; the preview then shows the smaller copy), or keep the original and refuse images over 5 MB?
   Recommended: shrink on add, keep originals under the limit untouched.
2. **People who joined your shared specification:** should they see only the names of your attachments
   for now (images later), or should images show for them from the start (a larger first increment)?
   Recommended: names only first.
3. **Models that can't read images:** when the chosen model takes text only, should Send be disabled
   with a tooltip (recommended), or should the message go with the images passed as file paths the
   agent may open itself?
4. **Steer now with attachments:** disabled in the first increment (the message waits for the turn to
   end), or worth doing for Codex only now?
5. **Direction:** A as recommended, or B/C, or A with B's whole-panel drop target?
