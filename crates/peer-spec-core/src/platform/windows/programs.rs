//! Codex search locations and native-program checks for Windows (SPEC-008 design §5.5, T0.7 P8).
//!
//! Proven layouts only (`evidence/proof-p8-windows.md`): the Codex desktop app's MSIX package
//! (`OpenAI.Codex`, `app\resources\codex.exe`, newest installation first) and the npm global
//! package under `%APPDATA%\npm` or `NPM_CONFIG_PREFIX`. The npm `codex`, `codex.cmd` and
//! `codex.ps1` launchers are never run or read: only names ending in `.exe` are programs.
use crate::platform::{CodexLocations, CodexRelocation, ProgramRefusal};
use std::ffi::OsString;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows_sys::Win32::Storage::Packaging::Appx::{
    GetPackagePathByFullName, GetPackagesByPackageFamily,
};

/// The Codex desktop app's package family (name `OpenAI.Codex`, publisher ID `2p2nqsd0c76g0`).
const CODEX_PACKAGE_FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";
/// The package name that starts each version-stamped install directory of that family.
const CODEX_PACKAGE_DIRECTORY_PREFIX: &str = "OpenAI.Codex_";
/// The executable inside a Codex desktop app package.
const CODEX_PACKAGE_EXECUTABLE: &str = r"app\resources\codex.exe";

/// The target triple naming the native binary's directory in the Codex npm package.
#[cfg(target_arch = "x86_64")]
pub(crate) const NATIVE_TARGET_TRIPLE: &str = "x86_64-pc-windows-msvc";
#[cfg(target_arch = "aarch64")]
pub(crate) const NATIVE_TARGET_TRIPLE: &str = "aarch64-pc-windows-msvc";

/// The PE machine type of this target (`IMAGE_FILE_MACHINE_*`).
#[cfg(target_arch = "x86_64")]
const NATIVE_MACHINE: u16 = 0x8664;
#[cfg(target_arch = "aarch64")]
const NATIVE_MACHINE: u16 = 0xAA64;

/// Where Codex is searched besides the saved path, `CODEX_INSTALL_DIR` and `PATH`: the desktop
/// app's packages newest first, then the npm global prefixes. Windows has no fixed
/// package-manager executable for Codex. Fails only when the package list cannot be read.
pub(crate) fn codex_locations() -> io::Result<CodexLocations> {
    let official = codex_packages()?
        .into_iter()
        .map(|directory| directory.join(CODEX_PACKAGE_EXECUTABLE))
        .collect();
    let npm_module_roots = [
        std::env::var_os("NPM_CONFIG_PREFIX").map(PathBuf::from),
        std::env::var_os("APPDATA").map(|folder| PathBuf::from(folder).join("npm")),
    ]
    .into_iter()
    .flatten()
    .filter(|prefix| prefix.is_absolute())
    .map(|prefix| prefix.join("node_modules"))
    .collect();
    Ok(CodexLocations {
        official,
        packages: Vec::new(),
        npm_module_roots,
    })
}

/// Windows has no single path where an absent Codex is expected: the desktop app's install
/// directory is version-stamped.
pub(crate) fn codex_fallback() -> Option<PathBuf> {
    None
}

/// A saved path inside a Codex desktop app package directory (`...\WindowsApps\OpenAI.Codex_<version>_<arch>__<publisher>\`)
/// is re-resolved once that version is gone, because every app update installs a new directory.
pub(crate) fn codex_relocation(saved: &Path) -> Option<CodexRelocation> {
    let mut components = saved.components().peekable();
    while let Some(component) = components.next() {
        if let Component::Normal(name) = component
            && name.eq_ignore_ascii_case("WindowsApps")
            && let Some(Component::Normal(package)) = components.peek()
            && package.to_str().is_some_and(|package| {
                starts_with_ignore_case(package, CODEX_PACKAGE_DIRECTORY_PREFIX)
            })
        {
            return Some(CodexRelocation::Reresolve);
        }
    }
    None
}

