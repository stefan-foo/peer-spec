//! Command-line launch options, matching the native app's `WorkbenchLaunchConfiguration`.

use std::ffi::OsString;

use peer_spec_core::WorkbenchError;

const DATA_DIRECTORY_OPTION: &str = "--data-directory";

/// The explicit data directory passed with `--data-directory <absolute path>`, or `None` when the
/// option is absent, in which case the core resolves `PEERSPEC_HOME` or its default. The host never
/// computes a default itself.
///
/// The option may appear once and needs a non-empty, absolute, UTF-8 path. Any other argument is
/// refused with [`WorkbenchError::InvalidInput`] rather than ignored, so a misspelled option cannot
/// silently open the default data directory. CEF's helper processes never reach this: the entry
/// point in `main.rs` runs them before the application starts.
pub(crate) fn data_directory_argument(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<Option<String>, WorkbenchError> {
    let mut arguments = arguments.into_iter();
    let mut data_directory = None;
    while let Some(argument) = arguments.next() {
        if argument != DATA_DIRECTORY_OPTION {
            return Err(WorkbenchError::InvalidInput(format!(
                "Unknown option {}. Peer Spec accepts only {DATA_DIRECTORY_OPTION} <absolute path>.",
                argument.to_string_lossy()
            )));
        }
        if data_directory.is_some() {
            return Err(WorkbenchError::InvalidInput(
                "Use --data-directory only once.".into(),
            ));
        }
        let value = arguments
            .next()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                WorkbenchError::InvalidInput("--data-directory requires an absolute path.".into())
            })?;
        let value = value.into_string().map_err(|_| {
            WorkbenchError::InvalidInput("--data-directory must be valid Unicode.".into())
        })?;
        if !std::path::Path::new(&value).is_absolute() {
            return Err(WorkbenchError::InvalidInput(
                "--data-directory must be an absolute path.".into(),
            ));
        }
        data_directory = Some(value);
    }
    Ok(data_directory)
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
