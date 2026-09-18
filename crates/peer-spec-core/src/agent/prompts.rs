//! Personal steering templates are file-backed; runtime permissions remain provider-owned settings.
use crate::{Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const FILE_NAME: &str = "prompts.json";
const TEMPLATE_LIMIT: usize = 64 * 1024;
// JSON can escape every template byte with six bytes, plus its enclosing structure.
const FILE_LIMIT: u64 = (TEMPLATE_LIMIT * 18 + 4096) as u64;

/// Personal wording for explicit comment actions. Each template contains exactly one comment token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentPromptTemplates {
    pub ask: String,
    pub request_edit: String,
    pub steer: String,
}

impl Default for AgentPromptTemplates {
    fn default() -> Self {
        Self {
            ask: "Answer the following comment.\n\n{{comment}}".into(),
            request_edit:
                "Suggest specification changes for review based on this comment.\n\n{{comment}}"
                    .into(),
            steer: "{{comment}}".into(),
        }
    }
}

/// Current templates, reset values and their authoritative configuration location for settings UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPromptSettings {
    pub templates: AgentPromptTemplates,
    pub defaults: AgentPromptTemplates,
    pub file_path: String,
}

/// Versioned on-disk contract; unsupported versions and malformed content never select defaults.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PromptFile {
    version: u32,
    templates: AgentPromptTemplates,
}

impl Workbench {
    /// Loads personal templates. Only an absent file selects built-in defaults.
    pub fn agent_prompt_settings(&self) -> Result<AgentPromptSettings, WorkbenchError> {
        let state = self.state()?;
        let directory = &state.store.directory;
        Ok(AgentPromptSettings {
            templates: load(directory)?,
            defaults: AgentPromptTemplates::default(),
            file_path: directory.join(FILE_NAME).to_string_lossy().into_owned(),
        })
    }

    /// Validates all templates before atomically replacing the configuration under storage ownership.
    pub fn save_agent_prompt_templates(
        &self,
        templates: AgentPromptTemplates,
    ) -> Result<(), WorkbenchError> {
        validate_templates(&templates)?;
        let body = serde_json::to_vec_pretty(&PromptFile {
            version: 1,
            templates,
        })?;
        let state = self.state()?;
        let directory = &state.store.directory;
        let staged = directory.join(format!(".prompts-{}.json", uuid::Uuid::new_v4()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged)?;
        let result = (|| {
            file.write_all(&body)?;
            file.sync_all()?;
            std::fs::rename(&staged, directory.join(FILE_NAME))?;
            File::open(directory)?.sync_all()?;
            Ok::<(), WorkbenchError>(())
        })();
        if result.is_err() && staged.exists() {
            std::fs::remove_file(&staged)?;
        }
        result
    }

    /// Validates and previews with example paths `/example/project` and
    /// `/example/project/.specs/example`; no project or provider state is read or changed.
    pub fn preview_agent_prompt(
        &self,
        template: String,
        comment: String,
    ) -> Result<String, WorkbenchError> {
        render(
            &template,
            &comment,
            "/example/project",
            "/example/project/.specs/example",
        )
    }
}

pub(super) fn load(directory: &Path) -> Result<AgentPromptTemplates, WorkbenchError> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(directory.join(FILE_NAME))
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(AgentPromptTemplates::default());
        }
        Err(error) => return Err(error.into()),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(WorkbenchError::InvalidInput(
            "prompts.json must be a regular file.".into(),
        ));
    }
    if metadata.len() > FILE_LIMIT {
        return Err(WorkbenchError::Limit(
            "prompts.json exceeds its size limit.".into(),
        ));
    }
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(WorkbenchError::Limit(
            "prompts.json exceeds its size limit.".into(),
        ));
    }
    let saved: PromptFile = serde_json::from_slice(&bytes)
        .map_err(|error| WorkbenchError::InvalidInput(format!("Invalid prompts.json: {error}")))?;
    if saved.version != 1 {
        return Err(WorkbenchError::InvalidInput(format!(
            "Unsupported prompts.json version {}.",
            saved.version
        )));
    }
    validate_templates(&saved.templates)?;
    Ok(saved.templates)
}

fn validate_templates(templates: &AgentPromptTemplates) -> Result<(), WorkbenchError> {
    for (name, template) in [
        ("Ask", &templates.ask),
        ("Request edit", &templates.request_edit),
        ("Steer", &templates.steer),
    ] {
        render(template, "", "", "")
            .map_err(|error| WorkbenchError::InvalidInput(format!("{name} template: {error}")))?;
    }
    Ok(())
}

/// Validates template syntax and substitutes once, keeping token-like text inside values literal.
/// Only comment, repository_path and specification_path are recognized; comment is required once.
pub(super) fn render(
    template: &str,
    comment: &str,
    repository_path: &str,
    specification_path: &str,
) -> Result<String, WorkbenchError> {
    render_template(template, comment, repository_path, specification_path, true)
}

/// Refinement accepts the same variables, appending the draft once when its token is absent.
pub(super) fn render_optional_comment(
    template: &str,
    comment: &str,
    repository_path: &str,
    specification_path: &str,
) -> Result<String, WorkbenchError> {
    render_template(
        template,
        comment,
        repository_path,
        specification_path,
        false,
    )
}