/// Why Windows would not start the regular file at `path` directly as a native program for this
/// target: a name not ending in `.exe` (checked without opening the file, so a `.cmd`, `.bat` or
/// `.ps1` launcher is never read), or contents that are not a PE image for this machine type.
pub(crate) fn native_program_refusal(path: &Path) -> io::Result<Option<ProgramRefusal>> {
    let is_exe = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    if !is_exe {
        return Ok(Some(ProgramRefusal::NotExecutable));
    }
    let mut file = std::fs::File::open(path)?;
    let mut dos_header = [0_u8; 0x40];
    if read_exact_or_short(&mut file, &mut dos_header)? || &dos_header[..2] != b"MZ" {
        return Ok(Some(ProgramRefusal::ForeignFormat));
    }
    let pe_offset = u32::from_le_bytes([
        dos_header[0x3C],
        dos_header[0x3D],
        dos_header[0x3E],
        dos_header[0x3F],
    ]);
    file.seek(SeekFrom::Start(u64::from(pe_offset)))?;
    let mut signature = [0_u8; 6];
    if read_exact_or_short(&mut file, &mut signature)? || &signature[..4] != b"PE\0\0" {
        return Ok(Some(ProgramRefusal::ForeignFormat));
    }
    let machine = u16::from_le_bytes([signature[4], signature[5]]);
    Ok((machine != NATIVE_MACHINE).then_some(ProgramRefusal::ForeignFormat))
}

/// Fills `buffer`; `true` when the file ended first.
fn read_exact_or_short(file: &mut std::fs::File, buffer: &mut [u8]) -> io::Result<bool> {
    match file.read_exact(buffer) {
        Ok(()) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(true),
        Err(error) => Err(error),
    }
}

/// The install directories of the current user's Codex desktop app packages, newest version
/// first. Each architecture's package is listed; the caller checks the executable's machine type.
fn codex_packages() -> io::Result<Vec<PathBuf>> {
    let mut full_names = package_full_names(CODEX_PACKAGE_FAMILY)?;
    sort_newest_first(&mut full_names);
    full_names
        .iter()
        .map(|full_name| package_path(full_name))
        .collect()
}

