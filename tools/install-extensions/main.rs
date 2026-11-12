//! Installs explicitly approved extension packages into an existing Peer Spec workbench.
//!
//! This binary owns argument validation and orchestration only; package validation, registry
//! persistence, and directory locking remain in the core's [`Workbench`] APIs.
use peer_spec_core::{InstalledPlugin, Workbench};
use std::error::Error;
use std::io;
use std::path::{Path, PathBuf};

const HELP: &str = "Peer Spec extension installer\n\
\n\
Usage: peer-spec-install-extensions --data-directory <absolute-existing-directory> \\\n  --package <absolute-zip> <trusted-lowercase-sha256> [--package <absolute-zip> <sha256> ...]\n\
\n\
Install only packages you have explicitly trusted and approved. The supplied SHA-256 must come\n\
from a trusted source; it is checked before installation and is not computed and accepted on your\n\
behalf. Replaces an installed package with the same ID. New packages follow normal enabled\n\
behavior, while a disabled preference is preserved. All packages are preflighted before any\n\
install starts, but multiple installs are not one transaction. Opening the workbench can run normal\n\
startup maintenance and recovery. Back up the data directory before use. Results are JSON.\n";

/// One caller-approved package path paired with its independently supplied digest.
#[derive(Debug)]
struct PackageArgument {
    path: PathBuf,
    checksum: String,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn absolute_path(value: &str, name: &str) -> Result<PathBuf, io::Error> {
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(invalid(format!("{name} must be an absolute path")));
    }
    Ok(path)
}

fn parse_args(
    args: impl IntoIterator<Item = String>,
) -> Result<Option<(PathBuf, Vec<PackageArgument>)>, io::Error> {
    let mut args = args.into_iter();
    let mut directory = None;
    let mut packages = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--data-directory" => {
                if directory.is_some() {
                    return Err(invalid("--data-directory may be specified only once"));
                }
                let value = args
                    .next()
                    .ok_or_else(|| invalid("missing value for --data-directory"))?;
                directory = Some(absolute_path(&value, "--data-directory")?);
            }
            "--package" => {
                let path = args
                    .next()
                    .ok_or_else(|| invalid("--package requires a zip path and SHA-256"))?;
                let checksum = args
                    .next()
                    .ok_or_else(|| invalid("--package requires a zip path and SHA-256"))?;
                let path = absolute_path(&path, "package path")?;
                if checksum.len() != 64
                    || !checksum
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                {
                    return Err(invalid(
                        "package SHA-256 must be 64 lowercase hexadecimal characters",
                    ));
                }
                packages.push(PackageArgument { path, checksum });
            }
            _ => return Err(invalid(format!("unknown argument: {arg}\n\n{HELP}"))),
        }
    }
    let directory = directory.ok_or_else(|| invalid("--data-directory is required"))?;
    if packages.is_empty() {
        return Err(invalid("at least one --package is required"));
    }
    if !directory.is_dir() {
        return Err(invalid("--data-directory must be an existing directory"));
    }
    if !directory.join("workbench.sqlite").is_file() {
        return Err(invalid("data directory does not contain workbench.sqlite"));
    }
    for package in &packages {
        if !package.path.is_file() {
            return Err(invalid(format!(
                "package does not exist or is not a file: {}",
                package.path.display()
            )));
        }
        if package.path.to_str().is_none() {
            return Err(invalid("package path is not valid Unicode"));
        }
    }
    Ok(Some((directory, packages)))
}

