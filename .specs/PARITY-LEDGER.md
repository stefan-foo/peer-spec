# Parity ledger

Status: **Not started.** Defined by [SPEC-007 design §8](SPEC-007-core-foundations/design.md#8-parity-ledger-req-0714-rev-8). Rows and native baseline evidence are recorded in SPEC-007 increment 6 during a Mac session. [SPEC-004](SPEC-004-tauri-desktop/design.md#10-parity-ledger-req-046) adds Tauri evidence per target, and [SPEC-006](SPEC-006-claude-code-provider/requirements.md) adds Claude Code evidence per agent workflow. This file is a cross-specification record, so it stays editable after any one specification is implemented.

## Rules

- One row per user-visible behavior of the native app described by SPEC-001 or the README.
- **Evidence** is an automated check (a `scripts/test-native-<area>.sh` mode, a core test name or an end-to-end test name) or a manual check record (date, build commit, target, observer and steps), with a link to an evidence report under `.specs/<ID>/evidence/` where one exists.
- **SPEC-001 status** is `implemented` or `unfinished`. Unfinished behavior is never reported as delivered or lost.
- **Disposition** is `Pass`, `OS equivalent (evidence)` or `Scope change (user, date)`. An empty disposition blocks the SPEC-004 team pilot.

## Ledger

| ID | Behavior | Source | SPEC-001 status | Native baseline | Tauri macOS | Tauri Windows | Tauri Linux | Claude Code | Disposition |
|---|---|---|---|---|---|---|---|---|---|
