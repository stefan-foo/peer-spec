use super::data_directory_argument;
use peer_spec_core::WorkbenchError;
use std::ffi::OsString;

fn arguments(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

fn absolute_directory() -> String {
    std::env::temp_dir()
        .join("peer-spec-launch")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn absent_option_leaves_the_choice_to_the_core() {
    assert_eq!(data_directory_argument(arguments(&[])).unwrap(), None);
}

#[test]
fn unknown_arguments_are_refused() {
    let directory = absolute_directory();
    for refused in [
        arguments(&["--data-dir", &directory]),
        arguments(&["--other"]),
        arguments(&["--data-directory", &directory, "extra"]),
    ] {
        assert!(
            matches!(
                data_directory_argument(refused.clone()),
                Err(WorkbenchError::InvalidInput(_))
            ),
            "{refused:?} was accepted"
        );
    }
}

#[cfg(windows)]
#[test]
fn non_unicode_paths_are_refused() {
    use std::os::windows::ffi::OsStringExt;
    let lone_surrogate = OsString::from_wide(&[u16::from(b'C'), u16::from(b':'), 0xD800]);
    assert!(matches!(
        data_directory_argument([OsString::from("--data-directory"), lone_surrogate]),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

#[test]
fn absolute_data_directory_is_accepted() {
    let directory = absolute_directory();
    assert_eq!(
        data_directory_argument(arguments(&["--data-directory", &directory])).unwrap(),
        Some(directory)
    );
}

#[test]
fn missing_relative_or_repeated_values_are_refused() {
    let directory = absolute_directory();
    for refused in [
        arguments(&["--data-directory"]),
        arguments(&["--data-directory", ""]),
        arguments(&["--data-directory", "relative/data"]),
        arguments(&[
            "--data-directory",
            &directory,
            "--data-directory",
            &directory,
        ]),
    ] {
        assert!(
            matches!(
                data_directory_argument(refused.clone()),
                Err(WorkbenchError::InvalidInput(_))
            ),
            "{refused:?} was accepted"
        );
    }
}
