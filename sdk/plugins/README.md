# Peer Spec extension SDK

An extension adds a viewer for files with a given suffix (for example `.hello.json`). Peer Spec draws such a file in
your viewer instead of as source text. The SDK is plain files; there is no npm package yet and nothing to install.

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
kind = "view"                  # the only kind supported now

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
  only strings and integers (no arrays, booleans or other tables).

Package limits: zip at most 32 MiB, at most 2,000 files, at most 64 MiB uncompressed; no symlinks. File names are
UTF-8 and use `/` between parts: no empty, `.` or `..` part, no leading `/`, and no `\` or `:` anywhere. Two names
that differ only by letter case (`Viewer.html` and `viewer.html`) are refused, because some file systems treat them as
one file.

## Messages

The viewer page runs in a sandboxed frame and talks to Peer Spec only through `postMessage`. `viewer.js` does this for
you:

1. The frame posts `{type: "peer-spec/ready"}` to its parent when `viewer.js` starts.
2. Peer Spec answers with `{type: "peer-spec/load", version: 1, document: {path, source, revision}, appearance}`,
   where `appearance` is `"light"` or `"dark"`, and sends it again whenever the file's revision or the appearance
   changes.

```js
PeerSpecViewer.onLoad(({ document, appearance }) => {
  // document.path, document.source (the saved text), document.revision (content digest)
  // Redraw from scratch: this is called again for each new revision.
});
```

Messages from any window other than the parent, with another type or another version, are ignored. A callback
registered after a load already arrived is called at once with the latest one. The load payload is the only input; the
viewer cannot edit or save the file.

### peer-spec.css

`peer-spec.css` gives a viewer the Peer Spec look: the design tokens as `--ps-` custom properties (colors, type, spacing, radii) for light and dark, plus minimal base styles for the body, headings, links, code, buttons and fields, a `.ps-card` surface, `.ps-muted` text and a focus ring. Copy it into your package next to the viewer `.html` and load it before your own stylesheet: `<link rel="stylesheet" href="peer-spec.css">`. It follows the appearance that `viewer.js` sets on `<html>` (`data-appearance="light" | "dark"`); light applies until the first load message. The values mirror the app's tokens as of this SDK version and do not update by themselves; copy the file again when the SDK changes. See `examples/plugins/hello-viewer`.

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
- No same-origin: the frame has an opaque origin, so no cookies, `localStorage` or access to the Peer Spec window.
- Scripts and styles load only from your package, with relative URLs; images only from the package or `data:` URLs;
  no `<base>`, no form submission. Put everything the viewer needs in the package, including a copy of `viewer.js`.
