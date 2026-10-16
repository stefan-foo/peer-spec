# ADR-001 — Native macOS first

Status: **Accepted 2026-09-12; applies to the macOS app only, which is no longer maintained (2026-10-16).** The Tauri desktop app ([SPEC-008 ADR-001](../../SPEC-008-tauri-desktop/adrs/001-tauri-shell-in-process-core.md)) is now the primary interface and supersedes the "native-only" direction for new work.

The first release is a local specification workbench. The user wants native appearance and behavior, idiomatic modular code with type-level documentation, and reviewable delivery increments. Windows and LAN collaboration are later releases. There is no existing application code in this project to preserve.

Select Swift 6, SwiftUI and focused AppKit integration for the native app and a contained WebKit document/message renderer. Keep the project tree, menus, settings, composers and decision controls native. The user subsequently selected a reusable Rust core for source/persistence/provider responsibilities; [ADR-002](002-reusable-rust-core.md) defines that ownership.

This supersedes the combined plan's Tauri/Rust/React desktop selection and the earlier IntelliJ plugin direction. It removes a cross-platform UI/runtime requirement from v1. It does not promise that a later Windows app can reuse SwiftUI, the complete Swift implementation or the macOS provider sandbox; v3 separately chooses and verifies its native stack.

Tauri/React would favor one shared UI but would require reproducing native interaction. A fully web-based app does not meet the selected v1 native-control direction. Pure native text rendering was considered, but the agreed Markdown/Mermaid surface benefits from a contained renderer while application behavior stays native.

The tradeoff is deliberate: prioritize native macOS presentation with a reusable Rust implementation of core behavior under ADR-002. Keep OS-specific runtime and UI responsibilities explicit. The renderer, local persistence and provider profiles still need measured compatibility and native proof in M0. See [design](../design.md).
