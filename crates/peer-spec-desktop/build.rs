//! Build script: Tauri's command permissions, and the CEF binary check on Windows and Linux.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

// `COMMANDS`: the application commands, the same list the crate registers.
include!("src/commands/names.rs");

fn main() {
    println!("cargo::rerun-if-changed=src/commands/names.rs");
    // Tauri embeds the window icon in the executable during this build step.
    println!("cargo::rerun-if-changed=icons");
    // Declaring the application commands makes Tauri generate an `allow-<command>` permission for
    // each and deny every command a window's capabilities do not grant (capabilities/main.json).
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("the Tauri build configuration is valid");

    refuse_development_release();

    let target_os = env::var("CARGO_CFG_TARGET_OS").expect("Cargo sets CARGO_CFG_TARGET_OS");
    if target_os == "macos" {
        build_macos_capture();
    }
    if (target_os == "windows" || target_os == "linux")
        && let Err(refusal) = check_cef_distribution()
    {
        panic!("{refusal}");
    }
}

/// Builds the small WebKit snapshot bridge with the same macOS Command Line Tools required
/// by the desktop build. This uses only system frameworks and adds no third-party dependency.
fn build_macos_capture() {
    use std::process::Command;

    const SOURCE: &str = "src/design_capture/macos.m";
    println!("cargo::rerun-if-changed={SOURCE}");
    println!("cargo::rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let object = output.join("design_capture_macos.o");
    let archive = output.join("libpeer_spec_capture.a");
    let architecture = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        other => panic!("unsupported macOS architecture: {other:?}"),
    };
    let deployment = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "14.0".into());
    let compiled = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-c",
            "-fobjc-arc",
            "-fblocks",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-arch",
            architecture,
        ])
        .arg(format!("-mmacosx-version-min={deployment}"))
        .arg(SOURCE)
        .arg("-o")
        .arg(&object)
        .status()
        .expect("macOS Command Line Tools provide clang");
    assert!(
        compiled.success(),
        "the WebKit snapshot bridge must compile"
    );
    let archived = Command::new("xcrun")
        .args(["ar", "crs"])
        .arg(&archive)
        .arg(&object)
        .status()
        .expect("macOS Command Line Tools provide ar");
    assert!(
        archived.success(),
        "the WebKit snapshot bridge must archive"
    );
    println!("cargo::rustc-link-search=native={}", output.display());
    println!("cargo::rustc-link-lib=static=peer_spec_capture");
    println!("cargo::rustc-link-lib=framework=AppKit");
    println!("cargo::rustc-link-lib=framework=WebKit");
}

/// Tauri decides "development" by the `tauri/custom-protocol` feature, not by the Cargo profile
/// (its build script reports `dev = !custom-protocol` as `DEP_TAURI_DEV`). Without the feature the
/// window loads `devUrl` under `devCsp`, so a release build must carry it.
fn refuse_development_release() {
    println!("cargo::rerun-if-env-changed=DEP_TAURI_DEV");
    let release = env::var("PROFILE").is_ok_and(|profile| profile == "release");
    let development = env::var("DEP_TAURI_DEV").is_ok_and(|dev| dev == "true");
    assert!(
        !(release && development),
        "a release build must enable the `tauri/custom-protocol` feature (for example          `cargo build --release --features tauri/custom-protocol`); without it the application          loads the development server and the development CSP"
    );
}

/// The record of the pinned CEF binary distribution (D29).
const CEF_RECORD: &str = "../../tools/cef-fetch/cef-archives.json";
/// Written by `tools/cef-fetch/cef_fetch.py` into a directory it prepared from a verified archive.
const CEF_STAMP: &str = "peer-spec-cef.json";
const PREPARE_HINT: &str = "Run `python tools/cef-fetch/cef_fetch.py prepare` and build with the \
                            CEF_PATH it prints (tools/cef-fetch/README.md).";

