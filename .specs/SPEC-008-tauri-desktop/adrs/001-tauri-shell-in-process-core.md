# ADR-001 — Tauri 2 shell with the Rust core in process

Status: **Approved by the user on 2026-10-05** with the design (proposed 2026-10-04). The user selected Tauri 2 during the SPEC-008 interview.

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
