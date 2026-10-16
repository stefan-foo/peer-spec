# Evidence: SPEC-007 Core foundations

The Windows implementation log, the macOS native-adoption reports and the core-test failure investigation (2026-10-05 and 2026-10-06) were removed on 2026-10-16. Their findings are folded into the code, the tests and the documents beside this file.

## What was verified (macOS, 2026-10-06)

- Full core library run after integration with the editing-coordination branch: 454 passed, 4 failed, 11 ignored; the 4 failures were fixed and re-run as focused checks (sequential atomic submission, shutdown retaining queues, storage upgrade with rollback and legacy schema-11 refusal, Git network failure classification).
- Release app build with regenerated bindings, strict Swift 6 compile, packaged resources and ad-hoc signature.
- Native suites: startup Activity, editing coordination, Sequential Run now, proposal review, conversations, quit lifecycle, awaited catalog refresh. Actual signed-app inspection of the catalog, document and Activity.
- Not selected: real provider/model runs and APFS-remount checks.

## Still not done

- T2.10: REQ-050.9 lock-hold and queue-wait budgets were never measured on macOS, so they remain proposed targets.
- T6.3: the parity ledger baseline was not recorded (the ledger file was removed on 2026-10-16).
- The per-task "Verified on macOS" boxes in [tasks.md](../tasks.md) were not ticked individually; the 2026-10-06 integrated run above is the record.

## Later changes

The core now lives on in `main` and has moved on from the baseline: schema 11 is the frozen baseline and `storage.rs` carries later transactional upgrade steps (`UPGRADES`). The `macOS/` app and `crates/peer-spec-ffi` are no longer maintained, so native adoption claims describe the state on 2026-10-06 only.
