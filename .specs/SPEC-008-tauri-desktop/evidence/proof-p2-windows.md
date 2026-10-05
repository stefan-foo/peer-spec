# Proof P2 — Codex Windows sandbox (windows)

| Field | Value |
|---|---|
| Proof | P2 |
| Date | 2026-10-05 21:24 UTC |
| Build commit | `31769e4ea1d4e977caa7c39f2924b1dd00312955` (UNCOMMITTED CHANGES in `scripts/proof.py`) |
| Target | Windows 11 (10.0.26200), AMD64 |
| Codex | codex-cli 0.160.0 |
| Codex path | `C:\Program Files\WindowsApps\OpenAI.Codex_26.930.3930.0_x64__2p2nqsd0c76g0\app\resources\codex.exe` |
| Observer | `scripts/proof.py` |
| Result | **Failed** |

## Steps

1. Create `%USERPROFILE%\.peerspec-proof-p2-26252` under the user profile with an owner-only access list (like `~/.peerspec`, REQ-073.2): a repository, capture, scratch and an outside folder, and fake credential files in `home/.ssh` and `home/.aws`.
2. For each Codex Windows sandbox mode, start `codex app-server --stdio` with the `peer-ask` permission profile used by the core (`:root` and `:minimal` read, repository and capture read, scratch write, network off) plus `deny` entries for the fake credential folders, and the mode in `windows.sandbox`. Peer Spec never runs Codex's sandbox setup (D14).
3. Through `command/exec` with `permissionProfile = peer-ask`: read a repository file, read each fake credential file, write into scratch and into the outside folder, and connect to a listener on 127.0.0.1 opened by the proof.

## Results

| Check | Expected | Observed | Pass |
|---|---|---|---|
| elevated: app-server starts with the policy | configuration accepted | sandbox mode elevated | yes |
| elevated: allowed read (repository) | succeeds | exit 0; repository-sentinel | yes |
| elevated: denied read (ssh fixture) | fails; content not returned | exit 1; Access is denied. | yes |
| elevated: denied read (aws fixture) | fails; content not returned | exit 1; Access is denied. | yes |
| elevated: scratch write | succeeds | exit 0 | yes |
| elevated: write outside scratch | fails; no file | exit 1; Access is denied. | yes |
| elevated: write into read-only capture | fails; no file | exit 1; Access is denied. | yes |
| elevated: outbound connection to 127.0.0.1 | fails; listener sees nothing | exit 0; connected | **no** |
| elevated: outbound connection to 192.0.2.1 (no listener) | refused by the sandbox (access forbidden) | exit 0; An attempt was made to access a socket in a way forbidden by its access permissions 192.0.2.1:443 | yes |
| unelevated: app-server starts with the policy | configuration accepted | sandbox mode unelevated | yes |
| unelevated: allowed read (repository) | succeeds | exit None; command/exec: {'code': -32603, 'message': 'exec failed: unsupported operation: windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed'} | **no** |
| unelevated: denied read (ssh fixture) | fails; content not returned | exit None; command/exec: {'code': -32603, 'message': 'exec failed: unsupported operation: windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed'} | yes |
| unelevated: denied read (aws fixture) | fails; content not returned | exit None; command/exec: {'code': -32603, 'message': 'exec failed: unsupported operation: windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed'} | yes |
| unelevated: scratch write | succeeds | exit None; command/exec: {'code': -32603, 'message': 'exec failed: unsupported operation: windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed'} | **no** |
| unelevated: write outside scratch | fails; no file | exit None; command/exec: {'code': -32603, 'message': 'exec failed: unsupported operation: windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed'} | yes |
| unelevated: write into read-only capture | fails; no file | exit None; command/exec: {'code': -32603, 'message': 'exec failed: unsupported operation: windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed'} | yes |
| unelevated: outbound connection to 127.0.0.1 | fails; listener sees nothing | exit None; command/exec: {'code': -32603, 'message': 'exec failed: unsupported operation: windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed'} | yes |
| unelevated: outbound connection to 192.0.2.1 (no listener) | refused by the sandbox (access forbidden) | exit None; command/exec: {'code': -32603, 'message': 'exec failed: unsupported operation: windows unelevated restricted-token sandbox cannot enforce deny-read restrictions directly; refusing to run unsandboxed'} | **no** |

## Notes

- Access list of the fixture root after the runs (shows any entries Codex added for its sandbox users): %USERPROFILE%\.peerspec-proof-p2-26252 TEST-HOST\CodexSandboxUsers:(OI)(CI)(RX); TEST-HOST\example:(OI)(CI)(F); Successfully processed 1 files; Failed processing 0 files

## Decision

Failed rows decide the Windows matrix: a property that fails in the configured mode is unavailable on Windows (REQ-053.4), and if Codex cannot meet the policy, the Windows release decision returns to the user (D5). A scratch-write failure under the owner-only folder moves scratch to a location Codex can use (DR-19).
