# ADR-006 — One internal platform module in the core

Status: **Approved by the user on 2026-10-05** with the design. Recorded at the user's request during SPEC-007 implementation. Amended (DR-23): the function set below also covers neutral open-error classes (link, not found, not a directory), file metadata for stable reads (timestamps, hard-link count), process exit status, OS facts (home or profile directory, temporary-directory variables, OS metadata file names, executable search locations, the credential catalog) and the file-event source (D25).

## Context

Design §2 placed per-platform code in submodules of `files/`, `agent/` and `repository/`. The core at `d51e961` already calls macOS and Unix APIs from many modules: `renameatx_np` in review and creation, `libc::flock` in storage maintenance and run leases, `statfs` (added by SPEC-007) in data-directory checks, and `std::os::unix` in several others. If each module carries its own `cfg(target_os)` branches, domain code fills with platform conditionals. No single place would then show what an operating system must provide, and nothing would stop new code from calling `libc` directly.

## Decision

- `peer-spec-core` gets one internal `platform` module, modelled on the standard library's `sys`, with one submodule per operating system (`macos`, `windows`, `linux`, with shared `unix` code where the two Unix targets agree).
- The module exposes a narrow, documented function set that domain modules call, and nothing else:
  - file identity and volume capabilities
  - descriptor- or handle-relative open with no symlink following
  - exclusive create, exchange and no-replace rename
  - durable sync of files and directories
  - advisory file locks (data-directory and run or queue leases)
  - filesystem kind (local, network, cloud root)
  - cloud-placeholder state
  - process-tree ownership and termination
  - neutral open errors, stable-read metadata, exit status and OS facts (DR-23)
  - file-event source for watch roots (D25)
- `cfg(target_os)`, `cfg(unix)`, `cfg(windows)`, direct `libc` calls and `std::os::{unix,windows}` imports appear only inside `platform/`. A CI check fails the build when they appear elsewhere in `crates/peer-spec-core/src`. Tests are exempt where they build platform fixtures.
- The module stays inside the core crate. It becomes a separate `peer-spec-platform` crate only if the CI rule proves insufficient or build times justify it. Then the compiler enforces the boundary because the core no longer depends on `libc` directly. Callers do not change.
- Increment 1 of this specification starts by moving the existing macOS calls behind `platform/` with no behavior change, proven by the existing macOS suites. Windows and Linux are then implemented as new `platform` submodules only.

## Alternatives

- **Platform submodules per domain module (the earlier §2 layout):** less upfront movement, but platform branches spread across three or more modules and the boundary is unenforced.
- **A trait-based platform abstraction with runtime dispatch:** adds indirection for a choice fixed at compile time, and AGENTS.md excludes platform abstractions for hypothetical needs.
- **A separate crate now:** compiler-enforced, but it adds a public API surface and crate plumbing before the boundary has settled.

## Consequences

Domain modules read the same on every OS. A new platform is one directory of code to review. Porting work is measured against the function set. The initial move touches many modules but is mechanical. It must preserve the exact macOS semantics, including `macos-v1` identities and the exchange and swap primitives. The CI rule adds one cheap check.
