# SPEC-022 research: plugin/extension hosts in open-source desktop apps

Collected 2026-10-25 from docs and source (WebFetch/WebSearch). Extends, does not repeat,
`.specs/SPEC-021-provider-settings/evidence/research.md`. "Not verified" marks claims a fetch could not confirm.

## Comparison

| App | Manifest (key fields) | Package / install | Enable / disable / uninstall | Restart on change | UI code sandbox | Trust wording | Compat check | Scope |
|---|---|---|---|---|---|---|---|---|
| Obsidian | `manifest.json`: id, name, version, minAppVersion, description, author, isDesktopOnly (+authorUrl, fundingUrl) [1] | Catalog "Browse"; manual folder copy; no zip install | Installed plugins list: toggle, gear (settings), hotkeys, heart (funding), trash (confirm "Uninstall"), refresh and folder icons [2] | No (refresh icon reloads) | None; full app access [3] | "Restricted Mode" on by default; callout "Community plugins run third-party code on your behalf that could potentially do harm." [2][3] | minAppVersion | Per vault |
| Logseq | marketplace `manifest.json`: title, description, author, repo, icon, effect (same-origin), supportsDB [4] | Marketplace zip release; dev "Load unpacked plugin" behind Developer mode | Plugins page; toggle not confirmed | Not verified | Iframe + RPC bridge (secondary [5]); `effect: true` = same-origin, "discouraged", stricter review [4] | Not verified | Not verified | Global |
| Joplin | `manifest.json`: manifest_version, id, name, version, app_min_version (+platforms, permissions) [6][7] | `.jpl` archive; "Plugin tools" gear > "Install from file"; catalog [8] | Toggle, "Delete" button; gold crown = recommended; orange "Update" [8] | Yes, prompted for install/enable/disable/delete [8][9] | Webview panels with strict CSP (v3.6.3 blocks inline handlers) [10]; iframe attributes not verified | iOS only allows recommended plugins | `isCompatible` at run, `describeIncompatibility` message; install itself does not check [9] | Global |
| Zed | `extension.toml`: id, name, version, schema_version, authors, description, repository [11] | Git repo + registry; "Install Dev Extension"; gallery `cmd-shift-x` [11][12] | Extensions page install/uninstall; disable not verified | Not verified | Rust compiled to `wasm32-wasip2`; no UI code | Capability grants `granted_extension_capabilities`: `process:exec`, `download_file`, `npm:install`; denied calls return an error [13] | schema_version | Global |
| VS Code | `package.json`: name, publisher, version, engines.vscode, activationEvents, contributes, capabilities.untrustedWorkspaces [14] | Marketplace; "Extensions: Install from VSIX" (auto-update off for VSIX) [15] | Gear: Disable / Disable (Workspace) / Uninstall; "Disabled" section; detail page with README, contributions, changelog, extension ID [15] | "Restart Extensions" prompt (extension host only) [15] | Webview is "an iframe within VS Code"; scripts off by default (`enableScripts`), `localResourceRoots`, CSP `default-src 'none'` advised [16] | Workspace Trust: option "No, I do not trust the authors", Restricted Mode, "Disabled in / Limited in Restricted Mode" sections [17] | `engines.vscode` required, not `*` | Global and per workspace |
| JupyterLab | package metadata; PyPI trove classifier "Prebuilt" [18] | Manager sidebar: search, Installed, Discover; pip | Install, Disable (no rebuild), Uninstall | May need restart or rebuild | None (arbitrary code) | Disclaimer must be acknowledged before Install appears: "Installing an extension allows it to execute arbitrary code on the server, kernel, and in the client browser." [18] | None ("no check") | Global |
| Claude Desktop (.mcpb) | `manifest.json`: manifest_version, name, version, description, author, server{type, entry_point, mcp_config}, user_config (string/number/boolean/directory/file, sensitive), compatibility{platforms, runtimes}, tools, prompts [19] | `.mcpb` = zip; `mcpb pack`; Settings > Extensions > Advanced settings > Extension Developer > Install Extension... [20][21] | Click an extension to see settings; toggle/uninstall not verified | Not verified | None (MCP server process) | Unsigned install only seen as a log warning; UI wording not verified [22] | compatibility per client, semver | Global |
| Goose | Config entry (type Standard IO, id, name, description, command, env, timeout) [23] | "Add custom extension" modal | Sidebar > Extensions: toggle; "Remove Extension" only after disabling; "Save Changes" | No: defaults apply to new sessions, mid-session toggle applies to the current chat [23] | None | Malware check before activation [23] | None | Global default + per session |
| Lapce | `volt.toml`, WASI plugins, `volts publish` [24] | Registry plugins.lapce.dev | Not verified | Not verified | None | Not verified | Not verified | Workspace enable not verified |

Spacedrive and AppFlowy: no verified plugin system found. Tauri own plugins are compiled Rust crates, not a runtime sandbox; its
isolation pattern is a sandboxed iframe guarding IPC, not hosting third-party code [25]. One third-party Tauri launcher used
an iframe with sandbox="allow-scripts" from a blob URL with postMessage only, and reports no theme inheritance and Windows focus problems [26] (secondary).

## Common pattern for a simple extensions list

