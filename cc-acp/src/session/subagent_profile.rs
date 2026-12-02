//! Native Peri profiles selected through T3's ACP model configuration.

use std::path::{Component, Path, PathBuf};

use agent_client_protocol::schema::{
    SessionConfigId, SessionConfigOption, SessionConfigOptionCategory, SessionConfigSelectOption,
    SessionConfigSelectOptions, SessionConfigValueId,
};
use cc_agent::messages::{ContentBlock, MessageContent};
use cc_middlewares::{
    agent_define::AgentDefineMiddleware,
    claude_agent_parser::ClaudeAgent,
    subagent::{load_agent_definition, scan_agents_with_extra_dirs},
};

pub const CONFIG_ID: &str = "cc_code_subagent_profile";
const DEFAULT_VALUE: &str = "default";
const PROFILE_PREFIX: &str = "agent:";
const TASK_HEADER: &str = "[cc-code subagent profile]\n";

#[derive(Clone)]
pub struct SubagentProfile {
    pub id: String,
    pub definition: ClaudeAgent,
}

pub(crate) fn profile_value(id: &str) -> Option<String> {
    if !AgentDefineMiddleware::is_safe_agent_id(id)
        || !matches!(
            Path::new(id).components().next(),
            Some(Component::Normal(_))
        )
        || id.chars().any(char::is_control)
    {
        return None;
    }
    Some(format!("{PROFILE_PREFIX}{id}"))
}

pub fn config_option(
    cwd: &str,
    extra_dirs: &[PathBuf],
    selected: Option<&SubagentProfile>,
) -> SessionConfigOption {
    let mut options = vec![SessionConfigSelectOption::new(DEFAULT_VALUE, "Default")];
    options.extend(
        scan_agents_with_extra_dirs(cwd, extra_dirs)
            .into_iter()
            .filter_map(|(id, name, _)| {
                Some(SessionConfigSelectOption::new(profile_value(&id)?, name))
            }),
    );
    let current = selected
        .and_then(|profile| profile_value(&profile.id))
        .unwrap_or_else(|| DEFAULT_VALUE.to_string());
    SessionConfigOption::select(
        SessionConfigId::new(CONFIG_ID),
        "Peri Agent Profile",
        SessionConfigValueId::new(current),
        SessionConfigSelectOptions::Ungrouped(options),
    )
    .category(SessionConfigOptionCategory::Other(
        "model_config".to_string(),
    ))
}

pub fn resolve_selection(
    value: &str,
    cwd: &str,
    extra_dirs: &[PathBuf],
) -> Result<Option<SubagentProfile>, String> {
    if value == DEFAULT_VALUE {
        return Ok(None);
    }
    let id = value
        .strip_prefix(PROFILE_PREFIX)
        .filter(|id| profile_value(id).is_some())
        .ok_or("Invalid Peri agent profile")?;
    Ok(Some(SubagentProfile {
        id: id.to_string(),
        definition: load_agent_definition(id, cwd, extra_dirs)?,
    }))
}

pub(crate) fn delegated_task(profile_value: &str, prompt: &str) -> String {
    format!("{TASK_HEADER}{profile_value}\n\n{prompt}")
}

/// T3 may skip a config option missing in the child workspace. Refuse that task
/// before running the model with the default tool set.
pub fn checked_prompt(
    mut content: MessageContent,
    profile: Option<&SubagentProfile>,
) -> Result<MessageContent, String> {
    // T3 attaches orchestration instructions before the original delegated task.
    let marked = match &mut content {
        MessageContent::Text(text) => task_header_offset(text).map(|index| (text, index)),
        MessageContent::Blocks(blocks) => blocks.iter_mut().find_map(|block| match block {
            ContentBlock::Text { text } => task_header_offset(text).map(|index| (text, index)),
            _ => None,
        }),
        MessageContent::Raw(_) => None,
    };
    let Some((text, index)) = marked else {
        return Ok(content);
    };
    let body = &text[index + TASK_HEADER.len()..];
    let (requested, prompt) = body
        .split_once("\n\n")
        .ok_or("Invalid delegated task header")?;
    let selected = profile.and_then(|selected| profile_value(&selected.id));
    if selected.as_deref() != Some(requested) {
        return Err(format!(
            "T3 Code did not apply the requested Peri agent profile '{requested}'"
        ));
    }
    *text = format!("{}{prompt}", &text[..index]).into();
    Ok(content)
}

fn task_header_offset(text: &str) -> Option<usize> {
    text.match_indices(TASK_HEADER)
        .find_map(|(index, _)| (index == 0 || text.as_bytes()[index - 1] == b'\n').then_some(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_profiles_use_the_same_custom_definition_as_agent() {
        let project = tempfile::tempdir().unwrap();
        let dir = project.path().join("agents");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(
            dir.join("reviewer.md"),
            "---\nname: Reviewer\ndescription: Read-only review\ntools: Read\nmodel: haiku\n---\nReview the files.",
        )
        .unwrap();
        let cwd = project.path().to_str().unwrap();
        let selected = resolve_selection("agent:reviewer", cwd, &[])
            .unwrap()
            .unwrap();
        assert_eq!(
            selected.definition.frontmatter.model.as_deref(),
            Some("haiku")
        );
        assert_eq!(selected.definition.frontmatter.tools.to_vec(), ["Read"]);
        assert_eq!(
            selected.definition.system_prompt.trim(),
            "Review the files."
        );

        let options = serde_json::to_value(config_option(cwd, &[], Some(&selected))).unwrap();
        assert_eq!(options["category"], "model_config");
        assert_eq!(options["currentValue"], "agent:reviewer");
        assert!(options["options"]
            .as_array()
            .unwrap()
            .iter()
            .any(|option| option["value"] == "agent:reviewer"));
        assert!(resolve_selection("agent:../reviewer", cwd, &[]).is_err());
    }

    #[test]
    fn delegated_task_never_runs_under_an_unapplied_or_different_profile() {
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let explore = resolve_selection("agent:explore", cwd, &[])
            .unwrap()
            .unwrap();
        let plan = resolve_selection("agent:plan", cwd, &[]).unwrap().unwrap();
        let task = MessageContent::blocks(vec![ContentBlock::text(delegated_task(
            "agent:explore",
            "Read the code",
        ))]);
        assert!(checked_prompt(task.clone(), None).is_err());
        assert!(checked_prompt(task.clone(), Some(&plan)).is_err());
        assert_eq!(
            checked_prompt(task, Some(&explore)).unwrap().text_content(),
            "Read the code"
        );
        assert_eq!(
            checked_prompt(MessageContent::text("Follow up"), Some(&explore))
                .unwrap()
                .text_content(),
            "Follow up"
        );
        let with_preamble = MessageContent::blocks(vec![ContentBlock::text(format!(
            "Delegated task context.\n\n{}",
            delegated_task("agent:explore", "Read the code"),
        ))]);
        assert!(checked_prompt(with_preamble.clone(), None).is_err());
        assert_eq!(
            checked_prompt(with_preamble, Some(&explore))
                .unwrap()
                .text_content(),
            "Delegated task context.\n\nRead the code",
        );
    }
}
