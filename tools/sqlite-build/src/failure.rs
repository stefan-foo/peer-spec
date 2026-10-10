//! The tool's single error type. Every failure exits with status 2, like the macOS scripts.

use std::fmt;
use std::path::{Path, PathBuf};

/// Why the tool stopped.
#[derive(Debug)]
pub enum Failure {
    /// The command line was invalid; the message is followed by the usage text.
    Usage(String),
    /// An input or output did not match its reviewed record.
    Refused(String),
    /// A compiler, archiver or developer environment was missing or failed.
    Toolchain(String),
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
}

impl Failure {
    pub fn io(path: &Path, error: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            error,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => write!(f, "{message}\n\n{}", crate::USAGE),
            Self::Refused(message) => write!(f, "refused: {message}"),
            Self::Toolchain(message) => write!(f, "toolchain: {message}"),
            Self::Io { path, error } => write!(f, "{}: {error}", path.display()),
        }
    }
}
