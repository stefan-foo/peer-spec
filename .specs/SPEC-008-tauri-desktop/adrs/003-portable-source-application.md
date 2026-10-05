# ADR-003 — Portable identities and Windows source application

Status: **Proposed, 2026-10-04; revised the same day after the [independent review](../../REVIEW-SPEC-004-SPEC-006.md) (REV-12, REV-22).** Depends on increment-0 proofs P3 (Linux identity) and P4 (Windows application steps). The journaled step protocol, recovery classification, creation journals and digest encoding moved to [SPEC-007 design §4](../../SPEC-007-core-foundations/design.md#4-recoverable-operations-req-049). **Approved by the user on 2026-10-05** with the design. Amendment (DR-12): the POSIX-semantics flag is not relied on to bypass editors' handles; a sharing violation is retried within a bound and then settles as the typed conflict. Windows identity comes from the opened handle (`FileIdInfo`, DR-14), and the Linux filesystem UUID fallback must equal the ioctl value where both exist (DR-28).

## Context

Source safety rests on `macos-v1` persistent identities, descriptor-relative no-follow opens and atomic name exchange (analysis X-01–X-05). Linux already has atomic exchange (`RENAME_EXCHANGE`, `source_changes.rs:376-386`), but it has no single persistent-identity call. Windows has no atomic exchange. A Windows rename fails with a sharing violation while an editor holds the target, unless POSIX semantics are requested. SPEC-007 journals every filesystem step before it runs, but defines only the exchange path.

## Decision

- Versioned identities: `macos-v1` unchanged; `windows-v1` (volume GUID + 128-bit file ID); `linux-v1` (filesystem UUID from `FS_IOC_GETFSUUID` with a block-device fallback, btrfs subvolume ID, inode, generation). A filesystem without admission stays readable, and source writes on it are shown as unavailable with the reason.
- macOS and Linux use the SPEC-007 exchange step.
- Windows replaces the exchange with two journaled renames through `.peer-spec/<op>/`: original-move, then install. Both use `FILE_RENAME_FLAG_POSIX_SEMANTICS` and never replace. A sharing violation before the original moves settles as a conflict with no change. A target recreated before install leaves both files and a recovery blocker.
- Recovery and resolve actions are the SPEC-007 ones. The Windows rows only add observable states.

## Alternatives

- A Windows-only protocol would duplicate recovery logic.
- `ReplaceFileW` changes identity semantics.
- Copy-then-overwrite loses exact-byte and identity guarantees.
- Deriving the Linux UUID only from the block device breaks on LUKS, LVM, bind mounts and btrfs subvolumes (REV-22).

## Consequences

Windows has a short window in which the target name is absent; crash recovery and the resolve actions cover it. Crash-injection tests at every Windows row are required. Linux support beyond ext4 depends on the P3 matrix.
