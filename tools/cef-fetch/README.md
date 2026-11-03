# cef-fetch

Prepares the pinned CEF (Chromium Embedded Framework) binary distribution that the desktop host
builds against on Windows and Linux (SPEC-008 D29). macOS uses the system WebKit and needs no CEF.

`cef-archives.json` is the checked-in record: the CEF and Chromium versions, the `cef-dll-sys`
crate version that binds them, and per target the archive name, size, SHA-1 (as published in the
CEF CDN index) and SHA-256 (computed when the version was pinned).

## How CEF reaches the build

`tauri-runtime-cef` depends on `cef` and `cef-dll-sys` (exact `=154.5.0+154.0.34`). The build script
of `cef-dll-sys` needs a CEF distribution:

- With `CEF_PATH` set to a directory that contains `<CEF version>/cef_<os>_<arch>/` (for example
  `154.0.34/cef_windows_x86_64/`), it uses that tree and checks only that `archive.json` names a CEF
  version no newer than its own. Nothing is downloaded.
- Otherwise (no `CEF_PATH`, or the versioned tree is missing), its build dependency `download-cef`
  fetches `index.json` and the `minimal` archive from `https://cef-builds.spotifycdn.com`
  (`CEF_DOWNLOAD_URL` overrides the host), checks the SHA-1 from that same index, and extracts it
  into `OUT_DIR` or under `CEF_PATH`.

It then builds `libcef_dll_wrapper` with CMake and Ninja (MSVC on Windows) and copies the runtime
files (`libcef`, `.pak`, `icudtl.dat`, `locales/`, and everything else in the tree) next to the
built executable in the Cargo target directory.

This tool replaces the unpinned download: it verifies the archive against the record before it is
extracted, and `crates/peer-spec-desktop/build.rs` refuses any build where `cef-dll-sys` used a
directory other than the one prepared here. That check reads the directory `cef-dll-sys` reports
(`DEP_CEF_DLL_WRAPPER_CEF_DIR`), the stamp `peer-spec-cef.json`, and compares every file and its
size with the stamp's manifest. Content hashes of the extracted files are checked by `verify`.

## Usage

Requires Python 3.11.4 or later, standard library only.

```sh
# Download (HTTPS), verify, extract to .build/cef and print CEF_PATH
python tools/cef-fetch/cef_fetch.py prepare

# Offline: take the recorded archive from a local directory, never download
PEERSPEC_CEF_ARCHIVE_DIR=/path/to/archives python tools/cef-fetch/cef_fetch.py prepare

# CI: verify the prepared tree (archive record and every file's SHA-256) and export CEF_PATH
python tools/cef-fetch/cef_fetch.py verify --format github-env >> "$GITHUB_ENV"
```

PowerShell: `python tools/cef-fetch/cef_fetch.py prepare --format powershell | Invoke-Expression`.
Options: `--target <triple>` (default: the host), `--out <dir>` (default: `.build/cef`),
`--archive-dir <dir>` (default: `PEERSPEC_CEF_ARCHIVE_DIR`), `--format shell|powershell|github-env`.
Failures exit with status 2. The environment goes to stdout, diagnostics to stderr.

Build prerequisites besides `CEF_PATH`: CMake and Ninja on `PATH`; on Windows an MSVC developer
environment (`vcvars64.bat`). Keep the Cargo target directory path short on Windows: the CEF
wrapper build fails when its object or PDB paths pass 260 characters.

## Licences and notices

CEF is BSD-3-Clause (`LICENSE.txt`); Chromium and its third-party components are listed in
`CREDITS.html`. Both are copied into the prepared tree, and `cef-dll-sys` copies them next to the
executable. Release notices must include both files for the shipped CEF version (T5.1).

## Updating CEF

CEF follows `tauri-runtime-cef`, which pins `cef` and `cef-dll-sys` exactly. To move to a new
version (D31: high or critical Chromium fixes ship within 14 days of the CEF build that has them):

1. Update `tauri-runtime-cef` (and `cef-dll-sys` in the root `Cargo.toml`) to the release that
   binds the new CEF.
2. Find the `minimal` archives for `windows64` and `linux64` of that CEF version in
   `https://cef-builds.spotifycdn.com/index.json`; record name, size and SHA-1 here.
3. Download each archive, confirm its SHA-1 against the index, and record its SHA-256.
4. Update `cef_version`, `chromium_version` and `cef_dll_sys_version`, then run `prepare` on each
   target and the desktop build.
5. Update `supply-chain/approvals.toml` and `[[binary-distribution]]` in
   `supply-chain/policy.toml`.
