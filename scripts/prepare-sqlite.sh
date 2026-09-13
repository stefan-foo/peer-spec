#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
source_dir="$repo_root/vendor/sqlite"
manifest="$source_dir/SOURCE-MANIFEST.txt"
prefix=${1:-"$repo_root/.build/sqlite-prefix"}
mkdir -p "$(dirname -- "$prefix")"
prefix="$(cd -- "$(dirname -- "$prefix")" && pwd)/$(basename -- "$prefix")"

case "$prefix" in
  "$repo_root/.build"/*) ;;
  *) printf 'Refusing SQLite output outside .build: %s\n' "$prefix" >&2; exit 2 ;;
esac

for required in "$source_dir/sqlite3.c" "$source_dir/sqlite3.h" "$source_dir/sqlite3ext.h" "$manifest"; do
  test -f "$required" || { printf 'Missing vendored SQLite input: %s\n' "$required" >&2; exit 2; }
done

command -v clang >/dev/null 2>&1 || { printf 'clang is required; install the macOS Command Line Tools.\n' >&2; exit 2; }
command -v ar >/dev/null 2>&1 || { printf 'ar is required; install the macOS Command Line Tools.\n' >&2; exit 2; }
command -v openssl >/dev/null 2>&1 || { printf 'openssl is required for source/archive hash verification.\n' >&2; exit 2; }

read_manifest_value() {
  awk -F= -v key="$1" '$1 == key { print substr($0, index($0, "=") + 1); exit }' "$manifest"
}

expected_version=$(read_manifest_value SQLITE_VERSION)
expected_source_id=$(read_manifest_value SQLITE_SOURCE_ID)
expected_c_sha3=$(read_manifest_value SQLITE3_C_SHA3_256)
actual_c_sha3=$(openssl dgst -sha3-256 "$source_dir/sqlite3.c" | awk '{print $NF}')
test "$actual_c_sha3" = "$expected_c_sha3" || {
  printf 'Vendored sqlite3.c SHA3-256 mismatch: expected %s, got %s\n' "$expected_c_sha3" "$actual_c_sha3" >&2
  exit 2
}

grep -q "SQLITE_VERSION_NUMBER 3053004" "$source_dir/sqlite3.h" || {
  printf 'Vendored sqlite3.h is not SQLite 3.53.4.\n' >&2
  exit 2
}

grep -q "$expected_source_id" "$source_dir/sqlite3.c" || {
  printf 'Vendored sqlite3.c does not contain the recorded SQLite source ID.\n' >&2
  exit 2
}

cc=${CC:-clang}
archive="$prefix/lib/libsqlite3.a"
object_dir="$repo_root/.build/sqlite-object"
object="$object_dir/sqlite3.o"
mkdir -p "$object_dir" "$prefix/include" "$prefix/lib"
rm -f "$object" "$archive"

flags=(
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
  -DSQLITE_ENABLE_FTS3
  -DSQLITE_ENABLE_FTS3_PARENTHESIS
  -DSQLITE_ENABLE_FTS5
  -DSQLITE_ENABLE_JSON1
  -DSQLITE_ENABLE_MEMORY_MANAGEMENT
  -DSQLITE_ENABLE_RTREE
  -DSQLITE_ENABLE_STAT4
  -DSQLITE_SOUNDEX
  -DSQLITE_USE_URI
  -DHAVE_USLEEP=1
  -DHAVE_ISNAN
  -D_POSIX_THREAD_SAFE_FUNCTIONS
)

{
  printf '%q ' "$cc" "${flags[@]}" -c "$source_dir/sqlite3.c" -o "$object"
  printf '\n'
} > "$prefix/BUILD-COMMAND.txt"
"$cc" "${flags[@]}" -c "$source_dir/sqlite3.c" -o "$object" 2> "$prefix/clang.stderr"
/usr/bin/ar -rcs "$archive" "$object"
ranlib "$archive"
cp "$source_dir/sqlite3.h" "$source_dir/sqlite3ext.h" "$prefix/include/"
cat > "$prefix/lib/sqlite3.pc" <<PC
prefix=$prefix
exec_prefix=\${prefix}
libdir=\${prefix}/lib
includedir=\${prefix}/include

Name: sqlite3
Description: SQLite 3.53.4 vendored static build for Peer Spec
Version: $expected_version
Libs: -L\${libdir} -lsqlite3
Cflags: -I\${includedir}
PC

if nm -gU "$archive" | grep -Eq 'sqlite3_(enable|load)_extension'; then
  printf 'Loadable extension symbols unexpectedly present in %s\n' "$archive" >&2
  exit 2
fi

archive_sha256=$(openssl dgst -sha256 "$archive" | awk '{print $NF}')
cat > "$prefix/BUILD-MANIFEST.txt" <<MANIFEST
SQLITE_VERSION=$expected_version
SQLITE_SOURCE_ID=$expected_source_id
SQLITE3_C_SHA3_256=$actual_c_sha3
SQLITE3_ARCHIVE_SHA256=$archive_sha256
SQLITE3_LIB_DIR=$prefix/lib
SQLITE3_INCLUDE_DIR=$prefix/include
SQLITE3_STATIC=1
LIBSQLITE3_SYS_USE_PKG_CONFIG=1
MANIFEST
printf 'SQLite %s prepared at %s\narchive_sha256=%s\n' "$expected_version" "$prefix" "$archive_sha256"
