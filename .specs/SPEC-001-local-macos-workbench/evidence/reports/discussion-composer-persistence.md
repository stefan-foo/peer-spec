# Discussion composer persistence — 2026-09-18

Each discussion retains its model, reasoning effort and Comment/Ask/Agent selection across app restarts. Provider defaults remain independent. Restoring a selection never starts a provider turn.

Rust owns the preferences in SQLite schema 6. Unposted drafts transfer their choices to the conversation when the first message commits. Empty composers remain transient; empty replies use the posted conversation's durable preferences. Choice writes do not increment draft/message/resolution versions. Swift serializes autosaves and waits for them at quit; failed writes retain visible choices and refuse successful close acknowledgement.

The transactional upgrade retains earlier content and recovers older discussions' last requested model/effort from run history. Earlier mode selections were not stored and cannot be recovered; they initially use Comment. Schema 6 is not readable by older app builds. No downgrade is implemented.

Validation:

- `scripts/test-core.sh`: 183 passed, 13 explicitly ignored provider/fixture checks. Includes upgrades from schema versions 1–5, model recovery, independent choices, transient drafts, cleared replies, unchanged message versions, invalid values and failed writes.
- `scripts/test-native-conversations.sh`: native session/bridge regression suite, including all three modes, separate discussion models, saved drafts, reopening through the workspace, immediate quit, failed save/retry and absence of provider runs during restoration. Uses disposable state. Clipboard/window checks require macOS service access and restore the clipboard.
- `CARGO_BIN="$(command -v cargo)" scripts/build-app.sh`: regenerated UniFFI bindings, Rust formatting check, Swift release build, packaged resources and verified local signing. Output: `.build/Peer Spec.app`.

No real model turn or manual GUI walkthrough was required for this persistence change. Existing provider-dependent checks remain opt-in.
