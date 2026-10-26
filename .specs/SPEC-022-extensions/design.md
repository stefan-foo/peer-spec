# SPEC-022 — Design of the first increment (D9)

Status: **Authorized 2026-10-25** (user: "build me a support for plugins"; scope D9). Program plugins, validators,
agent tools, per-specification enablement and the catalog are out of scope.

## Package and manifest

An extension is one `.zip` with `plugin.toml` at its root:

```toml
schema_version = 1
id = "hello-viewer"            # ^[a-z0-9][a-z0-9-]{0,63}$
name = "Hello viewer"
version = "1.0.0"              # major.minor.patch
publisher = "Peer Spec examples"
description = "Draws .hello.json files as cards."   # optional
kind = "view"                  # the only kind accepted now; "program" is refused as not supported yet

[[contributes.viewers]]
suffix = ".hello.json"         # starts with ".", lowercase, matched case-insensitively against the file name
entry = "viewer.html"          # an .html file inside the package
```

Unknown keys and unknown contribution points are refused with their name. `schema_version` other than 1 is refused with
the version named. Built-in suffixes (`.md`, `.markdown`, `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`) cannot be claimed.

Package limits: zip at most 32 MiB, at most 2,000 entries, at most 64 MiB uncompressed. Entries with absolute paths,
`..`, drive prefixes, backslashes or symlinks are refused. The checksum is the SHA-256 of the zip, in lowercase hex.

## Core (`crates/peer-spec-core/src/plugins.rs` and submodules)

Installed files live in `<data>/plugins/<id>/`; the registry is the personal settings file `<data>/plugins.json`
(`{"plugins":[{"id","enabled","checksum"}]}`), written through `save_personal_settings` with
`SettingsArea::Plugins`, so every change publishes a settings change notice.

| Workbench method | Contract |
|---|---|
| `inspect_plugin_package(path) -> PluginPackagePreview` | Reads and validates the zip without installing. `{id, name, version, publisher, description: Option, viewers: Vec<String> (suffixes), checksum, installed_version: Option}` |
| `install_plugin(path, checksum) -> InstalledPlugin` | Refuses with `Conflict` if the file's checksum no longer equals `checksum`. Extracts into a staging folder under `<data>/plugins/`, then moves it into place (replacing an installed version of the same id). Enabled after install unless an enabled extension already claims one of its suffixes; then it stays off with that problem. |
| `plugins() -> Vec<InstalledPlugin>` | `{id, name, version, publisher, description: Option, viewers, checksum, enabled, problem: Option<String>}`, sorted by name. A missing or invalid installed folder is listed with a problem and is never used. |
| `set_plugin_enabled(id, enabled) -> InstalledPlugin` | Enabling refuses with `Conflict` naming the other extension when a suffix is already claimed. |
| `uninstall_plugin(id)` | Removes the folder and the registry entry. |
| `plugin_asset(plugin_id, path) -> PluginAsset {bytes, mime}` | Only for enabled extensions and paths inside their folder; otherwise `NotFound`. |

A file whose name ends with a suffix claimed by an enabled extension (the longest claimed suffix wins) is listed in
document inventories and read like source text. `DocumentSnapshot` gains `viewer: Option<PluginViewer>`
(`{plugin_id, plugin_name, entry}`); it is `null` for every other file.

## Host (`crates/peer-spec-desktop`)

Commands (snake_case, in `commands/plugins.rs`, `names.rs` and `capabilities/main.json`): `choose_plugin_package(title)
-> Option<String>` (system dialog, zip filter, reads nothing), `inspect_plugin_package(path)`,
`install_plugin(path, checksum)`, `list_plugins()`, `set_plugin_enabled(id, enabled)`, `uninstall_plugin(id)`.

Scheme `peerspec-plugin` serves `<origin>/<plugin-id>/<path>` through `plugin_asset`, answered only to application
windows, with `default-src 'none'; script-src <origin>; style-src <origin> 'unsafe-inline'; img-src <origin> data:;
font-src <origin>; connect-src 'none'; base-uri 'none'; form-action 'none'`. The origin is added to `frame-src` in
`tauri.conf.json`.

## Interface (`desktop/`)

- Settings gains an **Extensions** page (before Storage): an "Install from file…" button, then one row per extension
  (name; "version · publisher"; description; problem as status text) with a trailing switch and a "…" menu holding
  "Uninstall…". With none installed, the page says "No extensions installed".
- Install: system dialog, then a confirmation dialog: "Install <name>?", "version · publisher", "Opens <suffixes>
  files", "Not verified by Peer Spec. Extensions run third-party code inside Peer Spec.", the short checksum (full
  value on hover), "Replaces version X" when an older one is installed; Cancel / Install.
- Reader: a document with a `viewer` is drawn in `<iframe sandbox="allow-scripts">` (opaque origin, no
  same-origin) loaded from the plugin origin. The frame posts `{type: "peer-spec/ready"}`; the interface answers with
  `{type: "peer-spec/load", version: 1, document: {path, source, revision}, appearance: "light" | "dark"}`, again on
  every new revision or appearance. Messages from any other window or of any other type are ignored.

## SDK and sample

`sdk/plugins/` (user, 2026-10-25) is what an extension author uses, with no npm publishing yet:

- `viewer.js`: copied into a package (the frame cannot load scripts from elsewhere); posts `peer-spec/ready`, accepts
  only `peer-spec/load` from the parent, and exposes `PeerSpecViewer.onLoad(callback)` with the document and the
  appearance. `viewer.d.ts` types it and the messages.
- `peer-spec.css` (user, 2026-10-25): the Peer Spec design tokens (`--ps-` custom properties) for light and dark,
  keyed on the appearance `viewer.js` sets, and minimal base styles, so a viewer looks native. Plugins still draw
  everything themselves; host services (such as rendering Markdown) come later, when a plugin needs them.
- `package.mjs`: checks `plugin.toml` against the rules above and writes the `.zip`, using only Node's built-in
  modules.
- `README.md`: the manifest, the messages and how to package.

`examples/plugins/hello-viewer/` uses the SDK; it is the reference extension and the e2e fixture.
