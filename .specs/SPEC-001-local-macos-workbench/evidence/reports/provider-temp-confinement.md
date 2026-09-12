# Stable 0.154.0 shell-preserving temporary-path confinement

Date: 2026-09-13

## Conclusion

The M0 temporary-path failure has a supported configuration fix in the pinned
official `codex-cli 0.154.0`. Keep `:minimal = "read"` for the macOS runtime,
keep the managed run scratch outside the global temporary trees, set `TMPDIR`
to that managed scratch, and add terminal unreadable-glob entries for the two
canonical global temporary trees:

```toml
[permissions.peer-iterate.filesystem]
":root" = "deny"
":minimal" = "read"
":tmpdir" = "deny"
":slash_tmp" = "deny"
"/private/tmp" = "deny"
"/private/tmp{,/**}" = "deny"
"/private/var/tmp" = "deny"
"/private/var/tmp{,/**}" = "deny"
"/absolute/run/spec" = "write"
"/absolute/run/scratch" = "write"
"/absolute/captured/scripts" = "read"
"/absolute/homebrew/bin" = "read"
"/absolute/homebrew/Cellar/python@3.13/3.13.3" = "read"

[permissions.peer-iterate.network]
enabled = false
```

The versioned Homebrew Python path is host-specific evidence, not a portable
constant. Production must resolve and validate its configured interpreter and
grant only the launcher/runtime paths required by that pinned toolchain.

## Root cause in the official stable tag

In OpenAI Codex tag `rust-v0.154.0`,
`codex-rs/sandboxing/src/seatbelt.rs` lines 24-31 defines
`MACOS_PROCESS_PLATFORM_DEFAULTS` with unconditional read/write allows for
`/tmp`, `/private/tmp`, `/var/tmp`, and `/private/var/tmp`.

`FileSystemSandboxPolicy::include_platform_defaults()` returns true when a
restricted policy contains readable `:minimal`. `create_seatbelt_command_args`
then appends the process defaults at lines 961-978. Ordinary exact deny entries
do not generate a final Seatbelt deny when no broader readable root contains
them, so the later platform allows reopen those paths.

Unreadable glob entries take a different route. Lines 592-631 compile each
unreadable glob into both `(deny file-read* ...)` and `(deny file-write* ...)`.
That block is appended after the platform defaults at line 979. The brace glob
`/private/tmp{,/**}` matches the directory itself and every descendant; the
same form covers `/private/var/tmp`. This closes both canonical trees and their
`/tmp` and `/var/tmp` aliases without disabling the rest of `:minimal`.

Official sources:

- https://raw.githubusercontent.com/openai/codex/rust-v0.154.0/codex-rs/sandboxing/src/seatbelt.rs
- https://raw.githubusercontent.com/openai/codex/rust-v0.154.0/codex-rs/protocol/src/permissions.rs
- https://raw.githubusercontent.com/openai/codex/rust-v0.154.0/codex-rs/sandboxing/src/seatbelt_read_only_platform_defaults.sbpl

Removing `:minimal` is not viable: the live App Server command probe aborted
`/bin/sh` with exit 134 before producing output because the same switch also
supplies required macOS loader, device, and IPC policy.

## Live fake-runtime evidence

No model turn, credential, account, or real model endpoint was used. The probe
used App Server `command/exec` against disposable sentinels.

With the brace globs active:

- shell execution completed with exit 0;
- specification writes and managed-scratch writes succeeded;
- a configured read-only root rejected writes;
- listing either canonical global temp directory was denied;
- reads and writes below `/tmp`, `/private/tmp`, `/var/tmp`, and
  `/private/var/tmp` were denied;
- a captured Python script ran with the explicitly read-only Homebrew Python
  launcher/runtime;
- Python wrote through `tempfile` only to the managed `TMPDIR` and was denied
  read/write access to the global temp sentinel.

The `:minimal` profile intentionally retains the official platform-default
system read set, including `/etc`; that is required runtime context and must be
treated as part of the provider's declared immutable baseline. Prior probes
already established ungranted user/repository siblings, link escapes, in-root
denies, tool network, and process cleanup behavior.

Reproducer: `reproduce_tmp_glob_deny.py`

Sanitized output: `tmp-glob-deny-output.txt`

All generated `.local`, `/private/tmp`, and `/private/var/tmp` sentinel roots
were absent after the final probe. The script closes App Server stdin and waits
for its exit in `finally`.
