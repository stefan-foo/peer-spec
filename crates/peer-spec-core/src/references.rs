//! Message file citations are inert until clicked. Resolution stays inside the originating repository.
use crate::{
    Cancellation, DocumentKind, Workbench, WorkbenchError, agent::repository::RepositoryContext,
    files, renderer_protocol::MAXIMUM_REFERENCE_PATH_BYTES, spec_path::SpecPath,
};
use std::path::{Component, Path, PathBuf};

/// A checked current-file destination. A citation is a locator, not proof of an agent's claim.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub enum ReferenceTarget {
    Specification {
        specification_id: String,
        relative_path: String,
        revision: String,
        start_utf8: u64,
        end_utf8: u64,
    },
    External {
        path: String,
        line: u32,
    },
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
    /// Resolves a clicked reference against its discussion's specification and live repository.
    /// Refuses ambiguous paths, escapes, symlinks, binary/oversize files and missing lines.
    pub fn resolve_reference(
        &self,
        specification_id: &str,
        reference: &str,
        cancellation: &Cancellation,
    ) -> Result<ReferenceTarget, WorkbenchError> {
        cancellation.check()?;
        let (cited_path, line) = parse(reference).ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "Use a file path followed by a positive line number.".into(),
            )
        })?;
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
            let relative = absolute.strip_prefix(&context.root).map_err(|_| {
                WorkbenchError::InvalidInput(
                    "The reference is outside the originating repository.".into(),
                )
            })?;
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
        let relative = files::spec_path_below(&context.root, target).map_err(|_| {
            WorkbenchError::InvalidInput("Reference escapes the repository.".into())
        })?;
        let bytes = files::read_verified_with_cancellation(
            &root,
            &relative,
            files::TEXT_LIMIT,
            cancellation,
        )?;
        let source = std::str::from_utf8(&bytes).map_err(|_| {
            WorkbenchError::InvalidEncoding("The reference is not UTF-8 text.".into())
        })?;
        if source.contains('\0') {
            return Err(WorkbenchError::InvalidEncoding(
                "The reference is binary content.".into(),
            ));
        }
        let (start, end) = line_range(source, line)?;
        context.verify()?;
        let spec = catalog
            .projects
            .iter()
            .flat_map(|p| &p.specifications)
            .chain(&catalog.standalone_specs)
            .filter(|s| target.starts_with(&s.path))
            .max_by_key(|s| s.path.len());
        if let Some(spec) = spec {
            let relative_path = files::spec_path_below(Path::new(&spec.path), target)
                .map_err(|_| WorkbenchError::InvalidInput("Invalid specification path.".into()))?
                .into_string();
            if matches!(
                files::kind(&relative_path),
                DocumentKind::Markdown | DocumentKind::SourceText
            ) {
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
        }
        Ok(ReferenceTarget::External {
            path: files::path_string(target)?,
            line,
        })
    }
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
