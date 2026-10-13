# Native macOS adaptation compatibility notes

Adaptation reference: SPEC-008 `mac-session.md`; upstream main `3e80511` (initial adaptation: `437b0fa`).

Desktop-app developers should delete this file once they have adapted and reviewed these notes.

## Shared core

No shared production API, serialized contract, schema, provider behavior or platform policy was changed for this adaptation. Native macOS consumes the existing core through additive UniFFI wrappers for the durable inbox/bell/read acknowledgements, follow-ups, Collaboration settings, inventory warnings, outstanding proposals, checked external opening and per-view document registration. Windows and Tauri callers require no corresponding API changes.

One shared-core **test** was corrected: `agent::skills::tests::catalog_and_submission_follow_runtime_read_roots` assumed that a temporary package outside the repository was readable through the runtime roots. The current core correctly refuses it. The test now verifies that refusal, then verifies successful resolution when the package belongs to the actual repository root. A frontend change cannot correct this stale Rust assertion. This changes no production authority or Windows/Tauri behavior.

The `references` inventory-opening integration test now compares canonical file identities: macOS's temporary-directory spelling can use `/var` while the checked core destination uses `/private/var`. Both paths are canonicalized before comparison; the expected file and reveal/open variant are still checked. This is a test portability correction, with no source-authority or Windows/Tauri API change.

Two latest-upstream schema fixtures were also corrected without changing production migrations: interrupted README creation now starts from the frozen baseline and historical upgrades to schema 15, instead of stripping a few tables from a current store; baseline-store assertions derive the current build version from a fresh disposable store. A `cfg(test)` storage helper constructs the historical fixture. Frontend changes cannot fix these stale Rust fixtures. Windows and Tauri runtime contracts are unaffected.

## macOS-specific core

`platform/macos/programs.rs` adds the current Codex/ChatGPT nested `CodexCLI.app/Contents/MacOS/codex` executables before their package launchers, retaining older layouts and relocation fallback. The current installed ChatGPT bundle supplies a launcher script at the old `codex-cli/bin/codex` path; the native sibling is proven to load the user's configuration. Executable discovery belongs to the core, so a Swift override would duplicate provider authority and leave other macOS consumers behind. This changes macOS resolution candidates only. It adds no dependency, serialized field, provider-policy change or Windows/Linux path; Tauri on macOS benefits from the same lookup. The P8 proof now enumerates these official layouts too.

## Native boundary and release tooling

- The FFI additions preserve the existing specification-only discussion methods and their explicit refusal of project-owned values (DD-16). Inbox rows retain optional specification/project ownership. Native project discussion editing and creation-proposal review remain unavailable; they are never assigned a synthetic specification identity.
- Additional provider settings/install-state and message-person/delivery-status wrappers retain upstream provider identities and authorship. Native model selections preserve `(provider, model_id)`; remote-human messages are not treated as editable local messages. No core DTO or serialized field was changed.
- Native file events now belong to the existing core runtime. Swift no longer owns a competing FSEvents stream. Main-reader and detached-editor registrations have independent view identities.
- macOS builds select FFI and the containment probe, rather than building the Tauri workspace package. SQLite scripts consume the same reviewed options as the cross-platform Rust tool and prevent system-library fallback.
- Native release inventory adds an exact-version Apache-2.0 license-text fallback for `asn1-rs-impl@0.2.0`, whose checksum-verified published archive omits a license file. The evidence names its exact upstream revision. No dependency or lockfile pin was added or changed; the license gate remains enabled.

The app uses upstream schema 26, including the upstream transactional upgrades through SPEC-009 and SPEC-010. Older applications refuse this newer state. The adaptation introduces no additional database upgrade or downgrade path.
