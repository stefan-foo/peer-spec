# PeerSpec extension SDK

A PeerSpec extension can open your existing file format in the document reader, add commands to a discussion, or expose your workflow's checks and tools to a local agent. The repository file remains the source. The extension is a separate ZIP installed on each computer.

## Port an existing workflow

Building with a coding agent? Give it a sample file, describe how your team reviews it, and point it to this guide at `sdk/plugins/README.md`.

| What you already have | How to connect it |
| --- | --- |
| A browser view for a text format | Package its built HTML, JavaScript, styles and images. Register its HTML entry and file suffix in `[[contributes.viewers]]`. Feed the saved source from `PeerSpecViewer.onLoad` into your existing parser and drawing code. Bundle assets locally and move any server-dependent work into a program. |
| A converter for local files | Add a [project import](#project-imports) to prepare one JSON document for review. |
| A checklist of steps you give an agent | Declare a namespaced slash command in `[[contributes.commands]]`. The selected command supplies instructions for that turn. Either extension kind can contribute commands. [Agent commands and activation](#agent-commands-and-activation) |
| A CLI or library that analyzes or transforms a document | Ship an executable that accepts the [program request protocol](#program-extensions). Wrap your existing parser or CLI behind it. Use `request` for computed results or `edit` for a user-initiated change to the open file. |
| A check that must pass before a proposed file can be accepted | Register the viewer's suffix in `[[contributes.validators]]` and dispatch the program's `validate` method to the existing checker. Return findings against the supplied proposed text and base. [Validating a proposal](#validating-a-proposal) |
| Tools an agent needs to inspect or change the specification | Declare `[contributes.agent_tools]` and implement a stdio MCP server in the packaged executable's `mcp --root <directory>` mode. Add a short `[contributes.agent_notes]` entry if the agent needs format conventions or tool instructions. [Agent commands and activation](#agent-commands-and-activation) |

## Build and install a viewer

This example turns a plain-text checklist into a list with a completion count. Create a folder named `checklist` containing four files. Copy [viewer.js](viewer.js) into it and add the three files below.

**`plugin.toml`**

```toml
schema_version = 1
id = "checklist"
name = "Checklist"
version = "1.0.0"
publisher = "Example team"
kind = "view"

[[contributes.viewers]]
suffix = ".checklist.txt"
entry = "viewer.html"
```

**`viewer.html`**

```html
<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Checklist</title>
  <script defer src="viewer.js"></script>
  <script defer src="checklist.js"></script>
</head>
<body>
  <h1>Checklist</h1>
  <p id="summary"></p>
  <ul id="items"></ul>
</body>
</html>
```

**`checklist.js`**

```js
PeerSpecViewer.onLoad(({ document: file }) => {
  const lines = file.source.split(/\r?\n/).filter(line => line.trim());
  const list = document.getElementById("items");
  let completed = 0;
  list.replaceChildren();
  for (const line of lines) {
    if (/^\[x\]\s/i.test(line)) completed++;
    const item = document.createElement("li");
    item.textContent = line;
    list.append(item);
  }
  document.getElementById("summary").textContent = `${completed} of ${lines.length} complete`;
});
```

From the PeerSpec repository root, with Node 18 or later and the `checklist` folder in that directory, run the local packager. It uses only Node's standard library.

```sh
node sdk/plugins/package.mjs checklist checklist.zip
```

In the desktop app, open **Settings → Extensions → Install from file…** and choose `checklist.zip`. Compare the SHA-256 printed by the packager with the full checksum in the dialog's tooltip, check the publisher and file suffix, then choose **Install**. Save the following as `release.checklist.txt` in a specification and open it in the document reader. You should see both items and **1 of 2 complete**.

```text
[x] Document the current behavior
[ ] Review the proposed change
```

Turn off Checklist in Settings to read the same file as source. To distribute an update, retain the manifest ID, increment its version and package again. Installing the new ZIP displays the installed version it will replace.

## Manifest

Place `plugin.toml` at the ZIP root. Both the [packager](package.mjs) and the [host manifest reader](../../crates/peer-spec-core/src/plugins/manifest.rs) check the declaration.

- Use `schema_version = 1`. IDs use 1–64 lowercase ASCII letters, digits or hyphens and start with a letter or digit. Versions have three decimal parts, each at most nine digits with no leading zeros.
- A `view` extension needs at least one viewer. A `program` extension needs an executable for at least one system and may omit the viewer if it contributes only agent commands, notes or tools.
- `name` and `publisher` are required; `description` is optional. Each is non-empty, has no control characters
  (including tabs and line breaks) and is at most 128 characters (`description`: 1,024).
- `suffix` starts with `.` followed by lowercase letters, digits, `.`, `-` or `_`; it is at most 64 characters and does
  not end with `.`. Each suffix may appear once in a manifest. `.md`, `.markdown`, `.png`, `.jpg`, `.jpeg`, `.gif` and
  `.webp` are built in and cannot be claimed. Only one enabled extension can claim a suffix; the longest claimed
  suffix wins. File-name matching is case-insensitive.
- `entry` is a path inside the package ending in `.html` that exists there.
- Unknown keys and contribution points are refused. `plugin.toml` is UTF-8 text of at most 64 KiB. The packager reads
  strings, integers, booleans and one-line arrays of quoted strings. Use the table and array-of-table forms shown here.

### Project imports

Add a project menu action when a person needs to create or update a document from local files.

```toml
[[contributes.viewers]]
suffix = ".records.json"
entry = "viewer.html"
import_label = "Import records"
import_file = "Data.records.json"
import_entry = "import.html"
private_state = true
```

Declare all three `import_*` fields together. Give the action a label of up to 64 characters and a packaged HTML page separate from every viewer entry. Use one portable filename at the folder root. Its stem starts with an ASCII letter or digit and allows letters, digits, `_` and `-` up to 64 characters. The suffix must be `.<tag>.json`, with a lowercase letter first and only lowercase letters, digits, `_` and `-` in the tag. Reserved filenames are refused. Omit `private_state` if the viewer needs no local records or copies.

After the person [chooses a destination](../../docs/features/projects-and-catalog.md#import-with-an-extension), the import page receives the folder title, appearance, byte limit and current source (`null` for a new folder). Load `viewer.js` on this page. Use a file input and parse only selected files. Both the importer and its associated private viewer may use a `blob:` worker.

This example records file sizes. Withdraw the preview when inputs change and preserve the existing fields on update.

```js
PeerSpecViewer.onImport(({ source }) => {
  const previous = source === null ? { records: [] } : JSON.parse(source);
  const input = document.querySelector('input[type="file"]');
  input.onchange = () => {
    PeerSpecViewer.prepareImport(null);
    if (!input.files.length) return;
    const additions = Array.from(input.files, file => ({ size: file.size }));
    const records = [...previous.records, ...additions];
    PeerSpecViewer.prepareImport({
      source: JSON.stringify({ ...previous, records }),
      summary: `Save ${records.length} records`,
    });
  };
});
```

Supply a JSON object serialized within `maxBytes` (2 MiB UTF-8) and a nonblank summary up to 512 UTF-16 units. With `private_state`, the preview may include `files: [{ digest, bytes }]` for [local copies](#private-document-data), up to 64 entries and 128 MiB combined. PeerSpec freezes the destination and exact source for review. Only the person's confirmation can create the document or replace the reviewed revision. Copies are saved after the document.

### Revealing generated images

A program viewer can opt in with `reveal_artifacts = true` alongside `requests = true`.
When `load.capabilities.revealArtifact === true`, call `await PeerSpecViewer.revealArtifact(id)`
from the person's reveal action. The id contains 1–128 ASCII letters, digits, underscores or
hyphens. It is opaque to the host: the frame sends only
`{type: "peer-spec/reveal-artifact", id: requestId, artifactId: id}`; paths, URLs and method
names are refused. The promise resolves without a value, or rejects with the usual request error.
It shares the frame's four-request in-flight limit. Older hosts do not advertise the capability;
the SDK rejects instead of silently ignoring the action. Older hosts also reject a manifest
containing the new opt-in, so packages using it require a supporting PeerSpec version.

The core checks the current document, revision, enabled viewer and opt-in, then calls the
installed program's fixed `artifact.resolve` request with `{id}` and the saved document.
The program must resolve its own artifact namespace and answer exactly `{path: absolutePath}`,
with no other fields. Normal program request time and output limits apply; the path is at most
4096 UTF-8 bytes. The core rechecks the document and installation and accepts only a local,
regular, single-link PNG, JPEG, GIF or WebP file whose signature matches its extension. It
opens the path component by component without following symlinks or redirecting reparse points,
and refuses network filesystems. The host reveals the checked file in the native file manager;
it does not execute or open the image. Review previews never advertise or forward this capability.

### Program extensions

Keep the viewer and file format from the example. Change `kind` to `"program"`, put your built executable under `bin/`, and replace the existing viewer declaration with the one below. Each optional contribution corresponds to something your code implements. This fragment declares a Windows x64 binary.

```toml
[program]
windows-x86_64 = "bin/checklist.exe"

[[contributes.viewers]]
suffix = ".checklist.txt"
entry = "viewer.html"
requests = true                # optional, default false: the viewer may call PeerSpecViewer.request
preview_methods = ["count"]    # optional, needs requests: the methods answered while the viewer draws one side of a change
edits = true                   # optional, default false, needs requests: the viewer may change the document (PeerSpecViewer.edit)

[[contributes.validators]]     # Accept waits until the program finds no error in a proposed file
suffix = ".checklist.txt"      # must also be claimed by one of this extension's viewers

[contributes.agent_tools]      # empty: the program serves MCP tools to agents (`<program> mcp --root <dir>`)

[contributes.agent_notes]
text = "Checklist items start with [ ] or [x]. Keep existing items and their order when adding a new item."
```

For example, a viewer can call `PeerSpecViewer.request("count", {})` to ask the program to count completed entries. To port a CLI that normally accepts a file path, pass `document.source` to its parser or write the supplied text to a temporary input file. Review can supply proposed text that has never existed on disk. A request for `draft.checklist.txt` could read and write these exact JSON objects.

```json
{"version":1,"method":"count","params":{},"document":{"path":"draft.checklist.txt","source":"[x] Confirm units\n[ ] Review scope\n"}}
```

```json
{"result":{"complete":1,"total":2}}
```

Use stdout for the single JSON answer and stderr for diagnostics. The program runs under the user's OS account. The temporary working folder, filtered environment and process limits do not restrict its filesystem or network access like the viewer sandbox. Ship a program only when the workflow needs it. [One-shot process contract](../../crates/peer-spec-core/src/plugins/program.rs)

- `preview_methods` is a one-line array of at most 16 distinct request methods and needs `requests = true`; see [Review previews](#review-previews).
- `edits = true` lets the viewer change the documents it draws through its program and needs `requests = true`; see
  [Changing the document](#changing-the-document). Without it the viewer never edits.
- `[program]`, `requests = true`, `validators`, `agent_tools` and `agent_notes` need `kind = "program"`. A program
  extension needs `[program]`; viewers are optional.
- The program target keys are `windows-x86_64`, `macos-aarch64` and `linux-x86_64`. Include a working binary for each target you support and document any required local runtime. A package without a matching program can install but stays inactive with "This extension has no program for this computer." On macOS and Linux, PeerSpec marks the installed program executable.
- The program answers one request per run: `<program> request` reads one JSON object on stdin,
  `{"version": 1, "method", "params", "document": {"path", "source"}}` (`document` only when the request is about a
  file), and writes one JSON object on stdout, `{"result": ...}` or `{"error": {"message": "..."}}`, with exit status 0.
  It runs in a new empty folder (also its `TEMP`, `TMP` and `TMPDIR`) that is removed afterwards, with only `PATH`,
  `SystemRoot`, `HOME`, `USERPROFILE` and `LANG` from the environment. Requests are at most 8 MiB, answers at most
  8 MiB, stderr is kept (64 KiB) for the log only, and each run has 10 seconds. An explicit error response displays its message.
  A timeout, nonzero exit, or malformed response is reported as `<name> did not answer`.
- On Windows, `[program] request_mode = "session"` opts viewer requests and edits into a host-owned
  `<program> serve` process. It first writes `{"id":"ready","answer":{"result":{"ready":1}}}`. Each later line is
  `{"id":"<host UUID>","request":<the existing v1 request>}` and must receive exactly one
  `{"id":"<same UUID>","answer":{"result":...}}` (or `answer.error`) line. Calls are serialized with the existing
  10-second/8-MiB limits. A caller cancellation drains its reply; a timeout or corrupt stream retires the session without
  replaying the call. EOF, disable, replacement, uninstall and app close end the owned process tree. Background descendants
  must remain in its job; no process breakaway is allowed. Validators still run as one-shot requests. An older host rejects
  the unknown opt-in. Sessions currently refuse on platforms without the implemented Windows containment contract.
- `request_snapshots = true` in a viewer contribution attaches private request-time images to background agent asks from that viewer.
  The trusted parent/native host identifies and crops its frame; the sandbox supplies neither crop coordinates nor bytes.
  Images and explicit failures follow the local request context, not ordinary attachments or shared authored text. They are
  delivered only through the authenticated `look_at_view` tool when requested; no structured Markdown reply is required.
### Validating a proposal

The host calls the installed program before accepting a proposal that changes a file with a registered validator suffix. Connect `validate` to your existing checker and report problems against the supplied source. For a clean file, return `{"result":{"problems":[]}}`. This gate applies to proposal acceptance. Users' own edits, including edits from your viewer, take effect directly. [Review gate](../../crates/peer-spec-core/src/plugins/validation.rs)

- A validator gets method `validate` with the proposed text as `document` and `params: {"base": <current text or
  null>}`, and answers `{"problems": [{"severity": "error" | "warning", "message", "element"?, "line"?, "column"?}]}`.
  Any error, or a program that does not answer, blocks accepting the proposal; warnings do not. When the errors are
  in an agent's proposal, PeerSpec sends them back to that agent to fix, up to three times per message of the
  person; a program that does not answer is not retried.
- A validator may also answer `changes`, the invariants and rules the proposed text adds, changes or removes compared
  with `base`: `[{"group", "change": "added" | "changed" | "removed", "element", "id", "text", "before"?}]`. `group`
  is a plain label such as `"Invariants"` or `"Rules"`, `element` the id of the element that owns the sentence, `text`
  the new sentence (the removed one for `removed`) and `before` the old one, present exactly for `changed`. Leave it
  out or empty for a new file or when nothing changed. Review shows these changes on the suggestion; they never decide
  whether it can be accepted. At most 200 entries; `text` and `before` longer than 500 characters are cut. A
  malformed `changes` list (more entries, a missing or extra `before`, an unknown `change`) makes the whole answer
  malformed: the proposal cannot be accepted, as when the program does not answer.

### Agent commands and activation

Both view and program extensions can declare slash workflows:

```toml
[[contributes.commands]]
name = "review"
description = "Review open checklist items"
instructions = "Identify the open items that cannot yet be verified. Ask for the missing decisions before marking anything complete."
```

The command in this example appears as `/checklist:review`. The manifest ID namespaces the command, including when its name matches a built-in command. Names follow the extension ID
syntax and must be unique within that extension. Descriptions are
nonempty single-line text of at most 1,024 characters; instructions are nonempty single-line text of at
most 8,000 characters. Commands require a new app that recognizes `contributes.commands`; older packages
without the contribution remain readable. Older apps reject the unknown contribution explicitly.

The slash menu always shows the extension's name. A selected command is stored as a canonical Markdown
link in the existing message body, so drafts, copy/paste, editing and history retain its identity. A typed
`/extension-id:command` outside code, links and quotes invokes the same workflow. Missing or disabled
selections in the current request are refused before the agent starts. Turning off or removing an extension
ends activation from historical commands without changing their messages.

Installation and enabling alone do not supply agent notes or tools. A human command activates its
extension for the discussion's follow-up turns; only the current invocation supplies its command task
instructions. An agent request anchored to, or explicitly referencing, a document activates the enabled
extension that owns that document's suffix. Loading the view alone starts no agent or MCP server. Other extension notes
and tools stay absent. Commands aimed at a live turn must be queued for the next turn so their tools can
be loaded safely. If the tools change, a normal turn starts a fresh provider session and replays the
captured discussion while retaining its local history. Compact now may require that normal turn first.
Native OpenCode 2.x receives notes only for document work; an explicitly selected command whose extension
contributes tools is refused with a provider alternative. ChatGPT, Claude Code and OpenCode 1.x via ACP support
these tools. Existing source, sandbox and review boundaries still apply.

The agent gets a stdio MCP server named `peerspec-<extension-id>`. Its executable receives `mcp --root <directory>`, where the directory is the working root of that agent session. Port your tool handlers to that entry point and resolve document paths against the supplied root. A turn may work in an isolated copy. Implement path and operation checks in tools that read or write files and respect the turn's edit permissions. [Agent activation and MCP transport](../../crates/peer-spec-core/src/agent/extensions.rs)

With `request_mode = "session"`, the host appends `--host-session` to the MCP invocation. When the host supplies `PEER_SPEC_TOOLS_URL` and `PEER_SPEC_TOOLS_TOKEN`, the tool server can forward `extensions/request` through that authenticated bridge to the session. Keep the token inside the tool process. [Session arguments](../../crates/peer-spec-core/src/agent/capture.rs) and [bridge request handling](../../crates/peer-spec-core/src/agent/tools.rs).

## Messages

The viewer page runs in a sandboxed frame and talks to PeerSpec only through `postMessage`. `viewer.js` does this for
you:

1. The frame posts `{type: "peer-spec/ready"}` to its parent when `viewer.js` starts.
2. PeerSpec answers with `{type: "peer-spec/load", version: 1, document: {path, source, revision}, appearance, capabilities,
   pointerMode, viewState, preferences, fullScreen, asks}`, where `appearance` is `"light"` or `"dark"`, and sends it again whenever the
   file's revision or the appearance changes.

```js
PeerSpecViewer.onLoad(({ document, appearance }) => {
  // document.path, document.source (the saved text), document.revision (content digest)
  // Redraw from scratch: this is called again for each new revision.
});
```

Messages from any window other than the parent, with another type or another version, are ignored. A callback
registered after a load already arrived is called at once with the latest one. A viewer can change the open project
file through its program when [editing is enabled](#changing-the-document).

### Requests

A viewer of a program extension with `requests = true` can ask its program about the document shown:

```js
const counts = await PeerSpecViewer.request("count", {});
```

`viewer.js` posts `{type: "peer-spec/request", id, method, params}`; PeerSpec runs the program's `request` with that
method, the params and the document's saved text, and answers `{type: "peer-spec/response", id, result}` or
`{type: "peer-spec/response", id, error: {message}}`. The promise resolves with `result` or rejects with an `Error`
carrying the message. `method` matches `^[a-z][a-z0-9_.-]{0,63}$`, `params` is JSON of at most 1 MiB, and at most four
requests wait at once; more are refused at once. A request made while the file changes is refused; ask again after the
next load.

### Changing the document

A viewer of a program extension that opts in with `edits = true` in its `[[contributes.viewers]]` entry can change the
document it shows as the person's own change: written at once, with no agent turn, kept in Version history and undoable
like any edit the person makes in the app. The program computes the new text:

```js
PeerSpecViewer.onLoad(({ capabilities }) => {
  renameButton.disabled = !capabilities.edit;
});
const { changed, change, summary } = await PeerSpecViewer.edit("rename", { from: "Order", to: "Purchase" });
// later, for an Undo of your own:
if (change !== null) await PeerSpecViewer.undoEdit(change);
```

- `edit(method, params)` posts `{type: "peer-spec/edit", id, revision, method, params}` with the shown revision. PeerSpec runs the program's `request` with that method, the params and the document's saved text, exactly as for
  `request` (same limits and sandbox). Its `result` must be `{source, changed, summary?}`: the document's whole new text,
  whether it differs from the text sent, and an optional summary for Version history (at most 200 characters are kept;
  without one it reads "Changed in ‹extension›"). Any other result is refused with a readable message.
- When `changed` is true, PeerSpec writes `source` as the person's own change at the shown revision and answers
  `{changed: true, change, summary}`, where `change` is the Version history entry. A new load with the new revision
  follows, as for any change of the file. When `changed` is false nothing is written and the answer is
  `{changed: false, change: null, summary}` (the program's summary or `null`).
- `undoEdit(change)` posts `{type: "peer-spec/undo-edit", id, path, change}` with the shown document's path and
  resolves with `null` once the change is undone. It is accepted only for an own change of the shown document; one sent
  for a document no longer shown is refused.
- Both reject with a readable message when nothing was written: the document changed since the load (load again and
  retry), the program's error, a malformed answer, a change already undone. Own changes are not checked by the
  extension's validator; that review gate applies to agent proposals.
- Check `capabilities.edit` first. It is true when the viewer opts in with `edits = true` (which needs a program and
  `requests = true`) and the document takes the person's own changes now; it is false without the opt-in, on older
  hosts, during a review preview, on a guest's copy of a shared specification and while an agent result for the file is
  on screen.

### Review previews

When an agent changes a file the viewer draws, the review page can show the file's before and after, each in your viewer.
The viewer is loaded as for any document (`path`, `source`, `revision`), but the text is one side of the change, not a file
on disk, and it has no save, reference or refine actions. Its `request` calls go to the program with that side's text,
and only for the methods named in `preview_methods`; any other method is rejected with an error message. Name only
methods that read the document they are sent (no jobs, no settings). A viewer without `requests` is previewed from its
load alone; one with `requests` and no `preview_methods` is not previewed. View state is not kept for a side.

### View state and preferences

For viewers without [private document data](#private-document-data), PeerSpec keeps session state and extension preferences.

```js
PeerSpecViewer.onLoad(({ document, viewState, preferences }) => {
  // viewState: what saveViewState kept for this document, or null
  // preferences: what savePreferences saved for this extension, or null
});
PeerSpecViewer.saveViewState({ zoom: 2, scroll: 480 });
PeerSpecViewer.savePreferences({ grid: true });
```

- View state is per document and lasts until the app quits; it is never written to disk. `saveViewState(state)` posts
  `{type: "peer-spec/view-state", path, state}` with the shown document's path and replaces what was kept for it;
  later loads of that document carry it as `viewState`. Saving sends no load. `state` is JSON of at most 256 KiB;
  larger state is ignored. PeerSpec keeps the 100 most recently saved documents. It does nothing before the first
  load.
- Preferences persist per extension, across restarts, and are shared by all its documents and windows.
  `savePreferences(preferences)` posts `{type: "peer-spec/preferences", preferences}`; it throws a `TypeError` unless
  `preferences` is a plain object, and PeerSpec ignores one larger than 16 KiB as JSON. Every later load carries the
  latest preferences, also after another window saved them. A load sent before PeerSpec has read them carries `null`,
  and a new load follows once they are read. Uninstalling the extension removes them.

Both default to `null` with an older host.

### Private document data

A `view` extension can set `private_state = true` on a viewer without `request_snapshots`. In a trusted project or an accepted guest copy, check `capabilities.privateState` and the `privateState` handle on each load. Review previews have no handle. Discard stale handles on navigation or revision changes.

- `await privateState.read()` returns `{ version, value }`. Both fields start at `null`. Pass the last version to `await privateState.save(version, value)` and keep the returned snapshot. If another window saved first, reread and reconcile the edits. Saving `null` clears the value and returns a new version.
- For continuous edits, call `await privateState.autosave(value)` with a complete object after a successful `read()`. PeerSpec serializes writes, combines pending snapshots and returns `{ version }`. Accepted snapshots stay with their original document across navigation. A conflicting write from another window still fails. Read again before resuming after an error.
- If an autosave failed, a successful read of the same revision can include `unsaved` alongside the persisted `value`. Let the user compare and choose before replacing either copy. A successful save after that read clears the recovered copy. Recovery holds the four most recent interrupted documents in memory for this window and ends when the window closes.
- Use a plain JSON object up to 8 MiB in UTF-8. Each extension has room for up to 512 records and 128 MiB on disk, including cleared records.
- `await privateState.saveFile(digest, blob)` stores an immutable copy of 1 byte to 32 MiB. Include the lowercase SHA-256 digest as a double-quoted string in the current source. PeerSpec verifies the bytes. `await privateState.readFile(digest)` returns a `Blob`, or `null` for a missing copy. A corrupt copy causes the read to fail. Files have a separate limit of 512 copies and 512 MiB per extension. Clearing the JSON value leaves the files in place.

Data stays on this device, scoped to the extension ID, specification and document path. It survives edits and extension updates. Keep personal fields out of shared source. With private data enabled, PeerSpec ignores view-state and preference writes and blocks background asks, decisions, references and refinement. Use a reviewed draft to share a selection.

### Reviewed drafts and links

Use nonempty source ranges `{ start_utf16, end_utf16 }` in the current document. Check the corresponding capability on each load. Handle cancellation and stale selections without retrying automatically.

- With `capabilities.compose`, call `PeerSpecViewer.compose(selection, { recipient: "agent", message, context: { label, instructions } })` for a private question. Provide a label of up to 160 characters and instructions of up to 16 KiB UTF-8 for review. PeerSpec adds `/ask` for an answer-only request.
- For a shared discussion, use `recipient: "peers"` and omit `context`. Hide the action if `capabilities.peerDraft` is absent. Only `"images"` permits group attachments. Joined guests have `"text"` when they can comment.
- The message is limited to 16 KiB UTF-8. Optional `images` accepts up to ten JPEG or PNG blobs, 2 MiB each and 6 MiB combined. Each image must fit within 4,096 pixels per side and 16 million pixels total. PeerSpec attaches the JPEGs shown for review, without the original filenames or metadata. **Open draft** keeps the message unsent and refuses to replace existing work.
- With `capabilities.openLink`, call `PeerSpecViewer.openLink(selection)` for a complete, literal HTTPS address. PeerSpec rejects partial or ambiguous ranges and embedded credentials. It shows the normalized destination and asks before opening the browser.

### Referencing source in chat

For a selected element, check `capabilities.reference`, `refine`, `refineContext`, `ask` and `askContext` on each load. They can
change while the document revision stays the same. Treat missing capabilities as unavailable.

The load callback also receives optional `pointerMode: "own_agent" | null`. Enable agent pointing if
`capabilities.refine` or `capabilities.compose` is true. In this mode, an explicit click on a passage
or element can call `refine` with its source range when available. Private viewers use `compose`
for a reviewed draft. Pointing never grants direct agent access. With a null or absent mode, keep
ordinary selection. Mode changes arrive as loads without changing the source revision. Preserve
the selection, zoom and reading position. A load by itself must never create a draft.
Use `PeerSpecViewer.setPointerMode("own_agent")` to request agent pointing or `setPointerMode(null)`
to leave it. This sends `peer-spec/pointer-mode` with the displayed path and revision; the host accepts
only its own frame and current document, and confirms the mode in a load. Older hosts ignore the request.
Handle A and Escape after local dialogs and menus, and keep A available for typing in text fields.

```js
// Offsets are JavaScript string indices in document.source; the end is exclusive.
await PeerSpecViewer.reference({ start_utf16: start, end_utf16: end });
await PeerSpecViewer.refine({ start_utf16: start, end_utf16: end });
// Optional private context for a pointed selection; requires capabilities.refineContext.
await PeerSpecViewer.refine(
  { start_utf16: start, end_utf16: end },
  { context: { label: "Review scope", instructions: "This item is still open in the current checklist." } },
);
```

`reference` adds the core's passage-reference chip to the open chat composer. Open a discussion or draft first.
Passage references retain the core's 4 KB quote limit; an oversized selection returns an explicit error.
`refine` opens an unsent draft addressed to the user's agent and anchored to that source passage. It does not send a
message, start an agent or save edits to the document. Both promises reject with an actionable error when unavailable.
Optional `context` follows the same label/instruction bounds as `ask` below. The host's `start_viewer_draft` operation
keeps the validated source and context with the unsent draft; its composer and source header show the readable label.
The SDK requires `capabilities.refineContext === true` and explicitly rejects context on an older host. A plain
`refine(selection)` remains compatible with existing hosts.

The SDK posts `{type: "peer-spec/selection", id, action: "reference" | "refine", path, revision, selection, context?}` (`context` only for `refine`) and waits
for the normal `peer-spec/response`. The host accepts only its own viewer frame, the currently displayed path and
revision, and a nonempty in-bounds UTF-16 range that does not split a surrogate pair. The core validates the source
revision again before creating a reference or draft. The viewer supplies no quoted text or destination path. These
actions do not require program requests or grant the frame access to the parent window.

### Asking the agent in the background

`ask` sends the person's request about a passage to their own agent in the background. They can continue working in the viewer.

```js
const { discussion, conversation } = await PeerSpecViewer.ask(
  { start_utf16: start, end_utf16: end },
  "What would count as completing this item?",
  {
    conversation: "continue", // or "new"
    context: {
      label: "Review scope",
      instructions: "This item is still open in the current checklist.",
    },
  },
);
// conversation: "continued" (the next message of the ongoing discussion) or "started"
```

- `"continue"` (the default) goes to the viewer's ongoing discussion of the document: the newest discussion your viewer
  started on it with `ask` that is not resolved or deleted. The host retains the exact source passage separately for
  the agent; the person's message contains only `text`. Without an ongoing discussion, a new discussion starts.
  `"new"` always starts one. Which discussions a viewer started is kept by PeerSpec, also across restarts.
- A new discussion is anchored on the passage, goes to the person's own agent with their default model and applies the
  agent's changes directly (Apply directly); the person undoes them from the change card or from your viewer. A continued
  discussion keeps its own settings.
- An empty document has no passage: ask with the empty range `{start_utf16: 0, end_utf16: 0}` to ask about the
  document as a whole. A new discussion is then a discussion of the specification with the document retained as agent
  context instead of an anchor. An empty range in a document with text is refused.
- Optional `context` separates machine instructions from the person's words. `label` is a nonblank human description
  of at most 160 Unicode characters; `instructions` is nonblank and at most 16 KiB of UTF-8. The host stores these with
  its own validated source reference, preserves them through queueing, editing and retries, and freezes them as untrusted
  agent context. Chat, drafts and queued follow-ups show only the label. Do not put source JSON, viewer state or tool commands
  into `text`. The viewer cannot replace the source captured by the host. Context attachments stay on this device; other
  participants in a shared discussion receive the clean message and original discussion anchor, without per-message labels.
- Context needs `capabilities.askContext === true`. The SDK rejects a context-bearing request on an older host with an
  update message; it never silently discards context. Existing calls without `context` continue to work. This is an additive
  extension of the version 1 transport; old stored messages are not rewritten.
- `text` must not be blank and has at most 4000 characters. The promise rejects with a readable message when nothing was
  sent: no agent set up, the document changed, the extension no longer draws it, the person cannot ask the agent in this
  specification. A request during the discussion's turn is queued for the same agent. Check `capabilities.ask` first; it is false on older hosts,
  during a review preview and while the person cannot ask the agent.
- The SDK posts `{type: "peer-spec/selection", id, action: "ask", path, revision, selection, text, conversation, context?}`; the
  answer's `result` is `{discussion, conversation}`.

PeerSpec then tells the frame about every discussion the viewer asked in on the document:

```js
PeerSpecViewer.onLoad(({ asks }) => drawChips(asks)); // newest first
PeerSpecViewer.onAgent((ask) => updateChip(ask));
// ask: {discussion, state: "cooking" | "done" | "failed" | "stopped" | "closed",
//       result: null | {state: "ready" | "applied" | "kept" | "discarded" | "undone", otherFiles}, undo}
```

`peer-spec/agent` (`{type: "peer-spec/agent", discussion, state, result, undo}`) arrives whenever one of them changes
from what the last load or message said; it never comes with a load, and a load's `asks` is not repeated as messages.
`state` is the agent's turns: `cooking` while one runs or waits, otherwise how the latest ended. `result` is the
discussion's newest change: `applied` when the agent changed the files directly, `ready` when it waits for Keep or
Discard (the person switched the discussion to Review first), then `kept`, `discarded` or `undone`. `undo` is true while
PeerSpec can take that change back from the files. State `closed` (with `result: null`, `undo: false`) says the
discussion is no longer listed: it was resolved or deleted, or newer ones pushed it off the list. The SDK then drops it
from the latest load's `asks`; drop its chip too.

```js
PeerSpecViewer.openDiscussion(discussion); // shows it in the Discussions panel (the person's choice)
await PeerSpecViewer.decide(discussion, "undo"); // or "keep" / "discard" for a ready change
```

`openDiscussion` posts `{type: "peer-spec/open-discussion", discussion}`; `decide` posts `{type: "peer-spec/decision", id,
discussion, decision}` and resolves with `null`. Both work only for discussions the viewer asked in on the shown
document. `decide` rejects with the reason when the change has to be decided in the discussion instead: a change of
several files, a file edited since the agent's turn (Undo then asks Keep mine or Restore there), or one already decided.

### Full screen

A viewer can offer full screen. The window then shows only the viewer, without the navigator, the
document bar and the docked Discussions panel, which floats over the viewer when opened (title bar button,
Ctrl+Shift+D, or `openDiscussion`).

```js
let isFullScreen = false;
PeerSpecViewer.onLoad(({ capabilities, fullScreen }) => {
  isFullScreen = fullScreen;
  fullScreenButton.hidden = !capabilities.fullScreen;
});
PeerSpecViewer.onFullScreen((on) => {
  isFullScreen = on;
});
fullScreenButton.onclick = () => PeerSpecViewer.setFullScreen(!isFullScreen);
```

`setFullScreen(on)` posts `{type: "peer-spec/full-screen", on, path}` with the shown document's path (one for a document
no longer shown is ignored); PeerSpec decides and answers `{type: "peer-spec/full-screen", on}` when it changes from
what the last load said (`onFullScreen`), and every load carries `fullScreen`. The host's full screen command (F11 on
Windows and Linux, Ctrl+Cmd+F on macOS) and Escape outside the frame work too, but keys pressed inside the frame never
reach PeerSpec: handle F11 and Ctrl+Cmd+F yourself with `setFullScreen(!fullScreen)`, and Escape with
`setFullScreen(false)` after your own menus and dialogs have taken it. Full screen ends when the person shows another
document or its source. It does nothing without `capabilities.fullScreen`.

### peer-spec.css

The optional [peer-spec.css](peer-spec.css) provides light and dark `--ps-` design tokens, base styles, focus rings, and loading indicators that respect Reduce Motion. Copy it into the package beside the viewer HTML and load it before your stylesheet with `<link rel="stylesheet" href="peer-spec.css">`. Its styles follow the appearance set by `viewer.js`. Refresh the bundled copy when adopting newer SDK styles.

## Theming

`viewer.js` sets `data-appearance="light"` or `"dark"` on `<html>` before your callbacks run. Style both, for example
with custom properties under `:root[data-appearance="dark"]`. Until the first load, no attribute is set.

## Packaging

```sh
node sdk/plugins/package.mjs <plugin-folder> [out.zip]
```

The default output is `<plugin-folder>/../<id>-<version>.zip`. The packager prints the ZIP path and SHA-256. It rejects invalid manifests and oversized archives and warns when a packaged `viewer.js` or `peer-spec.css` differs from the SDK copy. Distribute the ZIP and checksum to the people who will install it. The installation dialog identifies packages that run a local program or give agents tools. The checksum identifies the exact bytes approved in that dialog. The publisher field is supplied by the author.

Packages can contain at most 2,000 files, 32 MiB compressed and 64 MiB uncompressed. Use regular files and UTF-8 relative paths with `/` separators. Paths cannot contain empty, `.` or `..` components, backslashes or colons. Names must be unique even when case is ignored. [Host package checks](../../crates/peer-spec-core/src/plugins/package.rs)

## What the frame cannot do

- No network: `connect-src 'none'`; `fetch`, `XMLHttpRequest` and WebSocket fail.
- No device paths or directory access. A frame can read files selected by the user and request [private copies](#private-document-data) for its current document when allowed.
- The frame has an opaque origin, with no cookies, `localStorage` or access to the PeerSpec window.
- Scripts and styles load only from your package, with relative URLs; images only from the package or `data:` URLs;
  no `<base>`, no form submission. Put everything the viewer needs in the package, including a copy of `viewer.js`.

## API reference

- [Viewer methods, arguments and return types](viewer.d.ts) and [JavaScript implementation](viewer.js)
- [Reader frame and capability checks](../../desktop/src/features/reader/PluginViewerFrame.tsx) and [viewer content policy](../../crates/peer-spec-desktop/src/content/plugin.rs)
- [Host manifest and contribution rules](../../crates/peer-spec-core/src/plugins/manifest.rs) and [package builder](package.mjs)
- [Viewer edits and undo](../../crates/peer-spec-core/src/plugins/edits.rs), [validator results](../../crates/peer-spec-core/src/plugins/validation.rs) and [agent tool registration](../../crates/peer-spec-core/src/agent/extensions.rs)
