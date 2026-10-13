#!/bin/bash
# Cache SQLite by source, compiler/SDK identity and verified output bytes.
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
prefix=${1:-"$repo_root/.build/sqlite-prefix"}
# Check containment before the cache creates its lock or metadata directory.
prefix=$(python3 - "$repo_root/.build" "$prefix" <<'PY_PATH'
from pathlib import Path
import sys
root, output = (Path(value).resolve() for value in sys.argv[1:])
if root not in output.parents:
    raise SystemExit("Refusing SQLite output outside .build: " + str(output))
print(output)
PY_PATH
)
cc=${CC:-clang}
identity="$(command -v "$cc")
$($cc --version)
$(xcrun --show-sdk-path)
$(xcrun --show-sdk-version)
${SDKROOT:-}
${MACOSX_DEPLOYMENT_TARGET:-}"
args=()
for input in sqlite3.c sqlite3.h sqlite3ext.h SOURCE-MANIFEST.txt; do
  args+=(--input "$repo_root/vendor/sqlite/$input")
done
for output in lib/libsqlite3.a include/sqlite3.h include/sqlite3ext.h lib/pkgconfig/sqlite3.pc BUILD-MANIFEST.txt BUILD-COMMAND.txt; do
  args+=(--output "$prefix/$output")
done
python3 "$script_dir/build-cache.py" --key "$prefix/cache.json" \
  --identity "$identity" --input "$script_dir/compile-sqlite.sh" --input "$0" \
  --input "$repo_root/tools/sqlite-build/reviewed-options.txt" \
  "${args[@]}" -- "$script_dir/compile-sqlite.sh" "$prefix"
