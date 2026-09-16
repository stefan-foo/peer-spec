# Dependency audit evidence

The public archive uses `LicenseRef-Peer-Spec` for first-party packages. See the [project license](../../LICENSE). Third-party entries retain their original terms.

This directory retains the historical metadata and public advisory request/result
files used for the Peer Spec M1 dependency review. The application files match
`Cargo.lock`; generator files match `tools/uniffi-cli/Cargo.lock`.

- `cargo-metadata.json`: locked application metadata, 122 packages (120 registry).
- `uniffi-generator-cargo-metadata.json`: isolated generator metadata, 81 packages (80 registry).
- `application-license-inventory.tsv` and `generator-license-inventory.tsv`: package license expressions, including local packages.
- `../RUST_NOTICES.txt` (under `vendor`): one deterministic file containing each application registry package’s exact license/notice text, source headers, and fallback archive READMEs.
- `application-osv-querybatch.json` / `application-osv-results.json`: 120 exact crates.io package/version queries and results, refreshed for the anchor-relocation dependency on 2026-09-16.
- `generator-osv-querybatch.json` / `generator-osv-results.json`: 80 exact generator dependency queries and results.

Both result files contain no advisory IDs. Re-run the queries at release time;
OSV is a point-in-time public service and the retained response is audit
provenance, not a permanent security guarantee. Metadata may contain absolute
Cargo build paths from the audit host; those fields are not runtime paths.

The notice generator uses only Python 3.11+ standard-library modules and the exact offline Cargo source cache; it performs no network access. From the repository root, set `export CARGO_HOME=/path/to/audited/cargo-home`, then regenerate with `python3 scripts/generate-rust-notices.py --cargo-home "$CARGO_HOME"` and verify with `python3 scripts/prepare-rust-licenses.py --cargo-home "$CARGO_HOME"`.
If that cache is not populated, perform the one-time locked setup with `cargo fetch --locked`; subsequent builds and notice verification use `--offline` and never download dependencies.
