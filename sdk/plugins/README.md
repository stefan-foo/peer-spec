# Peer Spec extension SDK

An extension adds a viewer for files with a given suffix (for example `.hello.json`). Peer Spec draws such a file in
your viewer instead of as source text. A program extension also ships a program for each system it supports: its
viewer can ask the program questions, the program can check proposed files before they are accepted, and it can give
agents tools. The SDK is plain files; there is no npm package yet and nothing to install.

- `viewer.js` — copy it into your extension next to your viewer page.
- `viewer.d.ts` — TypeScript types for `PeerSpecViewer` and the messages.
- `package.mjs` — checks `plugin.toml` and writes the `.zip`. Needs Node 18 or later, no packages.

The reference extension is [`examples/plugins/hello-viewer`](../../examples/plugins/hello-viewer).

## Manifest

An extension is a `.zip` with `plugin.toml` at its root.

```toml
schema_version = 1
id = "hello-viewer"            # lowercase letters, digits and "-", at most 64 characters, starts with a letter or digit
name = "Hello viewer"
version = "1.0.0"              # major.minor.patch, each part at most 9 digits, no leading zeros
publisher = "Peer Spec examples"
description = "Draws .hello.json files as cards."   # optional
kind = "view"                  # "view", or "program" for an extension with a program (see below)

[[contributes.viewers]]
suffix = ".hello.json"         # see the rules below; matched case-insensitively against file names
entry = "viewer.html"          # an .html file inside the package
```

Rules (the packager checks the same ones Peer Spec checks when it installs):

- `name` and `publisher` are required; `description` is optional. Each is non-empty, has no control characters
  (including tabs and line breaks) and is at most 128 characters (`description`: 1,024).
- `suffix` starts with `.` followed by lowercase letters, digits, `.`, `-` or `_`; it is at most 64 characters and does
  not end with `.`. Each suffix may appear once in a manifest. `.md`, `.markdown`, `.png`, `.jpg`, `.jpeg`, `.gif` and
  `.webp` are built in and cannot be claimed. Only one enabled extension can claim a suffix; the longest claimed
  suffix wins.
- `entry` is a path inside the package ending in `.html` that exists there.
- Unknown keys and contribution points are refused. `plugin.toml` is UTF-8 text of at most 64 KiB. The packager reads
  only strings, integers, `true` and `false` (no arrays or inline tables).

### Program extensions

```toml
kind = "program"

[program]                      # one package path per system it supports; at least one
windows-x86_64 = "bin/windows-x86_64/hello-viewer.exe"
macos-aarch64 = "bin/macos-aarch64/hello-viewer"
linux-x86_64 = "bin/linux-x86_64/hello-viewer"

[[contributes.viewers]]
suffix = ".hello.json"
entry = "viewer/viewer.html"
requests = true                # optional, default false: the viewer may call PeerSpecViewer.request
preview_methods = ["analyze"]  # optional, needs requests: the methods answered while the viewer draws one side of a change

[[contributes.validators]]     # Accept waits until the program finds no error in a proposed file
suffix = ".hello.json"          # must also be claimed by one of this extension's viewers

[contributes.agent_tools]      # empty: the program serves MCP tools to agents (`<program> mcp --root <dir>`)

[contributes.agent_notes]
text = "This project uses the example viewer (*.hello.json)."   # 1 to 1,000 characters, one line of plain text
```

