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
expected_version_number=$(read_manifest_value SQLITE_VERSION_NUMBER)
expected_source_id=$(read_manifest_value SQLITE_SOURCE_ID)
expected_c_sha3=$(read_manifest_value SQLITE3_C_SHA3_256)
actual_c_sha3=$(openssl dgst -sha3-256 "$source_dir/sqlite3.c" | awk '{print $NF}')
test "$actual_c_sha3" = "$expected_c_sha3" || {
  printf 'Vendored sqlite3.c SHA3-256 mismatch: expected %s, got %s\n' "$expected_c_sha3" "$actual_c_sha3" >&2
  exit 2
}

grep -Eq "^#define SQLITE_VERSION_NUMBER +${expected_version_number}$" "$source_dir/sqlite3.h" || {
  printf 'Vendored sqlite3.h does not match SQLite %s (%s).\n' "$expected_version" "$expected_version_number" >&2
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
mkdir -p "$object_dir" "$prefix/include" "$prefix/lib/pkgconfig"
rm -f "$object" "$archive"

# One reviewed definition list is shared with the Windows/Linux SQLite tool.
# Validate before passing definitions to the compiler; never evaluate file contents.
definitions=$(python3 - "$repo_root/tools/sqlite-build/reviewed-options.txt" <<'PY_OPTIONS'
from pathlib import Path
import re
import sys

path = Path(sys.argv[1])
definitions = [line.strip() for line in path.read_text().splitlines()
               if line.strip() and not line.strip().startswith('#')]
for definition in definitions:
    if not re.fullmatch(r'[A-Za-z0-9_=]+', definition):
        raise SystemExit(f"{path}: invalid definition: {definition}")
for required in ('SQLITE_OMIT_LOAD_EXTENSION=1', 'SQLITE_DEFAULT_DEFENSIVE=1',
                 'SQLITE_TRUSTED_SCHEMA=0'):
    if required not in definitions:
        raise SystemExit(f"{path}: {required} is missing")
print('\n'.join(definitions))
PY_OPTIONS
)
flags=(-arch arm64 -O2 -fPIC)
while IFS= read -r definition; do
  flags+=("-D$definition")
done <<< "$definitions"

{
  printf '%q ' "$cc" "${flags[@]}" -c "$source_dir/sqlite3.c" -o "$object"
  printf '\n'
} > "$prefix/BUILD-COMMAND.txt"
"$cc" "${flags[@]}" -c "$source_dir/sqlite3.c" -o "$object" 2> "$prefix/clang.stderr"
/usr/bin/ar -rcs "$archive" "$object"
ranlib "$archive"
cp "$source_dir/sqlite3.h" "$source_dir/sqlite3ext.h" "$prefix/include/"
cat > "$prefix/lib/pkgconfig/sqlite3.pc" <<PC
prefix=$prefix
exec_prefix=\${prefix}
libdir=\${prefix}/lib
includedir=\${prefix}/include

Name: sqlite3
Description: SQLite $expected_version vendored static build for Peer Spec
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
