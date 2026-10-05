# P5 content surface — Windows (CEF)

| Field | Content |
|---|---|
| Proof | P5 content-surface proof (design §7.3, tasks T0.10; implementation T2.4) |
| Date | 2026-10-05, about 15:15–15:45 UTC |
| Build commit | `5f2c188` (content surface) on `feature/SPEC-004-tauri-desktop`, debug profile with `tauri/custom-protocol`, plus the temporary probe patch below; the document-rows interface change of the following commit was checked in the rebuilt app without the patch |
| Target | Windows 11 Pro 10.0.26200, x86_64 |
| Versions | CEF 152.0.6+g708dc14+chromium-152.0.7977.83 (Chrome/152.0.7977.83, V8 15.2.124.21), Tauri 3.0.0-alpha.4, tauri-runtime-cef 3.0.0-alpha.5 |
| Observer | Manual run by the implementing agent; checks inside the frame through the DevTools protocol |

## Steps

1. Fixture: a project `%LOCALAPPDATA%\peerspec-p5-project` with one specification `.specs/P5-content-probe/` holding `requirements.md` (a heading, a local image `images/probe.png`, a Mermaid flowchart, a Rust code block, a Markdown remote image and a raw `<img src="https://…">` and `<script>`) and the PNG.
2. Temporary probe patch, **not committed**: in `crates/peer-spec-desktop/src/web_engine.rs`, `runtime()` added `.remote_debugging(tauri_runtime_cef::RemoteDebugging::Port { port: 9333, allowed_origins: vec![] })`. It was reverted after the run (`git checkout -- crates/peer-spec-desktop/src/web_engine.rs`). It changes nothing in the frame; it only lets a local DevTools client evaluate script in each target.
3. `pwsh scripts/run-desktop.ps1 -BuildOnly`, then the executable with `--data-directory %LOCALAPPDATA%\peerspec-p5-data`.
4. A Node script (DevTools protocol over `ws://127.0.0.1:9333`) added the fixture project through the main window's own `invoke("add_project", …)`, selected the specification, and in the content frame's target evaluated the checks below (with `allowUnsafeEvalBlockedByCSP: false`). A listener for `securitypolicyviolation` recorded violations in the frame.
5. Renderer processes' command lines were read with `Get-CimInstance Win32_Process`.
6. After the sidebar change (documents as tree rows, next commit), the app was rebuilt without the patch, the specification and then `requirements.md` were selected with the mouse, and the window was captured: `proof-p5-windows-reader.png`.

## Results

