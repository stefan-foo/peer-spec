# E1A-01 baseline preparation

Date: 2026-10-03. Selected design: [design.md](../design.md), with [plan.md](../plan.md) as the architecture source. Authorized scope: baseline capture tooling, focused tests and the [parity ledger](parity-ledger.md). **E1A-01 remains incomplete** pending a stable working-tree baseline and current populated-workbench review of the ledger. No later task or platform acceptance is claimed.

## Changes and baseline provenance

- Added [capture-electron-baseline.py](../../../scripts/capture-electron-baseline.py) and [test-electron-baseline.py](../../../scripts/test-electron-baseline.py), using the Python standard library and installed Git/toolchain commands only. No dependency, lockfile, product source, schema, source-identity, provider-policy or UniFFI contract change was made by this increment.
- The capture records HEAD, NUL-delimited Git status, tracked/nonignored untracked file hashes and sizes, missing files, symlink targets and optional native-bundle/toolchain identities. It excludes file contents/diffs and personal app data. Git queries disable optional locks, inherited Git routing and fsmonitor; the output is exclusively created. This is metadata, **not a recoverable backup or an atomic snapshot**.
- HEAD was `8f4b50b2b7c19aa82fca0d0e105daa05471e3e54`. The early scan recorded 51 preexisting modified/untracked paths. Requirements/tasks in this change, SPEC-001 edits, agent/review/storage/FFI/Swift edits and `CONFLICT_ANALYSIS.md` were retained, without adopting their behavior as verified Electron work.
- Other work continued during capture/build. Seven initially changed files acquired different hashes: `agent/runner/session.rs`, `review.rs`, `AgentComposer.swift`, `AgentPresentation.swift`, `ConversationWorkspace.swift`, `agent/runner/context.rs` and `EditingActivity.swift`. Additional local changes appeared, including `AgentControls.swift` and native proposal checks. None was reverted or edited by this increment. The generated report is a timestamped observation, not a freeze of that concurrent work or a proof that every current source byte produced the observed binary.
- The report captured at `2026-10-03T15:52:29.149454+00:00` contains 374 source-path records, 56 status entries and 37 bundle-path records. These counts describe that observation, not the final checkout.

Local ignored artifacts are retained under [`.build/electron-baseline/`](../../../.build/electron-baseline/):

| Artifact | SHA-256 |
|---|---|
| `initial-local-changes.json` | `54c14a47a1712653339bea526dc7cb01b27f419fe2fd627cf00d2b0d379e71c4` |
| `captured-baseline.json` | `1887c457deb882cd2d13215c169289df6684285a10cbc059286c8ee51a0ebaa9` |
| `swift-build.log` | `84e972fa44f40bc8323000e8f67e91ed414306133ba46ba77fac43625c34da2d` |
| `swift-baseline-window.png` | `5946a21f23f16b585aa41e6904867bd2ee6b5524378a9dca006570c4619f8402` |

The artifacts remain local and ignored; retain them when handing this checkout to another task. Recreating a report requires a new output filename because overwrites are refused.

## Verification actually run

Environment: Apple Silicon arm64, macOS 15.1 / 24B2083; installed Git 2.49.0, Rust/Cargo 1.98.1, Apple Swift 6.0.3, xcrun 70 and xcode-select 2409. The native data-root fixture was on this Mac; NTFS/ext4, remount and real-provider policies were not tested.

1. `python3 scripts/test-electron-baseline.py`: **7 tests passed** in the independently owned test worker against the final tooling. The cases cover dirty/staged/deleted/renamed and hidden/unusual paths, exact BOM/CRLF/binary hashes, ignored paths, symlink-only evidence, unchanged source/index/app, exclusive output and explicit CLI/API failure. One initial assertion about error wording was corrected before the passing run.
2. Full native build: **exit 0**, Rust formatting checked, UniFFI bindings regenerated through the existing workflow, Swift release compiled, resources packaged and local signatures verified. The first attempt could not find Cargo on PATH; the installed pinned toolchain was used explicitly without installing anything:

   ```sh
   PATH="$HOME/.cargo/bin:$PATH" CARGO_BIN="$HOME/.cargo/bin/cargo" ./scripts/build-app.sh
   ```

3. Actual baseline CLI: **exit 0**, source/bundle/toolchain report produced without overwriting existing artifacts:

   ```sh
   PATH="$HOME/.cargo/bin:$PATH" python3 scripts/capture-electron-baseline.py \
     --repo "$PWD" --app "$PWD/.build/Peer Spec.app" \
     --output "$PWD/.build/electron-baseline/captured-baseline.json"
   ```

4. Production app smoke using its existing built-in validation mode: **exit 0 outside the execution sandbox**, isolated app data and orderly quit. The sandboxed attempt aborted with exit 134 and no log output; that attempt establishes no app diagnosis. The same test outside the sandbox rendered the actual window and emitted `PEER_SPEC_VALIDATION_SNAPSHOT`. No personal app data was selected:

   ```sh
   ".build/Peer Spec.app/Contents/MacOS/PeerSpecApp" \
     --data-directory "$PWD/.build/electron-baseline/disposable-state" \
     --validation-snapshot "$PWD/.build/electron-baseline/swift-baseline-window.png" \
     --quit-after-validation
   ```

   The 3216×1800 image was inspected: the complete empty workbench showed the project sidebar/Add Project control, reader toolbar and Choose a Document state without a startup error. A read-only native UI observation also showed the already running app's Inline chat settings/model/reasoning controls; no controls or settings were changed. These observations establish launch/layout only; they do not verify populated workflows or Electron behavior.

![Disposable-state native workbench launch](swift-baseline-window.png)

Observed signed bundle identities:

| Bundle file | Size | SHA-256 |
|---|---:|---|
| `Contents/MacOS/PeerSpecApp` | 13,121,280 | `05f74320489ff52d10f9d3d670167c82c97089e1631ad772a36e398d79238286` |
| `Contents/Frameworks/libpeer_spec_ffi.dylib` | 9,773,760 | `7fbb97410e4b30e9b357e58f48eb6184449750c61fd573f8a56040b6bf0cba6e` |
| `Contents/Info.plist` | 961 | `22d50f70eb65f35c0ce6658c9e20f8f07c150ce0ec76141911e76211287e7c0e` |

5. New artifact links and ledger ID coverage: all local Markdown targets resolved, including 175 ledger references. The coverage appendix explicitly maps all **44 retained requirement headings and 152 scenario rows**. This is a document check, not execution of those scenarios. The signed bundle and both tool scripts still matched their captured hashes after the smoke test.

## Remaining work and compatibility

The ledger distinguishes historical native/core evidence, unverified local changes, incomplete retained V1 requirements, pending V1 collaboration and later offline/external-review scope. Current local `storage.rs` declares schema 9 and accepts/upgrades 7/8, while README/plan/E1A-03 still describe 8/7. E1A-03 must inspect and prove the supported upgrade baseline; this increment makes no schema change.

Complete the populated current-app/feature review and stable baseline before marking E1A-01 complete. Then E1A-02 reconciles the platform allocation and detailed contracts. Exact dependencies/toolchains, Electron macOS data-root policy and actual Windows/Linux source/provider proofs remain their existing gates. No Electron shell/backend, listener, collaboration session or new library was added. No Rust behavioral suite or unrelated native suite was selected for this script/documentation change; the complete build and smoke were the explicitly requested macOS preservation evidence. No ADR was promoted or change archived.
