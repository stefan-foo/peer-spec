# M0 SQLite 3.53.4 private static prefix

This directory is disposable M0 packaging proof. It is not a repository change
or a production dependency replacement.

## Source

- Official archive: `src/sqlite-amalgamation-3530400.zip`
- Source URL: <https://www.sqlite.org/2026/sqlite-amalgamation-3530400.zip>
- Official archive SHA-256: `1e71ddf93849c6a6ecf58b827c0692073d2dd7ee40196158068f7b29f422e87d`
- Official `sqlite3.c` SHA3-256: `67f423e9ebbbdc473cbc4772c872ee6b89f31fde4ed0279a5c25d5f65c043a16`
- `sqlite3.h` reports version `3.53.4`, number `3053004`, source ID
  `2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc`.
- SQLite source is public domain: <https://www.sqlite.org/copyright.html>.
- `src/NOTICE.md` and `src/libsqlite3-sys-wrapper-LICENSE` retain provenance.

## Build

Apple clang: Apple clang 16.0.0 (`clang-1600.0.26.6`), arm64.

The exact command is in `logs/build-command.txt`. The effective flags are:

```text
-arch arm64 -O2 -fPIC
-DSQLITE_THREADSAFE=1
-DSQLITE_DEFAULT_FOREIGN_KEYS=1
-DSQLITE_DEFAULT_WAL_SYNCHRONOUS=2
-DSQLITE_DEFAULT_DEFENSIVE=1
-DSQLITE_TRUSTED_SCHEMA=0
-DSQLITE_OMIT_LOAD_EXTENSION=1
-DSQLITE_ENABLE_API_ARMOR
-DSQLITE_ENABLE_COLUMN_METADATA
-DSQLITE_ENABLE_DBSTAT_VTAB
-DSQLITE_ENABLE_FTS3 -DSQLITE_ENABLE_FTS3_PARENTHESIS -DSQLITE_ENABLE_FTS5
-DSQLITE_ENABLE_JSON1 -DSQLITE_ENABLE_MEMORY_MANAGEMENT
-DSQLITE_ENABLE_RTREE -DSQLITE_ENABLE_STAT4 -DSQLITE_SOUNDEX
-DSQLITE_USE_URI -DHAVE_USLEEP=1 -DHAVE_ISNAN -D_POSIX_THREAD_SAFE_FUNCTIONS
```

The build produced an arm64 static archive with no compiler diagnostics:

- `prefix/lib/libsqlite3.a` SHA-256:
  `e8faf20b02427ed6685e91f0627bdbcd36e238192523c00950a61058a6e4357f`
- `prefix/include/sqlite3.h`
- `prefix/include/sqlite3ext.h`
- `prefix/lib/sqlite3.pc` (metadata; the audit shell has no `pkg-config` executable)

`nm -gU prefix/lib/libsqlite3.a` produced no
`sqlite3_enable_load_extension` or `sqlite3_load_extension` symbols.

## C runtime smoke

`runtime-smoke.c` was linked directly against the archive and executed with a
fresh database. `logs/runtime-smoke.txt` records:

```text
sqlite_version=3.53.4
sqlite_source_id=2026-07-24 19:02:57 bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc
journal_mode=wal synchronous=2 foreign_keys=1 auto_vacuum=0 defensive=1 trusted_schema=0
threadsafe=1 compile_omit_load_extension=1 compile_default_foreign_keys=1
```

The smoke also rejected an invalid foreign-key insert with
`SQLITE_CONSTRAINT_FOREIGNKEY`. WAL mode was explicitly selected, and
`synchronous=FULL` was verified as value `2`.

## Rust link handoff

For the unchanged native Rust/UniFFI probe, select the linked-library branch of
`libsqlite3-sys` with:

```text
LIBSQLITE3_SYS_USE_PKG_CONFIG=1
SQLITE3_LIB_DIR=/private/tmp/peer-spec-m0-sqlite-current/prefix/lib
SQLITE3_INCLUDE_DIR=/private/tmp/peer-spec-m0-sqlite-current/prefix/include
SQLITE3_STATIC=1
```

`libsqlite3-sys` checks the `LIBSQLITE3_SYS_USE_PKG_CONFIG` branch before its
bundled branch. With `SQLITE3_LIB_DIR` set, it uses the supplied include path
and static link directory even when the system `pkg-config` executable is not
present. The native agent must record the Rust/UniFFI/Swift probe's returned
`sqlite_version` and `sqlite_source_id`; this C smoke is not a substitute for
that bridge result.

No lockfile, generated source, native probe, or repository file was changed.