/// Refuses a build whose CEF binaries did not come from the recorded, verified archive.
///
/// `cef-dll-sys` resolves its CEF directory from `CEF_PATH`, or downloads one checked only
/// against the CDN's SHA-1 index when `CEF_PATH` is missing or incomplete. It reports the
/// directory it used through its `links` metadata (`DEP_CEF_DLL_WRAPPER_CEF_DIR`), which is
/// available here because this crate depends on it directly, so its build script ran first. The
/// directory must be the one `cef_fetch.py` prepared under `CEF_PATH` for this target, and its
/// stamp must name the archive and hashes in the record.
fn check_cef_distribution() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let record_path = manifest_dir.join(CEF_RECORD);
    println!("cargo::rerun-if-changed={}", record_path.display());
    println!("cargo::rerun-if-env-changed=CEF_PATH");

    let record = read_json(&record_path)?;
    // The pinned versions the About screen and diagnostics show (D31).
    println!(
        "cargo::rustc-env=PEERSPEC_CEF_VERSION={}",
        text(&record, "cef_version", &record_path)?
    );
    println!(
        "cargo::rustc-env=PEERSPEC_CHROMIUM_VERSION={}",
        text(&record, "chromium_version", &record_path)?
    );
    let target = env::var("TARGET").map_err(|e| e.to_string())?;
    let archive = &record["archives"][&target];
    let directory = text(archive, "directory", &record_path)?;
    let short_version = text(&record, "cef_dll_sys_version", &record_path)?
        .split_once('+')
        .map(|(_, cef)| cef.to_owned())
        .ok_or_else(|| {
            format!(
                "{}: cef_dll_sys_version has no CEF build metadata",
                record_path.display()
            )
        })?;

    let cef_path = env::var_os("CEF_PATH").ok_or_else(|| {
        format!("CEF_PATH is not set, so cef-dll-sys downloaded CEF itself. {PREPARE_HINT}")
    })?;
    let expected = canonical(&Path::new(&cef_path).join(&short_version).join(&directory))?;
    let used = canonical(Path::new(
        &env::var_os("DEP_CEF_DLL_WRAPPER_CEF_DIR")
            .ok_or("cef-dll-sys did not report its CEF directory (DEP_CEF_DLL_WRAPPER_CEF_DIR)")?,
    ))?;
    if used != expected {
        return Err(format!(
            "cef-dll-sys built against {}, not the prepared {}. {PREPARE_HINT}",
            used.display(),
            expected.display()
        ));
    }

    // A directory makes Cargo re-run this check when any file under it changes.
    println!("cargo::rerun-if-changed={}", used.display());
    let stamp_path = used.join(CEF_STAMP);
    let stamp = read_json(&stamp_path)?;
    for (field, recorded) in [
        ("target", Value::from(target.as_str())),
        ("cef_version", record["cef_version"].clone()),
        ("name", archive["name"].clone()),
        ("sha1", archive["sha1"].clone()),
        ("sha256", archive["sha256"].clone()),
    ] {
        if stamp[field] != recorded {
            return Err(format!(
                "{} records {field} {}, the CEF record {}. {PREPARE_HINT}",
                stamp_path.display(),
                stamp[field],
                recorded
            ));
        }
    }
    check_file_sizes(&used, &stamp["files"], &stamp_path)
}

/// Compares the CEF directory with the stamp's file manifest: the same files, each with its
/// recorded size. cef-dll-sys copies these files next to the executable, so an added or missing
/// file would change what ships. Content hashes are checked by `cef_fetch.py verify`, which is too
/// slow for every build.
fn check_file_sizes(cef_dir: &Path, manifest: &Value, stamp_path: &Path) -> Result<(), String> {
    let manifest = manifest.as_object().ok_or_else(|| {
        format!(
            "{} has no file manifest. {PREPARE_HINT}",
            stamp_path.display()
        )
    })?;
    let mut found = Vec::new();
    list_files(cef_dir, cef_dir, &mut found)?;
    found.retain(|(name, _)| name != CEF_STAMP && name != "archive.json");
    if found.len() != manifest.len() {
        return Err(format!(
            "{} holds {} files, its manifest {}. {PREPARE_HINT}",
            cef_dir.display(),
            found.len(),
            manifest.len()
        ));
    }
    for (name, size) in found {
        if manifest.get(&name).and_then(|entry| entry["size"].as_u64()) != Some(size) {
            return Err(format!(
                "{name} in {} differs from its manifest. {PREPARE_HINT}",
                cef_dir.display()
            ));
        }
    }
    Ok(())
}

/// Every file under `directory` as (path relative to `root` with `/` separators, size).
fn list_files(root: &Path, directory: &Path, files: &mut Vec<(String, u64)>) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot list {}: {error}", directory.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("cannot list {}: {error}", directory.display()))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if metadata.is_symlink() {
            return Err(format!(
                "{} is a symbolic link; a prepared CEF directory holds none. {PREPARE_HINT}",
                path.display()
            ));
        }
        if metadata.is_dir() {
            list_files(root, &path, files)?;
        } else {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            files.push((relative, metadata.len()));
        }
    }
    Ok(())
}

fn read_json(path: &Path) -> Result<Value, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("{} is not valid JSON: {error}", path.display()))
}

fn text(value: &Value, field: &str, source: &Path) -> Result<String, String> {
    value[field]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{} has no {field} for this target", source.display()))
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|error| format!("cannot resolve {}: {error}", path.display()))
}
