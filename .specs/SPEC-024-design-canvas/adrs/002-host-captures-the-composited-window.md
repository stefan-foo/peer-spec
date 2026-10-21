# ADR-002 — Screenshots are taken by the host from the composited window

Status: **Proposed (2026-10-22).**

## Context

D9 requires a viewport screenshot with the numbered marks on send, and D12 a rendering of the agent's copy. The
design runs in an opaque-origin frame with remote fonts and images; the marks are drawn by the app above the frame.
The app runs CEF on Windows and Linux and WKWebView on macOS (research §2).

## Decision

The Tauri host captures pixels from the web engine: CEF's DevTools `Page.captureScreenshot`, sent in process through
`tauri_runtime_cef::WebviewCefExt::send_dev_tools_message` with a clip of the frame's rectangle, and
`WKWebView.takeSnapshot` with a rect on macOS. For the agent's copy, an off-screen, non-focused window renders the
view at the requested CSS size (`Emulation.setDeviceMetricsOverride` on CEF), subject to probe T4.1. The bytes go from
the host to the core in process and are stored as evidence. Capture is reachable only from host UI events and the
core's look-again notice, never from a frame.

## Alternatives

- **In-page rendering** (html-to-canvas libraries in the frame): a new dependency; cannot read cross-origin fonts and
  images, so the picture differs from what the user saw; the frame would produce evidence the app must trust.
- **OS-level window capture** (Windows Graphics Capture, ScreenCaptureKit): captures covering windows and system UI,
  needs OS permissions on macOS and more platform code.
- **The e2e DevTools port**: a debug-only listener; never in production (SPEC-008).

## Consequences

- No new dependency on Windows and Linux; on macOS the D23 crates (`objc2`, `objc2-web-kit`, `objc2-app-kit`,
  `objc2-foundation`, `block2`) become direct dependencies.
- Chromium stops painting hidden and possibly covered windows; the off-screen route needs the T4.1 probe and may need
  Q9's decision. The e2e build disables backgrounding and occlusion process-wide, so the probe and the minimised-window
  check run with a debug opt-out that restores production painting.
- The picture is exactly what the engine composited, including the host-drawn marks.
