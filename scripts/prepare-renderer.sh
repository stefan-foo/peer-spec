#!/bin/bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
renderer_root="$repo_root/vendor/renderer"

command -v openssl >/dev/null 2>&1 || { printf 'openssl is required for renderer hash verification.\n' >&2; exit 2; }
command -v python3 >/dev/null 2>&1 || { printf 'python3 is required to validate renderer manifest JSON.\n' >&2; exit 2; }

python3 - "$renderer_root/manifest.json" <<'PY'
import json, sys
from pathlib import Path
manifest = json.loads(Path(sys.argv[1]).read_text())
expected = manifest.get("resources", {})
if manifest.get("versions") != {
    "mermaid": "11.17.2",
    "dompurify": "3.4.15",
    "highlight.js": "11.12.0",
}:
    raise SystemExit("renderer version manifest changed from the audited pins")
if not expected:
    raise SystemExit("renderer manifest has no resources")
for relative in expected:
    if not (Path(sys.argv[1]).parent / relative).is_file():
        raise SystemExit(f"missing renderer resource: {relative}")
for relative in manifest.get("licenses", {}).values():
    values = relative if isinstance(relative, list) else [relative]
    for item in values:
        if not (Path(sys.argv[1]).parent / item).is_file():
            raise SystemExit(f"missing renderer license notice: {item}")
PY

verify_sha256() {
  local relative=$1 expected=$2 actual
  actual=$(openssl dgst -sha256 "$renderer_root/$relative" | awk '{print $NF}')
  test "$actual" = "$expected" || {
    printf 'Renderer SHA-256 mismatch for %s: expected %s, got %s\n' "$relative" "$expected" "$actual" >&2
    exit 2
  }
}

verify_sha256 vendor/dompurify.js 979b6c28df92881a36009de0bda1e866bee043ad69d36e54509e7210723d9af4
verify_sha256 vendor/highlight.css 603240e9a7c78cbb006986228155c433b14ac61236805eaa79bfeb96d3c73f75
verify_sha256 vendor/highlight.swift.bundle.js 5c94980e4b4fe4a96d1aba6911d65c0ce72ac8fa5c3113f152fa4c6a3e9863df
verify_sha256 vendor/mermaid.js cd38f56d0c20c6616970b40d2089d3cbd3879dcc5b6e313d69b9bd20ea58dad6
printf 'Renderer resources verified: Mermaid 11.17.2, DOMPurify 3.4.15, highlight.js 11.12.0.\n'
