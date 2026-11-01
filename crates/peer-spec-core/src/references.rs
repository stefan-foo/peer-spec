//! Message file citations are inert until clicked. Destinations outside the originating repository
//! require a separate confirmation before an interface may open or reveal them.
use crate::{
    Cancellation, DocumentKind, Workbench, WorkbenchError, agent::repository::RepositoryContext,
    conversations::DiscussionOwner, files, renderer_protocol::MAXIMUM_REFERENCE_PATH_BYTES,
    spec_path::SpecPath,
};
use std::path::{Component, Path, PathBuf};

/// A checked current-file destination and how an interface may open it. A citation is a locator,
/// not proof of an agent's claim. The core never launches anything; interfaces open
/// `OpenInEditor` through an editor URL scheme, a shell-free executable or the system default
/// application (types whose default action runs code are `RevealOnly`), and only reveal
/// `RevealOnly` in the platform file manager (SPEC-008 §7.4, DR-25).
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ReferenceTarget {
    /// A text document of an opened specification, shown in the reader at the cited line.
    Specification {
        specification_id: String,
        relative_path: String,
        revision: String,
        start_utf8: u64,
        end_utf8: u64,
    },
    /// A checked file safe to open externally: a repository citation with its verified line, or
    /// an inventory document (including images and empty files) with line 1 as its opening point.
    OpenInEditor { path: String, line: u32 },
    /// An executable or launcher file; interfaces only reveal it, never open it.
    RevealOnly { path: String },
    /// A checked file outside the originating repository. Return it unopened so the interface
    /// can show the path and ask for confirmation; `reveal_only` retains the launcher policy.
    OutsideRepository {
        path: String,
        line: u32,
        reveal_only: bool,
    },
}

/// Executable, script, installer and launcher types that are reveal-only on every OS, compared
/// case-insensitively. Interfaces open `OpenInEditor` with the system default application, and the
/// default action of these types runs them on at least one OS (Windows `ShellExecute` runs
/// scripts, installers, registry and shell-command files; macOS and Linux launch bundles, desktop
/// entries and executables), so opening one would execute code. It is the single list; an
/// interface adds no list of its own.
const REVEAL_ONLY_EXTENSIONS: &[&str] = &[
    // macOS launchers and bundles.
    "command",
    "terminal",
    "app",
    "fileloc",
    "webloc",
    "workflow",
    "pkg",
    "mpkg",
    // Windows executables, installers and launchers.
    "exe",
    "com",
    "scr",
    "pif",
    "cpl",
    "msc",
    "msi",
    "msp",
    "mst",
    "lnk",
    "url",
    "appref-ms",
    "application",
    "appx",
    "msix",
    "appinstaller",
    "gadget",
    "inf",
    "reg",
    "settingcontent-ms",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "scf",
    "diagcab",
    "xll",
    "hta",
    "chm",
    "jar",
    "jnlp",
    // Windows Script Host, scriptlets and PowerShell.
    "bat",
    "cmd",
    "vbs",
    "vbe",
    "vb",
    "js",
    "jse",
    "ws",
    "wsf",
    "wsh",
    "wsc",
    "sct",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "psc1",
    // Interpreted scripts that an installed runtime may register to run.
    "py",
    "pyw",
    "pyz",
    "pl",
    "rb",
    "php",
    // Unix executables, shell scripts and launchers.
    "sh",
    "bash",
    "zsh",
    "csh",
    "ksh",
    "fish",
    "run",
    "elf",
    "desktop",
    "appimage",
];

/// Whether `path` names an executable or launcher type. Trailing dots and spaces are ignored
/// because Windows strips them when opening (`run.bat.` opens `run.bat`). Interfaces use this for
/// every file they hand to the system's default application.
pub fn is_reveal_only(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.trim_end_matches(['.', ' ']))
        .and_then(|name| Path::new(name).extension())
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            REVEAL_ONLY_EXTENSIONS
                .iter()
                .any(|launcher| extension.eq_ignore_ascii_case(launcher))
        })
}