fn install(
    directory: &Path,
    packages: &[PackageArgument],
) -> Result<Vec<InstalledPlugin>, Box<dyn Error>> {
    let directory = directory
        .to_str()
        .ok_or_else(|| invalid("data directory path is not valid Unicode"))?;
    let workbench = Workbench::open(Some(directory), "Peer Spec extension installer")?;

    // Inspect every package and verify each caller-supplied checksum before the first write.
    for package in packages {
        let preview = workbench.inspect_plugin_package(
            package
                .path
                .to_str()
                .ok_or_else(|| invalid("package path is not valid Unicode"))?,
        )?;
        if preview.checksum != package.checksum {
            return Err(invalid(format!("SHA-256 mismatch for {}", package.path.display())).into());
        }
    }

    packages
        .iter()
        .map(|package| {
            workbench
                .install_plugin(
                    package
                        .path
                        .to_str()
                        .ok_or_else(|| invalid("package path is not valid Unicode"))?,
                    &package.checksum,
                )
                .map_err(Into::into)
        })
        .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments = std::env::args_os()
        .skip(1)
        .map(|argument| {
            argument
                .into_string()
                .map_err(|_| invalid("arguments must be valid Unicode"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let Some((directory, packages)) = parse_args(arguments)? else {
        print!("{HELP}");
        return Ok(());
    };
    let installed = install(&directory, &packages)?;
    println!("{}", serde_json::to_string(&installed)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("peer-spec-installer-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn data(&self) -> PathBuf {
            let path = self.root.join("data");
            let workbench = Workbench::new(path.to_str().unwrap()).unwrap();
            drop(workbench);
            path
        }

        fn package(&self, id: &str, version: &str) -> PackageArgument {
            let path = self.root.join(format!("{id}-{version}.zip"));
            let manifest = format!(
                "schema_version = 1\nid = \"{id}\"\nname = \"Test\"\nversion = \"{version}\"\npublisher = \"Tests\"\nkind = \"view\"\n\n[[contributes.viewers]]\nsuffix = \".test.json\"\nentry = \"viewer.html\"\n"
            );
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let options = SimpleFileOptions::default();
            writer.start_file("plugin.toml", options).unwrap();
            writer.write_all(manifest.as_bytes()).unwrap();
            writer.start_file("viewer.html", options).unwrap();
            writer.write_all(b"<!doctype html><p>viewer</p>").unwrap();
            let bytes = writer.finish().unwrap().into_inner();
            std::fs::write(&path, &bytes).unwrap();
            let checksum = Sha256::digest(&bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            PackageArgument { path, checksum }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.root).unwrap();
        }
    }

    fn args(directory: &Path, packages: &[PackageArgument]) -> Vec<String> {
        let mut values = vec![
            "--data-directory".into(),
            directory.to_string_lossy().into_owned(),
        ];
        for package in packages {
            values.extend([
                "--package".into(),
                package.path.to_string_lossy().into_owned(),
                package.checksum.clone(),
            ]);
        }
        values
    }

    #[test]
    fn invalid_or_relative_data_directory_is_not_created() {
        let fixture = Fixture::new();
        let absent = fixture.root.join("absent");
        assert!(parse_args(args(&absent, &[fixture.package("alpha", "1.0.0")])).is_err());
        assert!(!absent.exists());
        let without_database = fixture.root.join("without-database");
        std::fs::create_dir(&without_database).unwrap();
        assert!(
            parse_args(args(
                &without_database,
                &[fixture.package("gamma", "1.0.0")]
            ))
            .is_err()
        );
        assert!(!without_database.join("workbench.sqlite").exists());
        let relative = PathBuf::from("relative-data");
        assert!(parse_args(args(&relative, &[fixture.package("beta", "1.0.0")])).is_err());
    }

    #[test]
    fn checksum_mismatch_leaves_registry_unchanged() {
        let fixture = Fixture::new();
        let data = fixture.data();
        let mut package = fixture.package("alpha", "1.0.0");
        package.checksum = "0".repeat(64);
        let error = install(&data, &[package]).unwrap_err();
        assert!(error.to_string().contains("SHA-256 mismatch"), "{error}");
        let workbench = Workbench::new(data.to_str().unwrap()).unwrap();
        assert!(workbench.plugins().unwrap().is_empty());
    }

    #[test]
    fn invalid_later_package_prevents_earlier_install() {
        let fixture = Fixture::new();
        let data = fixture.data();
        let first = fixture.package("alpha", "1.0.0");
        let mut later = fixture.package("beta", "1.0.0");
        later.checksum = "f".repeat(64);
        let error = install(&data, &[first, later]).unwrap_err();
        assert!(error.to_string().contains("SHA-256 mismatch"), "{error}");
        let workbench = Workbench::new(data.to_str().unwrap()).unwrap();
        assert!(workbench.plugins().unwrap().is_empty());
    }

    #[test]
    fn busy_directory_refuses_install_without_plugin_writes() {
        let fixture = Fixture::new();
        let data = fixture.data();
        let holder = Workbench::new(data.to_str().unwrap()).unwrap();
        let package = fixture.package("alpha", "1.0.0");
        let error = install(&data, &[package]).unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<peer_spec_core::domain::WorkbenchError>(),
                Some(peer_spec_core::domain::WorkbenchError::StoreRefused(
                    peer_spec_core::domain::StoreRefusal::InUse { .. }
                ))
            ),
            "{error}"
        );
        assert!(holder.plugins().unwrap().is_empty());
    }

    #[test]
    fn replacement_preserves_disabled_preference() {
        let fixture = Fixture::new();
        let data = fixture.data();
        let workbench = Workbench::new(data.to_str().unwrap()).unwrap();
        let first = fixture.package("alpha", "1.0.0");
        workbench
            .install_plugin(first.path.to_str().unwrap(), &first.checksum)
            .unwrap();
        workbench.set_plugin_enabled("alpha", false).unwrap();
        drop(workbench);
        let second = fixture.package("alpha", "2.0.0");
        let installed = install(&data, &[second]).unwrap();
        assert_eq!(installed[0].version, "2.0.0");
        assert!(!installed[0].enabled);
    }
}
