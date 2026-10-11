# SPEC-008 evidence

Proof reports and verification records for SPEC-008. Each increment-0 proof writes one report per
target, named `proof-<id>-<target>.md` (for example `proof-p7-windows.md`), with
`python scripts/proof.py <id>`; manual checks use the same layout by hand.

The 2026-10-10 native session is recorded in [native-macos-adaptation.md](native-macos-adaptation.md),
with [P7 macOS](proof-p7-macos.md) and [P8 macOS](proof-p8-macos.md). Home-directory prefixes in
the checked-in reports are redacted as `$HOME`; executable bundle paths and identities are retained.

## Report layout

Every report starts with this header, then its steps, results and decision.

| Field | Content |
|---|---|
| Proof | ID and title (design §11, tasks T0.x) |
| Date | UTC date and time of the run |
| Build commit | `git rev-parse HEAD` and whether the tree was clean |
| Target | OS name, version and architecture |
| Versions | Git, Codex and web engine, as relevant to the proof |
| Observer | `scripts/proof.py` for automated runs; a name for manual checks |

- **Steps:** what was run, in order, precisely enough to repeat.
- **Results:** one row per check with the expected and observed outcome.
- **Decision:** what the result selects (the requirement holds, its pre-agreed fallback applies, or
  a named decision goes to the user).

A proof that fails is still recorded; the decision row says what follows.
