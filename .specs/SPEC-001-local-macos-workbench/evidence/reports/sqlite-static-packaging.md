# M0 SQLite 3.53.4 packaging proof

Status: **pass for the bounded M0 static-link feasibility gate**. This is a
private disposable prefix. It is not a repository change, production schema,
or production dependency update.

## Inputs and provenance

- Official archive: `src/sqlite-amalgamation-3530400.zip`
- Download URL: `https://www.sqlite.org/2026/sqlite-amalgamation-3530400.zip`
- Archive SHA-256: `1e71ddf93849c6a6ecf58b827c0692073d2dd7ee40196158068f7b29f422e87d`
- Amalgamation `sqlite3.c` SHA3-256: `67f423e9ebbbdc473cbc4772c872ee6b89f31fde4ed0279a5c25d5f65c043a16`
- Header version: `3.53.4`, numeric version `3053004`
- SQLite source ID: `2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc`
- SQLite source is public domain. The source directory retains the
  `libsqlite3-sys` wrapper license and `NOTICE.md` provenance.

## Build

Executed with Apple clang `16.0.0 (clang-1600.0.26.6)`, target
`arm64-apple-darwin24.1.0`, from the exact command in
`logs/build-command.txt`. The build used `-O2 -fPIC`, thread-safe SQLite,
foreign keys by default, FULL WAL synchronous default, defensive mode,
`SQLITE_TRUSTED_SCHEMA=0`, and `SQLITE_OMIT_LOAD_EXTENSION=1`, plus the
existing metadata/FTS5/JSON1/RTREE/STAT4 feature set listed in
`MANIFEST.md`. Compiler stderr was empty.

Output:

- `prefix/lib/libsqlite3.a`
- archive SHA-256:
  `e8faf20b02427ed6685e91f0627bdbcd36e238192523c00950a61058a6e4357f`
- arm64 Mach-O object archive (`file` reported a current ar archive)
- `prefix/include/{sqlite3.h,sqlite3ext.h}`
- `prefix/lib/sqlite3.pc` metadata file

`nm -gU` found no `sqlite3_enable_load_extension` or
`sqlite3_load_extension` symbols.

## Runtime evidence

The direct C smoke binary linked against this archive and opened a fresh
SQLite database. Exact output is in `logs/runtime-smoke.txt`:

```text
sqlite_version=3.53.4
sqlite_source_id=2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc
journal_mode=wal synchronous=2 foreign_keys=1 auto_vacuum=0 defensive=1 trusted_schema=0
threadsafe=1 compile_omit_load_extension=1 compile_default_foreign_keys=1
```

The smoke rejected an invalid foreign-key insert with
`SQLITE_CONSTRAINT_FOREIGNKEY`; WAL was selected explicitly and
`synchronous=FULL` was verified as value `2`.

The unchanged Rust/UniFFI/Swift bridge was then rebuilt with this prefix. The
native build used Rust `1.98.1 (48a229cea 2026-09-01)`, Cargo `1.98.1`, Swift
`6.0.3`, and the linked-library environment below. Build output ended with
`Finished dev profile [unoptimized + debuginfo] target(s) in 7.43s`.

```text
LIBSQLITE3_SYS_USE_PKG_CONFIG=1
SQLITE3_LIB_DIR=/private/tmp/peer-spec-m0-sqlite-current/prefix/lib
SQLITE3_INCLUDE_DIR=/private/tmp/peer-spec-m0-sqlite-current/prefix/include
SQLITE3_STATIC=1
```

Exact bridge output is preserved at
`/private/tmp/peer-spec-m0-rust/final/swift-client/run-output-sqlite-3.53.4.txt`:

```text
bridge=ok
heading=Café 🚀
spans=heading:0..<13,table:14..<61,code:swift:62..<96,code:mermaid:98..<128
comparison=stale first_difference_utf8=54 expected_bytes=128 current_bytes=129
typed_error=emptySource
sqlite_version=3.53.4
sqlite_source_id=2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc
storage=journal_mode:wal,synchronous:2,foreign_keys:1,auto_vacuum:2,rolled_back_parent_count:0,reopened_parent_count:1,reopened_child_count:1
cancellation=swift-task-handler-called-rust-object,rust-future-cancelled
```

This bridge result proves that `libsqlite3-sys 0.38.2` linked the supplied
static archive, and that the existing storage probe observed WAL, FULL
synchronous mode, foreign keys, incremental vacuum, failed-transaction
rollback, and committed rows after close/reopen. It does not prove crash or
power-loss recovery: the rollback case is a failed foreign-key statement with
transaction drop.

## Handoff and limitations

The `libsqlite3-sys` build script selected the external-library branch before
its bundled branch when `LIBSQLITE3_SYS_USE_PKG_CONFIG=1` was set. The audit
shell has no `pkg-config` executable; explicit `SQLITE3_INCLUDE_DIR` and
`SQLITE3_LIB_DIR` therefore exercised the build script's direct static-link
fallback. CI packaging should keep the prefix and these variables in one
controlled build step, and should add a platform packaging check where
`pkg-config` is available or intentionally omitted.

No repository Cargo lockfile, generated source, native probe, or repository
file was changed; the native agent's generated Swift and build outputs remain
under its disposable `/private/tmp/peer-spec-m0-rust` tree. GRDB verification was completed as historical feasibility evidence and
superseded by the selected Rust core. The
current prefix is sufficient to unblock the M0 packaging/runtime feasibility
check; it is not a production release artifact.

A production boundary can represent immutable build provenance as a
`SqliteBuildProfile` (version, source ID, archive hash, compile options) and
startup observations as `SqliteRuntimeFacts` (version, source ID, WAL,
synchronous, foreign keys, auto-vacuum). Those are design notes only; no
shared safety library or production type was added here.