/// Parses file:line and file#Lline citations; ranges and columns retain their first line.
pub(crate) fn parse(value: &str) -> Option<(&str, u32)> {
    let (path, location) = value.split_once("#L").or_else(|| value.split_once(':'))?;
    if path.is_empty()
        || path.len() > MAXIMUM_REFERENCE_PATH_BYTES as usize
        || path.contains([':', '#', '\\'])
        || path.chars().any(char::is_control)
        || Path::new(path).extension().is_none()
    {
        return None;
    }
    let digits = location.bytes().take_while(u8::is_ascii_digit).count();
    let line: u32 = location.get(..digits)?.parse().ok()?;
    let suffix = &location[digits..];
    if line == 0 || (!suffix.is_empty() && !valid_suffix(suffix)) {
        return None;
    }
    Some((path, line))
}

fn valid_suffix(suffix: &str) -> bool {
    let Some(rest) = suffix
        .strip_prefix(':')
        .or_else(|| suffix.strip_prefix('-'))
    else {
        return false;
    };
    let rest = rest.strip_prefix('L').unwrap_or(rest);
    !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
        && rest.parse::<u32>().is_ok_and(|value| value > 0)
}

impl Workbench {
    /// Resolves an inventory document for explicit external opening. Checks the registered root
    /// identity and inventory authority (including links and exclusions), then applies T1.26's
    /// launcher policy even for specification source. Launchers are only revealed; other files
    /// may use the system application. Text must pass the citation policy's bounded UTF-8/binary
    /// checks, but needs no cited line (empty files are valid). Images and files the reader cannot
    /// preview (PDF, Office, archives) need no text read: they are opened by their system
    /// association, never read here.
    /// The core launches nothing and changes no source or persistent state.
    pub fn resolve_document_reference(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<ReferenceTarget, WorkbenchError> {
        cancellation.check()?;
        let specification = crate::specification(&self.core.catalog(), specification_id)?;
        let identity = crate::storage::spec_identity(&*self.core.reads()?, specification_id)?;
        let root = files::open_root(Path::new(&specification.path), Some(&identity))?;
        let relative = SpecPath::parse(relative_path)?;
        if files::inventory_entry(&root, &relative, cancellation)?.is_none() {
            return Err(WorkbenchError::Unavailable(
                "The document is outside this specification inventory.".into(),
            ));
        }
        let path = files::os_path(Path::new(&specification.path), &relative);
        let path_string = files::path_string(&path)?;
        cancellation.check()?;
        let kind = files::kind(relative.as_str());
        if is_reveal_only(&path) {
            Ok(ReferenceTarget::RevealOnly { path: path_string })
        } else {
            if !matches!(kind, DocumentKind::Image | DocumentKind::Unsupported) {
                let bytes = files::read_verified_with_cancellation(
                    &root,
                    &relative,
                    files::TEXT_LIMIT,
                    cancellation,
                )?;
                text_source(&bytes, "document")?;
            }
            Ok(ReferenceTarget::OpenInEditor {
                path: path_string,
                line: 1,
            })
        }
    }

    /// The absolute path of the saved design `relative_path` of `specification_id`, for Open in
    /// browser (SPEC-024 REQ-176). Only a design (`.html`, `.htm`) that is a regular file of the
    /// specification's inventory, checked against the registered root identity without following
    /// links, is returned; any other document, a path outside the inventory, a link or a missing
    /// file is refused with a typed error. A guest's replica is a specification folder like any
    /// other, so its designs open from the replica on disk. The core launches nothing.
    pub fn resolve_design_file(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<PathBuf, WorkbenchError> {
        cancellation.check()?;
        let relative = SpecPath::parse(relative_path)?;
        if !matches!(files::kind(relative.as_str()), DocumentKind::Design) {
            return Err(WorkbenchError::InvalidInput(
                "Only a design (.html or .htm file) opens in the browser.".into(),
            ));
        }
        let specification = crate::specification(&self.core.catalog(), specification_id)?;
        let identity = crate::storage::spec_identity(&*self.core.reads()?, specification_id)?;
        let root = files::open_root(Path::new(&specification.path), Some(&identity))?;
        if files::inventory_entry(&root, &relative, cancellation)?.is_none() {
            return Err(WorkbenchError::Unavailable(
                "The design is not a file of this specification.".into(),
            ));
        }
        Ok(files::os_path(Path::new(&specification.path), &relative))
    }

    /// Resolves a clicked reference against its discussion's owner and live repository.
    /// Refuses ambiguous paths, symlinks, binary/oversize files and missing lines as typed errors.
    /// Files outside the repository resolve to `OutsideRepository` and require confirmation.
    /// Launcher types resolve without reading their content and may only be revealed.
    ///
    /// In a specification discussion a path is tried against the specification folder first, then
    /// the repository, and a bare filename may name a document of the specification. In a project
    /// discussion (SPEC-014 §4.6) a path is repository-relative only, and a file inside a
    /// registered specification of the same project resolves to that specification.
    pub fn resolve_reference(
        &self,
        owner: &DiscussionOwner,
        reference: &str,
        cancellation: &Cancellation,
    ) -> Result<ReferenceTarget, WorkbenchError> {
        cancellation.check()?;
        let (cited_path, line) = parse(reference).ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "Use a file path followed by a positive line number.".into(),
            )
        })?;
        match owner {
            DiscussionOwner::Specification { specification_id } => self
                .resolve_specification_reference(specification_id, cited_path, line, cancellation),
            DiscussionOwner::Project { project_id } => {
                self.resolve_project_reference(project_id, cited_path, line, cancellation)
            }
        }
    }

    /// [`Self::resolve_reference`] in a project discussion: the path resolves against the
    /// project's repository root only.
    fn resolve_project_reference(
        &self,
        project_id: &str,
        cited_path: &str,
        line: u32,
        cancellation: &Cancellation,
    ) -> Result<ReferenceTarget, WorkbenchError> {
        let catalog = self.core.catalog();
        let context =
            RepositoryContext::resolve_owner(&self.core, &DiscussionOwner::project(project_id))?;
        context.verify()?;
        let root = files::open_root(&context.root, None)?;
        let path = Path::new(cited_path);
        let absolute = normalize(&context.root.join(path))?;
        let Ok(relative) = absolute.strip_prefix(&context.root) else {
            return outside_repository_reference(&absolute, line, cancellation);
        };
        if relative
            .components()
            .any(|c| c.as_os_str().to_str().is_some_and(files::skipped))
        {
            return Err(WorkbenchError::InvalidInput(
                "The reference is in an excluded directory.".into(),
            ));
        }
        match files::spec_path(relative)
            .and_then(|relative| files::open_relative(&root, &relative, false))
        {
            Ok(file) if file.metadata()?.is_file() => {}
            Ok(_) => {
                return Err(WorkbenchError::InvalidInput(
                    "The reference is not a regular file.".into(),
                ));
            }
            Err(WorkbenchError::NotFound(_)) => {
                return Err(WorkbenchError::NotFound(
                    "Referenced file not found. Use its repository-relative path.".into(),
                ));
            }
            Err(error) => return Err(error),
        }
        let specifications = catalog
            .projects
            .iter()
            .filter(|project| project.id == project_id)
            .flat_map(|project| &project.specifications);
        self.resolve_target(
            specifications,
            &context,
            &root,
            &absolute,
            line,
            cancellation,
        )
    }

    /// [`Self::resolve_reference`] in a specification or block discussion.
    fn resolve_specification_reference(
        &self,
        specification_id: &str,
        cited_path: &str,
        line: u32,
        cancellation: &Cancellation,
    ) -> Result<ReferenceTarget, WorkbenchError> {
        let catalog = self.core.catalog();
        let origin = crate::specification(&catalog, specification_id)?;
        let (identity, project) = {
            let reads = self.core.reads()?;
            (
                crate::storage::spec_identity(&reads, specification_id)?,
                RepositoryContext::registered_project(&reads, specification_id)?,
            )
        };
        files::open_root(Path::new(&origin.path), Some(&identity))?;
        let context = RepositoryContext::resolve(project, Path::new(&origin.path))?;
        context.verify()?;
        let root = files::open_root(&context.root, None)?;
        let path = Path::new(cited_path);
        let mut candidates = Vec::new();
        let bases = if path.is_absolute() {
            vec![PathBuf::new()]
        } else if path.components().any(|c| c == Component::ParentDir) {
            vec![PathBuf::from(&origin.path)]
        } else {
            vec![PathBuf::from(&origin.path), context.root.clone()]
        };
        for base in bases {
            let absolute = normalize(&base.join(path))?;
            let Ok(relative) = absolute.strip_prefix(&context.root) else {
                return outside_repository_reference(&absolute, line, cancellation);
            };
            // Explicitly opened specifications retain their own inventory authority even when
            // an ancestor would be excluded from an ordinary repository scan (for example .build).
            let inventory_relative = absolute.strip_prefix(&origin.path).unwrap_or(relative);
            if inventory_relative
                .components()
                .any(|c| c.as_os_str().to_str().is_some_and(files::skipped))
            {
                return Err(WorkbenchError::InvalidInput(
                    "The reference is in an excluded directory.".into(),
                ));
            }
            match files::spec_path(relative)
                .and_then(|relative| files::open_relative(&root, &relative, false))
            {
                Ok(file) if file.metadata()?.is_file() => {
                    candidates.push(absolute);
                    // Agent cwd is the originating specification. Its exact relative path wins
                    // before interpreting the same spelling as a repository-relative path.
                    break;
                }
                Ok(_) => {
                    return Err(WorkbenchError::InvalidInput(
                        "The reference is not a regular file.".into(),
                    ));
                }
                Err(WorkbenchError::NotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        // Bare filenames in agent answers often refer to a nested document in the same specification.
        if candidates.is_empty() && path.components().count() == 1 {
            for entry in self.list_documents_with_cancellation(specification_id, cancellation)? {
                let entry = SpecPath::parse(&entry.relative_path)?;
                if path.file_name() == Some(std::ffi::OsStr::new(entry.file_name())) {
                    candidates.push(files::os_path(Path::new(&origin.path), &entry));
                }
            }
        }
        let target = match candidates.as_slice() {
            [target] => target,
            [] => return Err(WorkbenchError::NotFound(
                "Referenced file not found. Use its specification- or repository-relative path."
                    .into(),
            )),
            _ => {
                return Err(WorkbenchError::Conflict(
                    "This filename matches multiple files. Use a qualified path.".into(),
                ));
            }
        };
        let specifications = catalog
            .projects
            .iter()
            .flat_map(|p| &p.specifications)
            .chain(&catalog.standalone_specs);
        self.resolve_target(specifications, &context, &root, target, line, cancellation)
    }

    /// Reads the checked `target` file below `context.root` and classifies it: a text file inside
    /// one of `specifications` (the innermost) opens in the reader, a launcher outside them is
    /// only revealed, anything else opens externally at `line`.
    fn resolve_target<'a>(
        &self,
        specifications: impl Iterator<Item = &'a crate::SpecificationRow>,
        context: &RepositoryContext,
        root: &std::fs::File,
        target: &Path,
        line: u32,
        cancellation: &Cancellation,
    ) -> Result<ReferenceTarget, WorkbenchError> {
        let relative = files::spec_path_below(&context.root, target).map_err(|_| {
            WorkbenchError::InvalidInput("Reference escapes the repository.".into())
        })?;
        let spec = specifications
            .filter(|s| target.starts_with(&s.path))
            .max_by_key(|s| s.path.len())
            .map(|spec| {
                files::spec_path_below(Path::new(&spec.path), target)
                    .map(|relative_path| (spec, relative_path.into_string()))
                    .map_err(|_| WorkbenchError::InvalidInput("Invalid specification path.".into()))
            })
            .transpose()?
            .filter(|(_, relative_path)| files::kind(relative_path).is_text());
        // The reader shows specification text inertly, so only citations leaving it are
        // classified. A launcher is revealed without reading it: content and line are irrelevant.
        if spec.is_none() && is_reveal_only(target) {
            context.verify()?;
            return Ok(ReferenceTarget::RevealOnly {
                path: files::path_string(target)?,
            });
        }
        let bytes = files::read_verified_with_cancellation(
            root,
            &relative,
            files::TEXT_LIMIT,
            cancellation,
        )?;
        let source = text_source(&bytes, "reference")?;
        let (start, end) = line_range(source, line)?;
        context.verify()?;
        if let Some((spec, relative_path)) = spec {
            let snapshot =
                self.read_document_with_cancellation(&spec.id, &relative_path, cancellation)?;
            if snapshot.source.as_bytes() != bytes {
                return Err(WorkbenchError::Conflict(
                    "The reference changed while opening it. Click it again.".into(),
                ));
            }
            return Ok(ReferenceTarget::Specification {
                specification_id: spec.id.clone(),
                relative_path,
                revision: snapshot.revision,
                start_utf8: start,
                end_utf8: end,
            });
        }
        Ok(ReferenceTarget::OpenInEditor {
            path: files::path_string(target)?,
            line,
        })
    }
}

/// Checks an explicitly cited destination from its filesystem root without following links or
/// searching outside the repository. The result grants no launch authority; confirmation must
/// resolve the original citation again before opening it.
fn outside_repository_reference(
    target: &Path,
    line: u32,
    cancellation: &Cancellation,
) -> Result<ReferenceTarget, WorkbenchError> {
    cancellation.check()?;
    let filesystem_root = target
        .ancestors()
        .last()
        .filter(|root| root.is_absolute())
        .ok_or_else(|| {
            WorkbenchError::InvalidInput("The reference needs an absolute destination.".into())
        })?;
    let relative = files::spec_path_below(filesystem_root, target)?;
    if relative.names().any(files::skipped) {
        return Err(WorkbenchError::InvalidInput(
            "The reference is in an excluded directory.".into(),
        ));
    }
    let root = files::open_root(filesystem_root, None)?;
    let file = files::open_relative(&root, &relative, false)?;
    if !file.metadata()?.is_file() {
        return Err(WorkbenchError::InvalidInput(
            "The reference is not a regular file.".into(),
        ));
    }
    let reveal_only = is_reveal_only(target);
    if !reveal_only {
        let bytes = files::read_verified_with_cancellation(
            &root,
            &relative,
            files::TEXT_LIMIT,
            cancellation,
        )?;
        line_range(text_source(&bytes, "reference")?, line)?;
    }
    cancellation.check()?;
    Ok(ReferenceTarget::OutsideRepository {
        path: files::path_string(target)?,
        line,
        reveal_only,
    })
}

/// Decodes verified bytes as UTF-8 text without NUL, the citation policy's text check. `subject`
/// names the checked thing in the refusal ("document", "reference").
fn text_source<'a>(bytes: &'a [u8], subject: &str) -> Result<&'a str, WorkbenchError> {
    let source = std::str::from_utf8(bytes).map_err(|_| {
        WorkbenchError::InvalidEncoding(format!("The {subject} is not UTF-8 text."))
    })?;
    if source.contains('\0') {
        return Err(WorkbenchError::InvalidEncoding(format!(
            "The {subject} is binary content."
        )));
    }
    Ok(source)
}

fn normalize(path: &Path) -> Result<PathBuf, WorkbenchError> {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    return Err(WorkbenchError::InvalidInput(
                        "Reference escapes its root.".into(),
                    ));
                }
            }
            other => result.push(other.as_os_str()),
        }
    }
    Ok(result)
}

fn line_range(source: &str, line: u32) -> Result<(u64, u64), WorkbenchError> {
    let mut start = 0;
    for (index, text) in source.split_inclusive('\n').enumerate() {
        if index as u64 + 1 == u64::from(line) {
            return Ok((start, start + text.len() as u64));
        }
        start += text.len() as u64;
    }
    Err(WorkbenchError::NotFound(format!(
        "Line {line} is not present in the current file."
    )))
}