- One row per extension: name, one-line description, publisher and version, status text when disabled or incompatible.
- Enable switch at the trailing edge; destructive action (Uninstall / trash / Delete) behind a gear or menu, or a trailing icon with confirm.
- Install entry at the top of the page ("Install from file...", "Install from VSIX", "Install Extension..."), not inside the list.
- A one-time gate before third-party code runs (Obsidian Restricted Mode, Jupyter disclaimer, VS Code Workspace Trust).
- Detail page or expandable row shows manifest data (README, contributions, id).
- In-process hosts (Joplin, VS Code) ask for a restart; process-based hosts (Goose, MCP) apply to new sessions.
- Sandboxed UI = iframe or webview, scripts opt-in, strict CSP, postMessage only (VS Code, Joplin, Logseq).

## Recommendations for Peer Spec increment 1

1. Manifest `plugin.toml` (TOML, as Zed): `schema_version`, `id` (lowercase, hyphens), `name`, `version` (semver), `publisher`, `description`, `min_app_version`, `kind` (`program` or `view`), `[contributes]` as a closed set of tables, and an entry (program command, or view HTML/JS, relative to the plugin directory). Reject unknown keys and unknown contribution points. Add `platforms` only if per-OS binaries ship.
2. Install from zip: system file dialog, extract to a temporary directory, validate manifest and paths (no traversal, no symlinks), compute SHA-256 of the zip, show a confirm dialog (name, publisher, version, kind, checksum, contribution points) worded "Not verified" with an explicit Install button, then move atomically into the data directory. State that program plugins run with the user permissions (Obsidian and Jupyter say the same; fits the local trust model).
3. Compatibility: check `min_app_version` and `schema_version` at install and at every load. Show an incompatible plugin as off with a reason in the row (Joplin describeIncompatibility); never run it. Do not copy Joplin install-time leniency or Jupyter "no check".
4. List UI (Settings > Extensions): rows with name, kind, publisher, version, short copyable checksum, status, trailing switch; row menu "Uninstall" (confirm); "Install from file..." at the top. Sentence case, no inline explanations (DESIGN.md).
5. Enable semantics: Rust persists the state. Disable stops the process and releases the suffix claim at once, no restart (process and iframe lifecycles allow it); an agent turn already running keeps its tool set until the next turn (Goose rule). Uninstall stops, then deletes the directory. Global only now; per-workspace ("Disable (Workspace)") later. Decide whether a new install starts enabled (after the confirm dialog) or off (Obsidian/Jupyter gate); the confirm dialog already is the gate, so enabled is simpler.
6. Viewer sandbox: iframe with sandbox="allow-scripts" and without allow-same-origin (opaque origin), served from a custom protocol or srcdoc, CSP default-src none plus the plugin own assets, connect-src none; schema-validated postMessage like the existing window.peerSpecHost.post renderer protocol; host passes file bytes, no file access. No Logseq-style same-origin escape hatch. Pass theme variables explicitly.
7. Program plugins: JSON-RPC over stdio with a handshake carrying a protocol version; declare tools in the manifest as MCPB does (with a flag if tools are dynamic).

## Uncertainties

- Obsidian restart behaviour is unstated. Logseq toggle, Zed disable, Claude Desktop toggle and unverified wording, and Lapce manifest/UI were not confirmed from primary pages (404s or missing content).
- VS Code exact webview sandbox attributes are not in the cited page; Joplin isolation details come from a forum post [10], not source.
- Trust dialog texts are partly images (VS Code) or UI-only; wording is quoted only where fetched.
- Spacedrive and AppFlowy: nothing verified.

## Sources

1. https://docs.obsidian.md/Reference/Manifest
2. https://obsidian.md/help/community-plugins
3. https://obsidian.md/help/plugin-security
4. https://github.com/logseq/marketplace
5. https://discuss.logseq.com/t/getting-started-with-plugins/9391 (secondary)
6. https://joplinapp.org/help/api/references/plugin_manifest/
7. https://raw.githubusercontent.com/laurent22/joplin/dev/packages/lib/services/plugins/utils/types.ts
8. https://joplinapp.org/help/apps/plugins
9. https://raw.githubusercontent.com/laurent22/joplin/dev/packages/lib/services/plugins/PluginService.ts
10. https://discourse.joplinapp.org/t/desktop-v3-6-3-pre-release-plugin-api-breaking-change/48928
11. https://zed.dev/docs/extensions/developing-extensions
12. https://zed.dev/docs/extensions/installing-extensions
13. https://zed.dev/docs/extensions/capabilities
14. https://code.visualstudio.com/api/references/extension-manifest
15. https://code.visualstudio.com/docs/configure/extensions/extension-marketplace
16. https://code.visualstudio.com/api/extension-guides/webview
17. https://code.visualstudio.com/docs/editing/workspaces/workspace-trust
18. https://jupyterlab.readthedocs.io/en/stable/user/extensions.html
19. https://github.com/modelcontextprotocol/mcpb/blob/main/MANIFEST.md
20. https://raw.githubusercontent.com/modelcontextprotocol/mcpb/main/README.md
21. https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop
22. https://github.com/anthropics/claude-code/issues/68484 (log warning, secondary)
23. https://goose-docs.ai/docs/getting-started/using-extensions
24. https://docs.lapce.dev/llms-full.txt (publishing only)
25. https://v2.tauri.app/concept/architecture/
26. https://www.tabnews.com.br/Derlys/como-abri-meu-launcher-para-plugins-de-terceiros-e-por-que-foi-mais-dificil-do-que-parecia (secondary)
