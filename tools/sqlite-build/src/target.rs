//! Supported Rust target triples and what each one needs from the SQLite build.

use crate::failure::Failure;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

impl Arch {
    pub fn host() -> Result<Self, Failure> {
        match std::env::consts::ARCH {
            "x86_64" => Ok(Self::X86_64),
            "aarch64" => Ok(Self::Aarch64),
            other => Err(Failure::Usage(format!(
                "unsupported host architecture {other}"
            ))),
        }
    }
}

/// A supported target; the variant selects the toolchain (MSVC, GCC or clang).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    WindowsMsvc(Arch),
    LinuxGnu(Arch),
    AppleDarwin(Arch),
}

impl Target {
    pub fn parse(triple: &str) -> Result<Self, Failure> {
        match triple {
            "x86_64-pc-windows-msvc" => Ok(Self::WindowsMsvc(Arch::X86_64)),
            "aarch64-pc-windows-msvc" => Ok(Self::WindowsMsvc(Arch::Aarch64)),
            "x86_64-unknown-linux-gnu" => Ok(Self::LinuxGnu(Arch::X86_64)),
            "aarch64-unknown-linux-gnu" => Ok(Self::LinuxGnu(Arch::Aarch64)),
            "x86_64-apple-darwin" => Ok(Self::AppleDarwin(Arch::X86_64)),
            "aarch64-apple-darwin" => Ok(Self::AppleDarwin(Arch::Aarch64)),
            other => Err(Failure::Usage(format!("unsupported target {other}"))),
        }
    }

    pub fn host() -> Result<Self, Failure> {
        let arch = Arch::host()?;
        match std::env::consts::OS {
            "windows" => Ok(Self::WindowsMsvc(arch)),
            "linux" => Ok(Self::LinuxGnu(arch)),
            "macos" => Ok(Self::AppleDarwin(arch)),
            other => Err(Failure::Usage(format!("unsupported host OS {other}"))),
        }
    }

    pub fn triple(self) -> &'static str {
        match self {
            Self::WindowsMsvc(Arch::X86_64) => "x86_64-pc-windows-msvc",
            Self::WindowsMsvc(Arch::Aarch64) => "aarch64-pc-windows-msvc",
            Self::LinuxGnu(Arch::X86_64) => "x86_64-unknown-linux-gnu",
            Self::LinuxGnu(Arch::Aarch64) => "aarch64-unknown-linux-gnu",
            Self::AppleDarwin(Arch::X86_64) => "x86_64-apple-darwin",
            Self::AppleDarwin(Arch::Aarch64) => "aarch64-apple-darwin",
        }
    }

    /// The file name `libsqlite3-sys` links for `sqlite3` on this target.
    pub fn archive_name(self) -> &'static str {
        match self {
            Self::WindowsMsvc(_) => "sqlite3.lib",
            Self::LinuxGnu(_) | Self::AppleDarwin(_) => "libsqlite3.a",
        }
    }
}