/// The full names (`<name>_<version>_<arch>_<resource>_<publisher>`) of the family's packages
/// installed for the current user.
fn package_full_names(family: &str) -> io::Result<Vec<String>> {
    let family = wide(family);
    let mut count = 0_u32;
    let mut length = 0_u32;
    // SAFETY: the family name is NUL-terminated; null output buffers with zero sizes ask only
    // for the required counts, which are written to the two live locals.
    let status = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            std::ptr::null_mut(),
            &mut length,
            std::ptr::null_mut(),
        )
    };
    if status == ERROR_SUCCESS && count == 0 {
        return Ok(Vec::new());
    }
    if status != ERROR_INSUFFICIENT_BUFFER {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let mut names = vec![std::ptr::null_mut::<u16>(); count as usize];
    let mut buffer = vec![0_u16; length as usize];
    // SAFETY: `names` holds `count` pointers and `buffer` holds `length` UTF-16 units, the sizes
    // the first call reported; both outlive the call.
    let status = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            names.as_mut_ptr(),
            &mut length,
            buffer.as_mut_ptr(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let start = buffer.as_ptr() as usize;
    names
        .iter()
        .take(count as usize)
        .map(|name| {
            // Each pointer points into `buffer`; the offset is checked instead of trusting it.
            let offset = (*name as usize).wrapping_sub(start) / 2;
            let text = buffer
                .get(offset..)
                .ok_or_else(|| io::Error::other("A package name points outside its buffer."))?;
            let end = text
                .iter()
                .position(|unit| *unit == 0)
                .ok_or_else(|| io::Error::other("A package name is not terminated."))?;
            String::from_utf16(&text[..end])
                .map_err(|_| io::Error::other("A package name is not valid UTF-16."))
        })
        .collect()
}

/// The install directory of the package `full_name`.
fn package_path(full_name: &str) -> io::Result<PathBuf> {
    let full_name = wide(full_name);
    let mut length = 0_u32;
    // SAFETY: the name is NUL-terminated; a null path buffer of length zero asks for the size.
    let status =
        unsafe { GetPackagePathByFullName(full_name.as_ptr(), &mut length, std::ptr::null_mut()) };
    if status != ERROR_INSUFFICIENT_BUFFER {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let mut path = vec![0_u16; length as usize];
    // SAFETY: `path` holds the `length` UTF-16 units the first call asked for.
    let status =
        unsafe { GetPackagePathByFullName(full_name.as_ptr(), &mut length, path.as_mut_ptr()) };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let end = path
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(path.len());
    Ok(PathBuf::from(OsString::from_wide(&path[..end])))
}

/// Orders package full names by version, newest first; names without a version sort last.
fn sort_newest_first(full_names: &mut [String]) {
    full_names.sort_by_key(|full_name| std::cmp::Reverse(package_version(full_name)));
}

/// The four-part version in a package full name.
fn package_version(full_name: &str) -> Option<[u16; 4]> {
    let version = full_name.split('_').nth(1)?;
    let mut parts = version.split('.').map(|part| part.parse::<u16>());
    let mut result = [0_u16; 4];
    for slot in &mut result {
        *slot = parts.next()?.ok()?;
    }
    parts.next().is_none().then_some(result)
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_versions_sort_newest_first() {
        let mut names = [
            "OpenAI.Codex_26.930.3930.0_x64__2p2nqsd0c76g0".to_owned(),
            "OpenAI.Codex_26.1001.2.0_x64__2p2nqsd0c76g0".to_owned(),
            "OpenAI.Codex_bad_x64__2p2nqsd0c76g0".to_owned(),
        ];
        sort_newest_first(&mut names);
        assert_eq!(
            names
                .iter()
                .map(|name| package_version(name))
                .collect::<Vec<_>>(),
            [Some([26, 1001, 2, 0]), Some([26, 930, 3930, 0]), None]
        );
    }

    #[test]
    fn package_enumeration_lists_only_codex_package_executables() {
        // The host may or may not have the Codex desktop app; every listed path is its layout.
        for path in codex_locations().unwrap().official {
            assert!(
                path.ends_with(CODEX_PACKAGE_EXECUTABLE),
                "{}",
                path.display()
            );
            assert_eq!(codex_relocation(&path), Some(CodexRelocation::Reresolve));
        }
    }

    #[test]
    fn only_package_directories_are_re_resolved() {
        assert_eq!(
            codex_relocation(Path::new(
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.930.3930.0_x64__2p2nqsd0c76g0\app\resources\codex.exe"
            )),
            Some(CodexRelocation::Reresolve)
        );
        assert_eq!(
            codex_relocation(Path::new(r"C:\Tools\Codex\codex.exe")),
            None
        );
        assert_eq!(
            codex_relocation(Path::new(
                r"C:\Program Files\WindowsApps\Other.App_1.0.0.0_x64__x\codex.exe"
            )),
            None
        );
    }

    #[test]
    fn only_native_exe_images_are_programs() {
        let directory =
            std::env::temp_dir().join(format!("peer-programs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let native = directory.join("codex.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &native).unwrap();
        assert_eq!(native_program_refusal(&native).unwrap(), None);
        // The launcher does not exist: a refusal instead of an error shows it is never opened.
        let launcher = directory.join("codex.cmd");
        assert_eq!(
            native_program_refusal(&launcher).unwrap(),
            Some(ProgramRefusal::NotExecutable)
        );
        let script = directory.join("script.exe");
        std::fs::write(&script, "@echo off\r\n").unwrap();
        let alias = directory.join("alias.exe");
        std::fs::write(&alias, "").unwrap();
        let mut foreign = std::fs::read(&native).unwrap();
        let offset = u32::from_le_bytes(foreign[0x3C..0x40].try_into().unwrap()) as usize;
        foreign[offset + 4..offset + 6].copy_from_slice(&0x014C_u16.to_le_bytes());
        let other_machine = directory.join("other.exe");
        std::fs::write(&other_machine, foreign).unwrap();
        for path in [script, alias, other_machine] {
            assert_eq!(
                native_program_refusal(&path).unwrap(),
                Some(ProgramRefusal::ForeignFormat),
                "{}",
                path.display()
            );
        }
        std::fs::remove_dir_all(directory).unwrap();
    }
}
