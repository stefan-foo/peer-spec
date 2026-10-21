# ADR-005 — Designs get their own protocol, origin and policy

Status: **Proposed (2026-10-22).** Follows D4 and D18.

## Context

The shared renderer's frame runs only packaged scripts and allows images from the asset protocol only
(`content/mod.rs` policy). A design runs its own scripts, loads from allowed CDNs and Google Fonts, and loads files
from the whole project folder. SPEC-008 proved per-response CSP and opaque origins for custom schemes on CEF (P5).

## Decision

A new custom scheme `peerspec-design` serves designs through core-registered views, with its own per-response policy
(design §4), its own origin added to the window's `frame-src`, and its own closed message list
(`design_protocol.rs`), separate from `renderer_protocol.rs`. The renderer protocol and its policy are unchanged.

## Alternatives

- **Reuse the renderer scheme with a path-specific policy**: one origin for packaged trusted scripts and arbitrary
  design scripts; a mistake in path routing would loosen the renderer's policy.
- **`srcdoc` frames**: inherit the parent's CSP and cannot have a per-response policy; relative files do not resolve.

## Consequences

- One more scheme, origin and command set to keep in sync (`tauri.conf.json` `csp` and `devCsp`, `commands/names.rs`,
  `capabilities/main.json`).
- The design frame cannot affect the Markdown renderer's security properties.
- The design frame runs non-packaged scripts, which SPEC-008 D24 and D37 did not cover; this specification records
  that override for design frames only (D25) and adds an active hostile-design test (REQ-189.5). In untrusted projects
  the policy allows no scripts (D24).