- `preview_methods` is a one-line array of at most 16 distinct request methods and needs `requests = true`; see [Review previews](#review-previews).
- `[program]`, `requests = true`, `validators`, `agent_tools` and `agent_notes` need `kind = "program"`. A program
  extension needs `[program]`; viewers are optional.
- The program for the computer that installs the package must be in it. A package without a program for that computer
  installs, but is listed with "This extension has no program for this computer." and is never used. On macOS and
  Linux, Peer Spec makes the program executable when it installs it.
- The program answers one request per run: `<program> request` reads one JSON object on stdin,
  `{"version": 1, "method", "params", "document": {"path", "source"}}` (`document` only when the request is about a
  file), and writes one JSON object on stdout, `{"result": ...}` or `{"error": {"message": "..."}}`, with exit status 0.
  It runs in a new empty folder (also its `TEMP`, `TMP` and `TMPDIR`) that is removed afterwards, with only `PATH`,
  `SystemRoot`, `HOME`, `USERPROFILE` and `LANG` from the environment. Requests are at most 8 MiB, answers at most
  8 MiB, stderr is kept (64 KiB) for the log only, and each run has 10 seconds. Anything else is reported as
  "<name> did not answer".
- A validator gets method `validate` with the proposed text as `document` and `params: {"base": <current text or
  null>}`, and answers `{"problems": [{"severity": "error" | "warning", "message", "element"?, "line"?, "column"?}]}`.
  Any error, or a program that does not answer, blocks accepting the proposal; warnings do not. When the errors are
  in an agent's proposal, Peer Spec sends them back to that agent to fix, up to three times per message of the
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
name = "design"
description = "Design or refine an example document"
instructions = "Inspect the relevant model, establish its rules and outcomes, then validate the requested changes."
```

The app namespaces this as `/hello-viewer:design` using the manifest's `id`. Names use the extension ID
syntax, are unique within that extension, and cannot collide with built-in `/design`. Descriptions are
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
extension that owns that document's suffix. Opening a document starts no program. Other extension notes
and tools stay absent. Commands aimed at a live turn must be queued for the next turn so their tools can
be loaded safely. If the tools change, a normal turn starts a fresh provider session and replays the
captured discussion while retaining its local history. Compact now may require that normal turn first.
Native OpenCode 2.x receives notes only for document work; an explicitly selected command whose extension
contributes tools is refused with a provider alternative. Codex, Claude Code and OpenCode ACP support
these tools. Existing source, sandbox and review boundaries still apply.

Package limits: zip at most 32 MiB, at most 2,000 files, at most 64 MiB uncompressed; no symlinks. File names are
UTF-8 and use `/` between parts: no empty, `.` or `..` part, no leading `/`, and no `\` or `:` anywhere. Two names
that differ only by letter case (`Viewer.html` and `viewer.html`) are refused, because some file systems treat them as
one file.

## Messages

The viewer page runs in a sandboxed frame and talks to Peer Spec only through `postMessage`. `viewer.js` does this for
you:

1. The frame posts `{type: "peer-spec/ready"}` to its parent when `viewer.js` starts.
2. Peer Spec answers with `{type: "peer-spec/load", version: 1, document: {path, source, revision}, appearance, capabilities,
   pointerMode, viewState, preferences}`, where `appearance` is `"light"` or `"dark"`, and sends it again whenever the
   file's revision or the appearance changes.

```js
PeerSpecViewer.onLoad(({ document, appearance }) => {
  // document.path, document.source (the saved text), document.revision (content digest)
  // Redraw from scratch: this is called again for each new revision.
});
```

Messages from any window other than the parent, with another type or another version, are ignored. A callback
registered after a load already arrived is called at once with the latest one. The load payload is the only input; the
viewer cannot edit or save the file.

### Requests

A viewer of a program extension with `requests = true` can ask its program about the document shown:

```js
const answer = await PeerSpecViewer.request("simulate", { start: { scenario: "Happy path" } });
```

`viewer.js` posts `{type: "peer-spec/request", id, method, params}`; Peer Spec runs the program's `request` with that
method, the params and the document's saved text, and answers `{type: "peer-spec/response", id, result}` or
`{type: "peer-spec/response", id, error: {message}}`. The promise resolves with `result` or rejects with an `Error`
carrying the message. `method` matches `^[a-z][a-z0-9_.-]{0,63}$`, `params` is JSON of at most 1 MiB, and at most four
requests wait at once; more are refused at once. A request made while the file changes is refused; ask again after the
next load.

### Review previews

When an agent changes a file the viewer draws, the review page can show the file's before and after, each in your viewer.
The viewer is loaded as for any document (`path`, `source`, `revision`), but the text is one side of the change, not a file
on disk, and it has no save, reference or refine actions. Its `request` calls go to the program with that side's text,
and only for the methods named in `preview_methods`; any other method is rejected with an error message. Name only
methods that read the document they are sent (no jobs, no settings). A viewer without `requests` is previewed from its
load alone; one with `requests` and no `preview_methods` is not previewed. View state is not kept for a side.

### View state and preferences

The frame has no storage of its own, so Peer Spec keeps two kinds of state for it:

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
  larger state is ignored. Peer Spec keeps the 100 most recently saved documents. It does nothing before the first
  load.
- Preferences persist per extension, across restarts, and are shared by all its documents and windows.
  `savePreferences(preferences)` posts `{type: "peer-spec/preferences", preferences}`; it throws a `TypeError` unless
  `preferences` is a plain object, and Peer Spec ignores one larger than 16 KiB as JSON. Every later load carries the
  latest preferences, also after another window saved them. A load sent before Peer Spec has read them carries `null`,
  and a new load follows once they are read. Uninstalling the extension removes them.

Both default to `null` with an older host.

### Referencing source in chat

Viewers can offer source actions for a selected element. The load callback also receives
`capabilities: {reference, refine}`; use these booleans to enable the corresponding controls. They can change while
the document revision stays the same. An older host omitting them makes both false.

The load callback also receives optional `pointerMode: "own_agent" | null`. When it is `"own_agent"`,
activating a diagram element should call `refine` with its source range. Normal selection should continue
when it is null or absent. Mode changes arrive as loads without changing the source revision; preserve
the diagram, zoom and reading position. Check `capabilities.refine` before enabling agent pointing.
Use `PeerSpecViewer.setPointerMode("own_agent")` to request agent pointing or `setPointerMode(null)`
to leave it. This sends `peer-spec/pointer-mode` with the displayed path and revision; the host accepts
only its own frame and current document, and confirms the mode in a load. Older hosts ignore the request.
Handle A and Escape after local dialogs and menus, and keep A available for typing in text fields.

```js
// Offsets are JavaScript string indices in document.source; the end is exclusive.
await PeerSpecViewer.reference({ start_utf16: start, end_utf16: end });
await PeerSpecViewer.refine({ start_utf16: start, end_utf16: end });
```

`reference` adds the core's passage-reference chip to the open chat composer. Open a discussion or draft first.
Passage references retain the core's 4 KB quote limit; an oversized selection returns an explicit error.
`refine` opens an unsent draft addressed to the user's agent and anchored to that source passage. It does not send a
message, start an agent or save edits to the document. Both promises reject with an actionable error when unavailable.

The SDK posts `{type: "peer-spec/selection", id, action: "reference" | "refine", path, revision, selection}` and waits
for the normal `peer-spec/response`. The host accepts only its own viewer frame, the currently displayed path and
revision, and a nonempty in-bounds UTF-16 range that does not split a surrogate pair. The core validates the source
revision again before creating a reference or draft. The viewer supplies no quoted text or destination path. These
actions do not require program requests or grant the frame access to the parent window.

### peer-spec.css

`peer-spec.css` gives a viewer the Peer Spec look: the design tokens as `--ps-` custom properties (colors, type, spacing, radii) for light and dark, plus minimal base styles for the body, headings, links, code, buttons and fields, a `.ps-card` surface, `.ps-muted` text, a focus ring and the app's loading forms (`.ps-loading-bar`, `.ps-loading-text`, `.ps-bar`, `.ps-working-text`, `.ps-pulse-dot`; no script needed, still under Reduce Motion). Copy it into your package next to the viewer `.html` and load it before your own stylesheet: `<link rel="stylesheet" href="peer-spec.css">`. It follows the appearance that `viewer.js` sets on `<html>` (`data-appearance="light" | "dark"`); light applies until the first load message. The values mirror the app's tokens as of this SDK version and do not update by themselves; copy the file again when the SDK changes. See `examples/plugins/hello-viewer`.

## Theming

`viewer.js` sets `data-appearance="light"` or `"dark"` on `<html>` before your callbacks run. Style both, for example
with custom properties under `:root[data-appearance="dark"]`. Until the first load, no attribute is set.

## Packaging

```sh
node sdk/plugins/package.mjs <plugin-folder> [out.zip]
```

The default output is `<plugin-folder>/../<id>-<version>.zip`. The command prints the zip path and its SHA-256 (the
checksum Peer Spec shows when you install) and exits non-zero, writing nothing, when the manifest breaks a rule or a
limit. It warns when a `viewer.js` or `peer-spec.css` in the package differs from the SDK's, so refresh your copies when the SDK changes.
Install the zip from Settings, Extensions, "Install from file...".

## What the frame cannot do

- No network: `connect-src 'none'`; `fetch`, `XMLHttpRequest` and WebSocket fail.
- No file access: it never sees the file system, only the text Peer Spec sends.
- No same-origin: the frame has an opaque origin, so no cookies, `localStorage` or access to the Peer Spec window. Use
  `saveViewState` and `savePreferences` instead.
- Scripts and styles load only from your package, with relative URLs; images only from the package or `data:` URLs;
  no `<base>`, no form submission. Put everything the viewer needs in the package, including a copy of `viewer.js`.