| Check | Expected | Observed |
|---|---|---|
| Origins | Recorded for CEF | Renderer `http://peerspec-renderer.localhost`, assets `http://peerspec-asset.localhost`, isolation frame `http://isolation-<uuid per build>.localhost`; the content frame's `self.origin` is `"null"` (opaque), `location.ancestorOrigins[0]` is `http://tauri.localhost` |
| Packaged scripts | All load from the renderer origin | `host-definitions.js`, `hosts/tauri.js`, `vendor/dompurify.js`, `vendor/highlight.swift.bundle.js`, `vendor/mermaid.js`, `host-bridge.js`, `diagram-viewport.js`, `renderer.js`, `discussion-find.js` loaded; `DOMPurify`, `hljs`, `mermaid`, `peerSpecRender`, `peerSpecHost`, `peerSpecProtocol.protocolVersion = 1` defined |
| Packaged styles | Load | `vendor/highlight.css` and `reader.css` applied |
| Packaged fonts | Load from the renderer origin | The renderer ships no font files. A `FontFace` from `http://peerspec-renderer.localhost/reader.css` raised no `font-src` violation (allowed by CSP) and failed only because the file is not a font |
| Inline script | Blocked and reported | An inserted `<script>` did not run; violation `script-src-elem inline`. `eval` threw `EvalError`; violation `script-src eval`. The raw `<script>` in Markdown never reached the DOM (sanitised before CSP applies) |
| Remote image | Blocked and reported | `https://www.google.com/favicon.ico` failed; violation `img-src`. The Markdown remote images produced no request (the raw `<img>` lost its `src` in sanitising) |
| Remote font | Blocked and reported | `@font-face` from `fonts.gstatic.com`: `NetworkError`; violation `font-src` |
| Connections | Blocked | `fetch(<renderer origin>/reader.css)` failed; violation `connect-src` (so the `ipc:`/`http://ipc.localhost` channel is unreachable by fetch too) |
| Reported to the host | Each violation becomes a diagnostic | The frame posted `violation` envelopes; the core accepted them and the reader showed warnings such as "The document view blocked https://www.google.com/favicon.ico (img-src)." |
| Mermaid | Renders under `style-src <renderer> 'unsafe-inline'` | One diagram rendered as SVG with its `<style>` element applied (node fill `rgb(31, 32, 32)` from the diagram theme) |
| Renderer inline styles | Work | 29 elements with `style` attributes; a probe `style="color: rgb(1, 2, 3)"` applied |
| Local image | Served by `read_asset` with the revision check | `http://peerspec-asset.localhost/<spec id>/images/probe.png?revision=<sha-256>` loaded (160 px wide); visible in the screenshot |
| postMessage, frame to host | Works | `ready` arrived and was accepted by the core (`check_frame_message`) |
| postMessage, host to frame | Works | `setOverviewScrolling` and `render` calls ran and were answered with `result` envelopes; the document rendered |
| D37 bridge in the content frame | `__TAURI__`, `__TAURI_INTERNALS__`, `__TAURI_IPC__` absent; `ipc:` unusable | `__TAURI__`, `__TAURI_INTERNALS__`, `__TAURI_IPC__`, `__TAURI_POST_MESSAGE__`, `__TAURI_INVOKE_KEY__`, `isTauri`: all `undefined`; `chrome.webview`, `cefQuery`: `undefined`. **`window.ipc.postMessage` is a function** (see below). The frame's own `ready` report listed no bridge globals, so the host accepted it |
| D35 renderer sandbox | Recorded | Every renderer, the GPU process and the network and storage utility processes run with `--no-sandbox`; the browser process has no sandbox switch. This matches D35 (Tauri's CEF runtime cannot sandbox Windows renderers yet) |

### `window.ipc` in every frame

`tauri-runtime-cef` installs `window.ipc.postMessage` in every V8 context it creates (`cef_impl/ipc.rs`, `on_context_created`), so it exists in the content frame and in the isolation frame. A message through it reaches Tauri's IPC handler with the frame's URL. It cannot invoke a command, for three independent reasons read from the Tauri 3.0.0-alpha.4 sources (no active probe was made, per D37):

- with the Isolation pattern, the handler first decrypts the payload with the per-launch AES-GCM key that only the isolation frame holds; a message that does not decrypt is refused (`ipc/protocol.rs`), and only `console.error` is evaluated in the main frame;
- every message must carry `__TAURI_INVOKE_KEY__`, which only the main frame's scripts know;
- the application capability is `local: true` and names the main and discussion windows, so a request from the `http://peerspec-renderer.localhost` origin is not granted any command.

The content frame also cannot reach the main frame's bridge: it is cross-origin and opaque, and the main frame's isolation listener accepts messages only from the isolation origin.

## Decision

On CEF/Windows the requirement holds: the sandboxed, opaque-origin frame loads only packaged scripts, styles and images from the explicit origins, blocks and reports inline script, `eval`, remote images, remote fonts and connections, renders Mermaid and the renderer's inline styles, and exchanges `postMessage` both ways with the host validating every envelope. The D37 check passes with the residual noted above: `window.ipc` exists in the frame but is unusable. No separate webview is needed on CEF/Windows.

Open, not shown here: Linux (CEF, X11/XWayland) and macOS (WKWebView) runs; IME and screen-reader access on Linux; an automated in-repository bridge check beyond the frame's own `ready` report (the DevTools access used here would need a debug-only opt-in, which is a security decision for the user). Seen in passing: the reader falls back to Times New Roman on Windows and the Rust code block was not highlighted (renderer styling and highlighting, T2.5/T2.9).
