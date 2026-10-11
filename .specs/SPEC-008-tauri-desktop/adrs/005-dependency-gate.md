# ADR-005 — Licence and supply-chain gate for dependencies

Status: **Proposed, 2026-10-04; revised the same day after the [independent review](../../REVIEW-SPEC-004-SPEC-006.md) (REV-13). The user approved the system-runtime class, subject to legal review.** **Approved by the user on 2026-10-05** with the design. Amendments: the Linux AppImage is dropped, so no artifact bundles a system runtime (D23, DR-10); WebView2 install modes that ship the runtime fail the gate (DR-33); dependencies licensed MIT, Apache-2.0, BSD-2/3-Clause, ISC or Zlib that pass the gate and are actively maintained have standing approval and are listed in the approval record, and other licences ask the user (D27).

## Context

SPEC-008 adds Tauri, React and supporting libraries. The project already pins Rust crates, verifies vendored inputs and records OSV results manually. However, there is no CI enforcement, the renderer bundles cannot be rebuilt from the repository, and notice inventories have drifted (analysis B-04–B-06).

Tauri's Linux runtime (WebKitGTK, GTK) is LGPL and is dynamically linked from the OS. The Windows runtime (WebView2) is proprietary and provided by the OS. An unscoped "reject LGPL" rule would reject the Linux target's own runtime.

## Decision

- A dependency is installed only after it passes the gate: allowed licence, registry source, exact pinned version in a lockfile, and no unresolved advisory.
- Components are classified first:
  - **Shipped** components, compiled or bundled into an artifact, must use an allowed licence: MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0, or unmodified MPL-2.0/EPL-2.0 components that are listed in notices. GPL, AGPL, LGPL, SSPL, BUSL and non-commercial licences fail CI.
  - **System runtimes** (WebKitGTK, GTK and their libraries on Linux; the WebView2 runtime on Windows) are required from the OS and never shipped. They are listed in a separate notices section and included in the legal review. Bundling one fails CI.
  - **Build-only** tools pass the gate but do not appear in product notices.
- Enforcement: `cargo-deny` and OSV/RustSec scans for Rust; lockfile-only installs with install scripts disabled and registry signature checks for npm; a CycloneDX SBOM and generated notices per release.
- The renderer's vendored libraries are rebuilt from a committed lockfile and recipe.
- MPL/EPL components are tracked as replaceable: UniFFI if the native app is retired; Mermaid without ELK layout.
- A lawyer chosen by the user reviews the final inventory, including the system-runtime class, before the first public release.

## Consequences

Gate tooling is development-only and itself goes through the gate. Some convenient libraries will be unavailable. The `.deb` package declares its system-runtime dependencies. Legal review is a release prerequisite owned by the user.
