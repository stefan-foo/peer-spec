# ADR-002 — Shared Rust core, native platform UI

Status: **Accepted and implemented, 2026-09-13.** The shared Rust core is the basis of every interface, including the Tauri desktop app (SPEC-008). The UniFFI crate named below is no longer maintained.

Implement domain rules, source identity/capture/changes/recovery, conversations/history, persistence and agent orchestration once in Rust. Keep the macOS application native in SwiftUI/AppKit with contained WebKit document/message presentation. Rust produces portable parsed content/source spans; no application authority moves into JavaScript.

Use a core crate plus a narrow FFI crate; prove UniFFI-generated Swift bindings in M0. Keep generator versions and generated consumers matched, errors typed, work cancellable, and business state in the core. The bridge does not become a public wire protocol. Platform filesystem identities, watches, process cleanup and sandboxing remain explicit and require native validation per OS.

This replaces the all-Swift engine and its GRDB/Swift Markdown dependency choice before production code or persisted application data exists. Rust SQLite/parser dependencies require the same licence and security review as the prior candidates. No data migration or deployed API compatibility work is currently needed.

The benefit is reusable behavior for later Windows/Linux native UIs. The cost is Rust/Swift binding generation, lifetime/concurrency coordination and two compiler toolchains. Rust is not a promise of faster UI or immunity to runtime bugs; the native corpus/performance and source/provider safety proofs remain required. V1 still delivers macOS only and creates no LAN protocol, peer listener, Windows/Linux UI or generic platform framework.
