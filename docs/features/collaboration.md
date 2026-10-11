# Collaboration settings

In the Tauri app, **Settings → General → Collaboration** has an **Enable collaboration** switch.
It is off for a fresh installation and works without Codex or another configured agent. Its info
icon opens the app's accessible help popover. The section shows Off, Ready, Active, Turning off,
or a visible failure. Share and Join controls are a later increment.

Enabling saves the choice and makes the capability ready. It starts no session, listener,
discovery browser, connection or provider. Restart keeps the choice and starts idle. Turning it
off fences callbacks and stops registered hosting, joined connections, discovery and retries.
Re-enabling never restarts those resources. Local copies, history, drafts, source recovery and
device identity remain available.

A failed preference commit leaves the runtime off with an error; the previously committed
choice may still be read after restart. Retry the setting before restarting. Missing or invalid
stored state is a typed failure, never treated as a fresh default.
The Retry button repeats the original choice, including a failed turn-off whose switch now
shows Off.

Schema 17 upgrades schema 16 transactionally and preserves local data. Older builds cannot open
the upgraded store. The identity namespace now uses the installation UUID, so moving the data
directory retains it. P0's old path-based credential entries are not reused: one-time re-pairing
is required. Copying/restoring an installation is not a supported authority resume.

The SQLite known-people/known-hosts adapters are bounded to 1,000 entries each and borrow the
owning security transaction. Durable session admission, membership and the independent restore
fence remain P0/P2 integration work; these tables alone do not authorize restored sessions.

Validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- storage collaboration change_feed
wire`; `pwsh scripts/test-core.ps1 -p peer-spec-core --test baseline_store`; in `desktop/`,
`npx vitest run src/features/settings`, `npm run typecheck`, `npm run lint`. Native Swift Settings
adoption and real app visual checks are tracked in SPEC-008's mac-session record, section 35.

## Native macOS settings

Native Settings → Collaboration exposes the existing core capability independently of provider
configuration. The switch, typed status, visible failures and info popover work without Codex;
enabling only saves the capability and starts no listener, discovery or session. Restart retains
the choice and stays idle. Share/Join UI remains unavailable in the native app.

Focused native check: `scripts/test-native-storage.sh --collaboration-only` after
`scripts/build-app.sh`.
