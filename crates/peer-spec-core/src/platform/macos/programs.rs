//! Codex search locations and native-program checks for macOS (SPEC-008 design §5.5).
//!
//! Official installer locations are the standalone installer's default directory and the Codex
//! and ChatGPT app bundles (current and legacy layouts); Homebrew's fixed executables are the
//! package layouts. The npm package layout is not searched on macOS until it is proven here.
use crate::platform::{CodexLocations, CodexRelocation, ProgramRefusal, WebBrowserLaunch};
use std::io;
use std::path::{Path, PathBuf};

/// The default web browser is resolved in the desktop host on macOS (Launch Services through the
/// host's AppKit bindings, SPEC-024 design §14); the core has no AppKit binding, so it reports
/// the primitive unavailable rather than guessing.
pub(crate) fn open_in_default_web_browser(_file: &Path) -> io::Result<WebBrowserLaunch> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "on macOS the desktop host resolves the default web browser",
    ))
}

const CODEX_BUNDLE: &str = "/Applications/Codex.app/Contents/Resources/codex";
const CHATGPT_BUNDLE: &str = "/Applications/ChatGPT.app/Contents/Resources/codex";
const CODEX_PACKAGE: &str = "/Applications/Codex.app/Contents/Resources/codex-cli/bin/codex";
const CHATGPT_PACKAGE: &str = "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex";
const CODEX_NATIVE_PACKAGE: &str =
    "/Applications/Codex.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex";
const CHATGPT_NATIVE_PACKAGE: &str =
    "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex";

/// The target triple naming the native binary's directory in the Codex npm package.
#[cfg(target_arch = "aarch64")]
pub(crate) const NATIVE_TARGET_TRIPLE: &str = "aarch64-apple-darwin";
#[cfg(target_arch = "x86_64")]
pub(crate) const NATIVE_TARGET_TRIPLE: &str = "x86_64-apple-darwin";

/// Where Codex is searched besides the saved path, `CODEX_INSTALL_DIR` and `PATH`.
pub(crate) fn codex_locations() -> io::Result<CodexLocations> {
    let mut official: Vec<PathBuf> = std::env::home_dir()
        .map(|home| home.join(".local/bin/codex"))
        .into_iter()
        .collect();
    // Current bundles retain a launcher at bin/codex. Prefer their native executable in place,
    // while keeping older bundle layouts usable after an application update or downgrade.
    official.extend(
        [
            CODEX_NATIVE_PACKAGE,
            CODEX_PACKAGE,
            CODEX_BUNDLE,
            CHATGPT_NATIVE_PACKAGE,
            CHATGPT_PACKAGE,
            CHATGPT_BUNDLE,
        ]
        .map(PathBuf::from),
    );
    Ok(CodexLocations {
        official,
        packages: ["/opt/homebrew/bin/codex", "/usr/local/bin/codex"]
            .map(PathBuf::from)
            .to_vec(),
        npm_module_roots: Vec::new(),
    })
}

/// The path shown when no Codex is found: the Codex app bundle's executable.
pub(crate) fn codex_fallback() -> Option<PathBuf> {
    Some(PathBuf::from(CODEX_BUNDLE))
}

/// A vanished app bundle executable follows its relocated layout (in either direction).
pub(crate) fn codex_relocation(saved: &Path) -> Option<CodexRelocation> {
    let relocated = match saved.to_str()? {
        CODEX_BUNDLE => CODEX_PACKAGE,
        CHATGPT_BUNDLE => CHATGPT_PACKAGE,
        CODEX_PACKAGE => CODEX_BUNDLE,
        CHATGPT_PACKAGE => CHATGPT_BUNDLE,
        CODEX_NATIVE_PACKAGE => CODEX_PACKAGE,
        CHATGPT_NATIVE_PACKAGE => CHATGPT_PACKAGE,
        _ => return None,
    };
    Some(CodexRelocation::To(PathBuf::from(relocated)))
}

/// Why macOS would not start the regular file at `path` directly: nobody may execute it. The
/// contents are not inspected, so a script with an interpreter line (an npm launcher) runs as
/// before.
pub(crate) fn native_program_refusal(path: &Path) -> io::Result<Option<ProgramRefusal>> {
    let metadata = std::fs::metadata(path)?;
    Ok((!crate::platform::is_executable(&metadata)).then_some(ProgramRefusal::NotExecutable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_bundle_native_program_precedes_its_launcher_and_can_relocate() {
        let locations = codex_locations().unwrap();
        for (native, launcher) in [
            (CODEX_NATIVE_PACKAGE, CODEX_PACKAGE),
            (CHATGPT_NATIVE_PACKAGE, CHATGPT_PACKAGE),
        ] {
            let position = |path| {
                locations
                    .official
                    .iter()
                    .position(|candidate| candidate == Path::new(path))
                    .unwrap()
            };
            assert!(position(native) < position(launcher));
            assert_eq!(
                codex_relocation(Path::new(native)),
                Some(CodexRelocation::To(PathBuf::from(launcher)))
            );
        }
    }
}
