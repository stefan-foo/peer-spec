//! Command-line launch options, matching the native app's `WorkbenchLaunchConfiguration`.

use peer_spec_core::WorkbenchError;

const DATA_DIRECTORY_OPTION: &str = "--data-directory";

/// The explicit data directory passed with `--data-directory <absolute path>`, or `None` when the
/// option is absent, in which case the core resolves `PEERSPEC_HOME` or its default. The host never
/// computes a default itself.
///
/// The option may appear once and needs a non-empty absolute path; anything else is refused with
/// [`WorkbenchError::InvalidInput`] rather than ignored.
pub(crate) fn data_directory_argument(
    arguments: impl IntoIterator<Item = String>,
) -> Result<Option<String>, WorkbenchError> {
    let mut arguments = arguments.into_iter();
    let mut data_directory = None;
    while let Some(argument) = arguments.next() {
        if argument != DATA_DIRECTORY_OPTION {
            continue;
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
