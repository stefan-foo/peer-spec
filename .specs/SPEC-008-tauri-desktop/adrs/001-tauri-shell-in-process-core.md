# ADR-001 — Tauri shell with the Rust core in process

Status: **Approved by the user on 2026-10-05** with the design (proposed 2026-10-04). The user selected Tauri 2 during the SPEC-008 interview. **Amended 2026-10-05 (D29):** Tauri 3 (alpha, pinned exactly). Windows and Linux use the embedded Chromium (CEF) runtime; macOS uses the system WebKit runtime.

## Context

Peer Spec must run on Windows 11, Ubuntu 24.04 and macOS 14 for team pilots. The shared Rust core ([SPEC-001 ADR-002](../../SPEC-001-local-macos-workbench/adrs/002-reusable-rust-core.md)) owns all domain, source, persistence and provider behavior and exposes a synchronous, snapshot-returning API with no callbacks. The existing renderer already presents Markdown/Mermaid in WebKit. A previous plan proposed Electron with a Rust sidecar; it was deleted on 2026-10-04.

## Decision

Build one cross-platform application with Tauri 2 and a React/TypeScript interface. A thin host crate, `peer-spec-desktop`, links `peer-spec-core` in process and maps core operations to Tauri commands, a change-feed channel and an asset protocol. The renderer runs in a sandboxed iframe. Because Tauri scopes capabilities to windows and webviews, not frames, command access is denied by Tauri's Isolation pattern and host-side validation of every IPC message, proven per engine by P5; where P5 fails, content moves to a separate webview without IPC (D24, DR-36). The native SwiftUI app remains for macOS in maintenance mode under SPEC-001 ADR-001.

## Alternatives

- **Electron with a Rust sidecar:** one Chromium engine everywhere and mature tooling, but it adds a versioned IPC protocol, process supervision, a Node runtime and a larger footprint. Retained as the fallback if WebKitGTK fails its Phase 0 proof; the React interface and generated command types carry over.
- **Avalonia/.NET, Qt, Flutter, Slint/egui:** a third language or a full renderer rewrite, and weak web-view overlay support.
- **Native per OS (WinUI 3 + GTK):** two more full interfaces.

## Consequences

Two web engines (WebView2, WebKitGTK) plus WKWebView on macOS must be verified. A core panic would affect the whole process, which the service layer's panic containment and journaled recovery address ([SPEC-007 ADR-001](../../SPEC-007-core-foundations/adrs/001-core-execution-lanes-and-change-feed.md), formerly ADR-002 here). AGENTS.md needs Tauri interface rules. The macOS Tauri build makes native-app retirement possible later.

## Amendment 2026-10-05 — Tauri 3 and CEF (D29–D31)

The user moved the app to Tauri 3 while it is still alpha (3.0.0-alpha.4 at the decision) and chose Tauri's CEF runtime on Windows and Linux. macOS keeps the system WebKit runtime, because CEF packaging on macOS is unproven upstream and the native SwiftUI app remains the main macOS interface.

- **Gains:**
  - One engine (Chromium) on the two platforms the Tauri app mainly serves. P5 and the engine tests run against CEF plus WKWebView, not three engines.
  - The Linux GTK3 stack goes away, and with it the unmaintained `proc-macro-error` (RUSTSEC-2024-0370) it pulls in.
  - Rendering no longer depends on WebKitGTK's quality.
- **Costs:**
  - Peer Spec ships and patches Chromium itself (D31).
  - Installers grow by roughly 170 MB.
  - The CEF binary archive is a new supply-chain input with its own hashes and notices (D29, D30).
  - Alpha risk: the APIs can change between alphas, and upstream has open Linux CEF bugs (idle CPU, X11/XWayland only).
- **Electron becomes a weaker fallback.** It was kept mainly for consistent Chromium rendering, which CEF now provides.