fn render_template(
    template: &str,
    comment: &str,
    repository_path: &str,
    specification_path: &str,
    comment_required: bool,
) -> Result<String, WorkbenchError> {
    if template.trim().is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "A prompt template must not be blank.".into(),
        ));
    }
    if template.len() > TEMPLATE_LIMIT {
        return Err(WorkbenchError::Limit(
            "A prompt template must not exceed 64 KiB.".into(),
        ));
    }
    let mut rest = template;
    let mut output = String::new();
    let mut comments = 0;
    while let Some(start) = rest.find("{{") {
        let prefix = &rest[..start];
        if prefix.contains("}}") {
            return Err(WorkbenchError::InvalidInput(
                "Unexpected closing template delimiter.".into(),
            ));
        }
        output.push_str(prefix);
        let token = &rest[start + 2..];
        let end = token
            .find("}}")
            .ok_or_else(|| WorkbenchError::InvalidInput("Unclosed template variable.".into()))?;
        let value = match &token[..end] {
            "comment" => {
                comments += 1;
                comment
            }
            "repository_path" => repository_path,
            "specification_path" => specification_path,
            name => {
                return Err(WorkbenchError::InvalidInput(format!(
                    "Unknown template variable: {name}."
                )));
            }
        };
        output.push_str(value);
        rest = &token[end + 2..];
    }
    if rest.contains("}}") {
        return Err(WorkbenchError::InvalidInput(
            "Unexpected closing template delimiter.".into(),
        ));
    }
    if comments > 1 || (comment_required && comments != 1) {
        return Err(WorkbenchError::InvalidInput(
            "A prompt template must contain exactly one {{comment}} variable.".into(),
        ));
    }
    output.push_str(rest);
    if comments == 0 {
        output.push_str("\n\n");
        output.push_str(comment);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn templates_persist_across_restart_and_are_isolated() {
        let root = std::env::temp_dir().join(format!("peer-prompts-{}", uuid::Uuid::new_v4()));
        let first = root.join("first");
        let second = root.join("second");
        let expected = AgentPromptTemplates {
            ask: "Investigate {{comment}} in {{repository_path}}".into(),
            ..Default::default()
        };
        {
            let app = Workbench::new(first.to_str().unwrap()).unwrap();
            assert_eq!(
                app.agent_prompt_settings().unwrap().templates,
                AgentPromptTemplates::default()
            );
            app.save_agent_prompt_templates(expected.clone()).unwrap();
        }
        let app = Workbench::new(first.to_str().unwrap()).unwrap();
        assert_eq!(app.agent_prompt_settings().unwrap().templates, expected);
        let isolated = Workbench::new(second.to_str().unwrap()).unwrap();
        assert_eq!(
            isolated.agent_prompt_settings().unwrap().templates,
            AgentPromptTemplates::default()
        );
        assert_eq!(
            std::fs::metadata(first.join(FILE_NAME))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        let before = std::fs::read(first.join(FILE_NAME)).unwrap();
        assert!(
            app.save_agent_prompt_templates(AgentPromptTemplates {
                steer: "missing token".into(),
                ..expected
            })
            .is_err()
        );
        assert_eq!(std::fs::read(first.join(FILE_NAME)).unwrap(), before);
        for invalid in [
            "invalid".to_string(),
            String::from_utf8(before)
                .unwrap()
                .replace("\"version\": 1", "\"version\": 2"),
            "{\"version\":1,\"templates\":{}}".into(),
        ] {
            std::fs::write(first.join(FILE_NAME), &invalid).unwrap();
            assert!(app.agent_prompt_settings().is_err());
            assert_eq!(
                std::fs::read_to_string(first.join(FILE_NAME)).unwrap(),
                invalid
            );
        }
        drop(app);
        drop(isolated);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn variables_are_single_pass_and_templates_are_checked() {
        assert_eq!(
            render(
                "{{repository_path}}: {{comment}} ({{specification_path}})",
                "literal {{repository_path}}",
                "/repo",
                "/repo/spec"
            )
            .unwrap(),
            "/repo: literal {{repository_path}} (/repo/spec)"
        );
        for invalid in [
            "",
            " ",
            "no comment",
            "{{comment}} {{comment}}",
            "{{comment}} {{unknown}}",
            "{{comment}} {{",
            "{{comment}} }}",
        ] {
            assert!(render(invalid, "x", "r", "s").is_err(), "{invalid}");
        }
        assert!(
            render(
                &format!("{}{{{{comment}}}}", "x".repeat(TEMPLATE_LIMIT)),
                "x",
                "r",
                "s"
            )
            .is_err()
        );
    }

    #[test]
    fn non_regular_and_oversized_configurations_are_rejected() {
        let root =
            std::env::temp_dir().join(format!("peer-prompts-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join(FILE_NAME)).unwrap();
        assert!(load(&root).is_err());
        std::fs::remove_dir(root.join(FILE_NAME)).unwrap();
        let file = File::create(root.join(FILE_NAME)).unwrap();
        file.set_len(FILE_LIMIT + 1).unwrap();
        assert!(load(&root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
