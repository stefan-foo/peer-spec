//! Provider-neutral execution policy: the containment policy version and Codex executable
//! resolution (T1.25). The translation of the policy into Codex configuration, discovery and the
//! disposable sandbox proof are Codex protocol and live in `providers::codex::policy`.
use super::unavailable;
use crate::WorkbenchError;
use std::path::{Path, PathBuf};

/// The containment policy version a new agent context records (D20). Version 1 is the initial
/// policy, under which every context created before schema 12 ran; an existing context keeps
/// resuming under the version it recorded.
pub(super) const CONTAINMENT_POLICY_VERSION: i64 = 1;

const CODEX_BUNDLE: &str = "/Applications/Codex.app/Contents/Resources/codex";
const CHATGPT_BUNDLE: &str = "/Applications/ChatGPT.app/Contents/Resources/codex";

const CODEX_PACKAGE: &str = "/Applications/Codex.app/Contents/Resources/codex-cli/bin/codex";
const CHATGPT_PACKAGE: &str = "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex";

/// Searches codex-meter installation locations plus current and legacy app bundle layouts.
pub(super) fn default_executable() -> PathBuf {
    select_executable(
        None,
        executable_candidates(
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("CODEX_INSTALL_DIR").as_deref(),
            std::env::home_dir().as_deref(),
        ),
    )
}

fn executable_candidates(
    path: Option<&std::ffi::OsStr>,
    install_dir: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    let mut candidates: Vec<_> = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("codex"))
        .collect();
    if let Some(directory) = install_dir.filter(|directory| Path::new(directory).is_absolute()) {
        candidates.push(Path::new(directory).join("codex"));
    }
    if let Some(home) = home {
        candidates.push(home.join(".local/bin/codex"));
    }
    candidates.extend(
        [
            "/opt/homebrew/bin/codex",
            "/usr/local/bin/codex",
            CODEX_PACKAGE,
            CODEX_BUNDLE,
            CHATGPT_PACKAGE,
            CHATGPT_BUNDLE,
        ]
        .map(PathBuf::from),
    );
    candidates
}

/// Keeps explicit paths authoritative; a vanished bundle follows its relocated CLI first.
pub(super) fn configured_executable(configured: Option<&Path>) -> PathBuf {
    select_executable(configured, vec![default_executable()])
}

fn select_executable(configured: Option<&Path>, candidates: Vec<PathBuf>) -> PathBuf {
    select_executable_with(configured, candidates, Path::exists, is_executable)
}

fn select_executable_with(
    configured: Option<&Path>,
    candidates: Vec<PathBuf>,
    exists: impl Fn(&Path) -> bool,
    executable: impl Fn(&Path) -> bool,
) -> PathBuf {
    if let Some(path) = configured {
        let relocated = match path.to_str() {
            Some(CODEX_BUNDLE) => Some(CODEX_PACKAGE),
            Some(CHATGPT_BUNDLE) => Some(CHATGPT_PACKAGE),
            Some(CODEX_PACKAGE) => Some(CODEX_BUNDLE),
            Some(CHATGPT_PACKAGE) => Some(CHATGPT_BUNDLE),
            _ => None,
        };
        if relocated.is_none() || exists(path) {
            return path.to_owned();
        }
        if let Some(relocated) = relocated.map(Path::new).filter(|path| executable(path)) {
            return relocated.to_owned();
        }
    }
    candidates
        .into_iter()
        .find(|path| executable(path))
        .unwrap_or_else(|| configured.unwrap_or(Path::new(CODEX_BUNDLE)).to_owned())
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && crate::platform::is_executable(&metadata))
}
pub(super) fn verify_binary(executable: &Path) -> Result<(), WorkbenchError> {
    if !crate::platform::PROVIDER_PROFILE_VERIFIED {
        return Err(unavailable(
            "This provider profile is verified only on macOS.",
        ));
    }
    if !executable.is_absolute() || !executable.is_file() {
        return Err(unavailable(
            "Choose an installed absolute Codex executable path.",
        ));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[cfg_attr(not(unix), ignore = "macOS Codex install locations (T1.25)")]
    #[test]
    fn executable_discovery_matches_meter_paths_and_order() {
        assert_eq!(
            executable_candidates(
                Some(std::ffi::OsStr::new("/first:/second::relative")),
                Some(std::ffi::OsStr::new("/custom/bin")),
                Some(Path::new("/Users/tester")),
            ),
            [
                "/first/codex",
                "/second/codex",
                "/custom/bin/codex",
                "/Users/tester/.local/bin/codex",
                "/opt/homebrew/bin/codex",
                "/usr/local/bin/codex",
                CODEX_PACKAGE,
                CODEX_BUNDLE,
                CHATGPT_PACKAGE,
                CHATGPT_BUNDLE,
            ]
            .map(PathBuf::from)
        );
        assert_eq!(
            executable_candidates(None, None, Some(Path::new("/Users/tester")))[0],
            Path::new("/Users/tester/.local/bin/codex")
        );
    }

    #[cfg_attr(not(unix), ignore = "Windows has no executable bit (T1.25)")]
    #[test]
    fn executable_discovery_skips_invalid_candidates_and_preserves_custom_selection() {
        let root = std::env::temp_dir().join(format!("peer-executable-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let plain = root.join("plain");
        let executable = root.join("codex");
        std::fs::write(&plain, "fixture").unwrap();
        std::fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
        crate::platform::fixtures::make_executable(&executable);
        let candidates = vec![
            root.join("missing"),
            root.clone(),
            plain,
            executable.clone(),
        ];
        assert_eq!(select_executable(None, candidates.clone()), executable);
        let custom = root.join("custom-missing");
        assert_eq!(select_executable(Some(&custom), candidates.clone()), custom);
        assert_eq!(
            select_executable(Some(&executable), candidates.clone()),
            executable
        );
        assert_eq!(select_executable(None, vec![]), Path::new(CODEX_BUNDLE));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn executable_discovery_follows_bundle_relocation_before_homebrew() {
        let homebrew = PathBuf::from("/opt/homebrew/bin/codex");
        for (old, new) in [
            (CHATGPT_BUNDLE, CHATGPT_PACKAGE),
            (CODEX_BUNDLE, CODEX_PACKAGE),
        ] {
            assert_eq!(
                select_executable_with(
                    Some(Path::new(old)),
                    vec![homebrew.clone()],
                    |_| false,
                    |_| true,
                ),
                Path::new(new)
            );
            assert_eq!(
                select_executable_with(
                    Some(Path::new(old)),
                    vec![homebrew.clone()],
                    |_| false,
                    |path| path == homebrew,
                ),
                homebrew
            );
            assert_eq!(
                select_executable_with(
                    Some(Path::new(old)),
                    vec![homebrew.clone()],
                    |_| true,
                    |_| true,
                ),
                Path::new(old)
            );
        }
    }
}
