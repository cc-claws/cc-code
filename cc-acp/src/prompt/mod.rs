//! System prompt construction.
//!
//! Assembles system prompt from section files with feature-gated conditional
//! injection. Uses `PromptFeatures` to control which sections are included.
//!
//! Shared sections are loaded from cc-tui's `prompts/sections/` directory.
//! Kernel-specific tool policies come from the selected kernel spec.

use cc_agent::kernel::Kernel;
use cc_middlewares::AgentOverrides;

mod memory;
pub(crate) use memory::AutoMemorySnapshot;

/// 控制 Feature-gated 提示词段落的注入
pub struct PromptFeatures {
    pub hitl_enabled: bool,
    pub subagent_enabled: bool,
    pub cron_enabled: bool,
    pub skills_enabled: bool,
    pub channel_enabled: bool,
    pub memory_enabled: bool,
}

impl PromptFeatures {
    /// 根据运行时环境推断功能开关
    pub fn detect() -> Self {
        Self {
            hitl_enabled: !cc_middlewares::hitl::is_yolo_mode(),
            subagent_enabled: true,
            cron_enabled: true,
            skills_enabled: true,
            channel_enabled: true,
            memory_enabled: true,
        }
    }

    /// 全部关闭的配置（用于测试）
    #[cfg(test)]
    pub fn none() -> Self {
        Self {
            hitl_enabled: false,
            subagent_enabled: false,
            cron_enabled: false,
            skills_enabled: false,
            channel_enabled: false,
            memory_enabled: false,
        }
    }
}

pub struct PromptEnv {
    pub cwd: String,
    pub is_git_repo: bool,
    pub platform: String,
    pub os_version: String,
    pub date: String,
    pub python_version: String,
    pub git_bash_available: bool,
}

impl PromptEnv {
    pub fn detect(cwd: &str) -> Self {
        let is_git_repo = std::path::Path::new(cwd).join(".git").exists();
        let platform = std::env::consts::OS.to_string();
        let os_version = os_version_string();
        let date = chrono::Local::now().format("%Y-%m-%d").to_string();
        let python_version = detect_python_version();
        let git_bash_available = detect_git_bash_available();
        Self {
            cwd: cwd.to_string(),
            is_git_repo,
            platform,
            os_version,
            date,
            python_version,
            git_bash_available,
        }
    }

    /// 使用冻结日期构造（跳过 `chrono::Local::now()` 调用）。
    /// `is_git_repo` 仍基于 cwd 实时检查；调用方若需冻结也应缓存。
    pub fn with_frozen_date(cwd: &str, frozen_date: &str) -> Self {
        let is_git_repo = std::path::Path::new(cwd).join(".git").exists();
        let platform = std::env::consts::OS.to_string();
        let os_version = os_version_string();
        let python_version = detect_python_version();
        let git_bash_available = detect_git_bash_available();
        Self {
            cwd: cwd.to_string(),
            is_git_repo,
            platform,
            os_version,
            date: frozen_date.to_string(),
            python_version,
            git_bash_available,
        }
    }
}

/// 扫描 `.claude/agents/` 目录，格式化为 agent 列表字符串。
///
/// 格式：`- {agent_id}: {description}`
/// agent_id 即 subagent_type 参数值（文件名去掉 .md），作为主标识符。
/// 无 agent 时返回提示信息。
fn format_available_agents(cwd: &str, extra_agent_dirs: &[std::path::PathBuf]) -> String {
    let agents = cc_middlewares::scan_agents_with_extra_dirs(cwd, extra_agent_dirs);
    if agents.is_empty() {
        return "No agents currently configured. You can add agent definitions in `.claude/agents/` or `~/.claude/agents/`.".to_string();
    }
    agents
        .iter()
        .map(|(agent_id, _name, description)| format!("- {}: {}", agent_id, description))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 构建系统提示词。
///
/// 加载共享静态段落与 spec 的工具策略，在缓存边界后注入环境、
/// Windows、提醒及 feature-gated 段落，并替换环境占位符。
///
/// `overrides` 存在时，将 agent.md 中定义的角色/风格/主动性拼成一个覆盖块，
/// 注入到缓存边界之后；为 `None` 时覆盖块为空（默认行为已由静态段落覆盖）。
pub fn build_system_prompt(
    overrides: Option<&AgentOverrides>,
    cwd: &str,
    features: PromptFeatures,
    extra_agent_dirs: &[std::path::PathBuf],
    frozen_date: Option<&str>,
    language: Option<&str>,
) -> String {
    build_system_prompt_for_kernel(
        overrides,
        cwd,
        features,
        extra_agent_dirs,
        frozen_date,
        language,
        Kernel::cc(),
    )
}

pub fn build_system_prompt_for_kernel(
    overrides: Option<&AgentOverrides>,
    cwd: &str,
    features: PromptFeatures,
    extra_agent_dirs: &[std::path::PathBuf],
    frozen_date: Option<&str>,
    language: Option<&str>,
    kernel: Kernel,
) -> String {
    let memory = features
        .memory_enabled
        .then(|| AutoMemorySnapshot::capture(cwd));
    build_system_prompt_with_memory_for_kernel(
        overrides,
        cwd,
        features,
        extra_agent_dirs,
        frozen_date,
        language,
        memory.as_ref(),
        kernel,
    )
}

/// 使用已捕获的记忆快照组装提示词，不再读取 MEMORY.md。
/// 会话冻结及兼容入口元数据必须复用同一份快照，包括空内容。
pub(crate) fn build_system_prompt_with_memory(
    overrides: Option<&AgentOverrides>,
    cwd: &str,
    features: PromptFeatures,
    extra_agent_dirs: &[std::path::PathBuf],
    frozen_date: Option<&str>,
    language: Option<&str>,
    memory: Option<&AutoMemorySnapshot>,
) -> String {
    build_system_prompt_with_memory_for_kernel(
        overrides,
        cwd,
        features,
        extra_agent_dirs,
        frozen_date,
        language,
        memory,
        Kernel::cc(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_system_prompt_with_memory_for_kernel(
    overrides: Option<&AgentOverrides>,
    cwd: &str,
    features: PromptFeatures,
    extra_agent_dirs: &[std::path::PathBuf],
    frozen_date: Option<&str>,
    language: Option<&str>,
    memory: Option<&AutoMemorySnapshot>,
    kernel: Kernel,
) -> String {
    build_system_prompt_inner(
        overrides,
        cwd,
        features,
        extra_agent_dirs,
        frozen_date,
        language,
        memory,
        kernel,
        false,
    )
}

/// 子 Agent 的工具指引来自权限过滤后的实际工具集，不沿用主 Agent 的能力声明。
pub(crate) fn build_subagent_system_prompt(
    overrides: Option<&AgentOverrides>,
    cwd: &str,
    frozen_date: Option<&str>,
    language: Option<&str>,
    kernel: Kernel,
    available_tools: &[String],
) -> String {
    let mut features = PromptFeatures::detect();
    features.subagent_enabled = false;
    features.cron_enabled = false;
    features.channel_enabled = false;
    let skills_enabled = available_tools.iter().any(|name| name == "Skill");
    // The main-agent skill section promises context:fork execution. Children
    // load inline skills through SkillsMiddleware and cannot delegate again.
    features.skills_enabled = false;
    let memory = AutoMemorySnapshot::capture(cwd);
    let mut prompt = build_system_prompt_inner(
        overrides,
        cwd,
        features,
        &[],
        frozen_date,
        language,
        Some(&memory),
        kernel,
        true,
    );
    prompt.push_str(&format!(
        "\n\n# Agent Kernel: {}\n\n# Subagent tool policy\n\n\
         Complete the assigned task directly with the tools below and their exposed schemas. \
         Do not delegate further work. If a required capability or authorization is missing, \
         report it to the parent agent and continue independent work. \
         Inherited MCP tools are called directly and keep their original names and parameters.\n\n<tools>\n",
        kernel.id()
    ));
    for name in available_tools {
        let description = kernel
            .tool_spec(name)
            .map(|spec| {
                if spec.description.is_empty() {
                    spec.prompt_snippet
                } else {
                    spec.description
                }
            })
            .unwrap_or("Use the exposed tool schema and description.");
        prompt.push_str(&format!("- {}: {description}\n", kernel.echo_name(name)));
    }
    prompt.push_str("</tools>");
    if available_tools.iter().any(|name| name == "Edit") {
        if available_tools.iter().any(|name| name == "Read") {
            prompt.push_str(&format!(
                "\n\nInspect the target with `{}` before using `{}`.",
                kernel.echo_name("Read"),
                kernel.echo_name("Edit")
            ));
        }
        if kernel.tool_spec("Edit").and_then(|spec| spec.mutation_form)
            == Some(cc_agent::kernel::MutationForm::BatchReplace)
        {
            prompt.push_str("\nBatch edits match the original file at once. Each oldText must occur exactly once, ranges must not overlap, and a failed batch leaves the file unchanged.");
        }
    }
    if skills_enabled {
        prompt.push_str("\n\nSkills can be loaded inline here. Report skills requiring an isolated child execution to the parent agent; nested delegation is unavailable.");
    }
    prompt
}

#[allow(clippy::too_many_arguments)]
fn build_system_prompt_inner(
    overrides: Option<&AgentOverrides>,
    cwd: &str,
    features: PromptFeatures,
    extra_agent_dirs: &[std::path::PathBuf],
    frozen_date: Option<&str>,
    language: Option<&str>,
    memory: Option<&AutoMemorySnapshot>,
    kernel: Kernel,
    subagent: bool,
) -> String {
    let env = if let Some(date) = frozen_date {
        PromptEnv::with_frozen_date(cwd, date)
    } else {
        PromptEnv::detect(cwd)
    };

    // 共享静态段落与 spec 提供的工具策略，保持缓存前缀及段落顺序。
    // include_str! 路径相对于 source file，从 cc-acp/src/prompt/mod.rs 出发
    let static_sections: &[&str] = &[
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/01_intro.md"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/02_system.md"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/03_doing_tasks.md"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/04_actions.md"
        )),
        if subagent {
            ""
        } else {
            kernel.static_tool_policy()
        },
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/06_tone_style.md"
        )),
    ];

    // 动态段落（含环境变量占位符、feature-gated 段落）—— 边界标记之后，不参与缓存
    let mut dynamic_sections: Vec<&str> = Vec::new();
    dynamic_sections.push(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cc-tui/prompts/sections/07_env.md"
    )));
    // Windows 平台专属约束：禁用 Bash 文件操作，强制用专用工具
    if env.platform == "windows" {
        dynamic_sections.push(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/08_windows.md"
        )));
    }
    dynamic_sections.push(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cc-tui/prompts/sections/14_system_reminder.md"
    )));
    if features.hitl_enabled {
        dynamic_sections.push(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/10_hitl.md"
        )));
    }
    if features.subagent_enabled && !kernel.should_hide("Agent") {
        dynamic_sections.push(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/11_subagent.md"
        )));
    }
    if features.cron_enabled {
        dynamic_sections.push(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/12_cron.md"
        )));
    }
    if features.skills_enabled && !kernel.should_hide("Skill") {
        dynamic_sections.push(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/13_skills.md"
        )));
    }
    if features.channel_enabled {
        dynamic_sections.push(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cc-tui/prompts/sections/15_channel.md"
        )));
    }

    let overrides_block = overrides
        .map(build_agent_overrides_block)
        .unwrap_or_default();

    let available_agents = format_available_agents(&env.cwd, extra_agent_dirs);
    let git_bash_status = if env.platform == "windows" {
        if env.git_bash_available {
            "available"
        } else {
            "not available"
        }
    } else {
        "not applicable (native bash)"
    };
    let cron_tool_access = if kernel.exposes_tool_search() {
        "Discover them through `SearchExtraTools` when needed, then call them through `ExecuteExtraTool` using the returned schema."
    } else {
        "Call these tools directly using their exposed names and schemas."
    };
    let variables = [
        ("{{cwd}}", env.cwd.as_str()),
        (
            "{{is_git_repo}}",
            if env.is_git_repo { "Yes" } else { "No" },
        ),
        ("{{platform}}", env.platform.as_str()),
        ("{{os_version}}", env.os_version.as_str()),
        ("{{python_version}}", env.python_version.as_str()),
        ("{{date}}", env.date.as_str()),
        ("{{git_bash_status}}", git_bash_status),
        ("{{available_agents}}", available_agents.as_str()),
        ("{{cron_tool_access}}", cron_tool_access),
    ];
    let render_section = |template: &str| {
        let template = kernel.dialectize_hint(template);
        let mut rendered = String::new();
        // Substitute code-owned placeholders once, before user data is appended.
        // Replacement values may themselves contain literal placeholder syntax.
        for part in template.split_inclusive("}}") {
            if let Some(start) = part.rfind("{{") {
                if let Some((_, value)) = variables.iter().find(|(key, _)| *key == &part[start..]) {
                    rendered.push_str(&part[..start]);
                    rendered.push_str(value);
                    continue;
                }
            }
            rendered.push_str(part);
        }
        rendered
    };

    // 合成：静态段落 + 边界标记 + 覆盖块 + 动态段落
    // 边界标记之前的全部内容可被 Anthropic prompt cache 命中；
    // 边界标记之后的内容（overrides、日期、cwd 等）变化不会破坏前缀缓存。
    // overrides_block 放在边界之后——不同 SubAgent 的 persona/tone 不同，
    // 若放在静态段之前会导致每个 agent 的缓存前缀完全失效。
    let mut result = String::new();
    for section in static_sections {
        if section.is_empty() {
            continue;
        }
        if !result.is_empty() {
            result.push_str("\n\n");
        }
        result.push_str(&render_section(section));
    }
    result.push_str("\n\n__SYSTEM_PROMPT_DYNAMIC_BOUNDARY__");
    if !overrides_block.is_empty() {
        result.push_str("\n\n");
        result.push_str(&overrides_block);
    }
    for section in &dynamic_sections {
        result.push_str("\n\n");
        // Translate templates before interpolating user paths, overrides or memory.
        result.push_str(&render_section(section));
    }
    // 精简记忆读取规则与有界索引；不常驻完整写入教学，也不触发后台记忆生成。
    // 整段仅由宿主注入一次，位于动态边界之后，不破坏已有缓存前缀。
    if let Some(memory) = memory.filter(|_| features.memory_enabled) {
        let mem_prompt = cc_middlewares::memory::build_memory_read_prompt_for_kernel(
            &memory.display_directory,
            Some(&memory.content),
            kernel,
        );
        result.push_str("\n\n");
        result.push_str(&mem_prompt);
    }
    // Language instruction (dynamic, after boundary to preserve cache prefix).
    // 默认语言而非强制：对话中的明确要求、项目指引（CLAUDE.md）声明优先于此默认值。
    // （2026-10-01 改：此前 "Always respond in ..." 绝对化措辞会压过 CLAUDE.md 的语言声明）
    if let Some(lang) = language {
        let lang_name = map_language_to_instruction(lang);
        result.push_str("\n\n# Language\n\n");
        result.push_str(&format!(
            "Default response language: {}. Use {} for all explanations, comments, and communications with the user, unless the user explicitly requests another language or project instructions (e.g. CLAUDE.md) specify otherwise. Technical terms and code identifiers should remain in their original form.",
            lang_name, lang_name
        ));
    }

    result
}

/// 将 `AgentOverrides` 拼成注入到提示词顶部的覆盖块。
///
/// 只包含非空字段，末尾加两个换行使其与后续默认内容自然分隔。
fn build_agent_overrides_block(ov: &AgentOverrides) -> String {
    let mut parts: Vec<String> = Vec::new();

    if let Some(persona) = &ov.persona {
        parts.push(persona.trim().to_string());
    }
    if let Some(tone) = &ov.tone {
        parts.push(format!("# Tone and style\n{}", tone.trim()));
    }
    if let Some(proactiveness) = &ov.proactiveness {
        parts.push(format!("# Proactiveness\n{}", proactiveness.trim()));
    }

    if parts.is_empty() {
        String::new()
    } else {
        format!("{}\n\n", parts.join("\n\n"))
    }
}

/// 检测 Python 版本，按平台优先级尝试多个命令，不可用时返回 "Not available"
fn detect_python_version() -> String {
    // Windows: python → python3 → py (Python Launcher)
    // Unix: python3 → python
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &["python", "python3", "py"]
    } else {
        &["python3", "python"]
    };
    for cmd in candidates {
        if let Some(ver) = cc_middlewares::process::probe_program_version(
            cmd,
            "--version",
            std::time::Duration::from_secs(2),
        )
        .as_ref()
        .and_then(python_version_from_output)
        {
            return ver;
        }
    }
    "Not available".to_string()
}

fn python_version_from_output(output: &std::process::Output) -> Option<String> {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let text = if stdout.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    text.split_whitespace()
        .find(|word| word.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(str::to_string)
}

fn os_version_string() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Some(out) = cc_middlewares::process::probe_program_version(
            "sw_vers",
            "-productVersion",
            std::time::Duration::from_secs(2),
        ) {
            let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !v.is_empty() {
                return format!("macOS {v}");
            }
        }
        "macOS".to_string()
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = std::fs::read_to_string("/etc/os-release") {
            for line in s.lines() {
                if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
                    return v.trim_matches('"').to_string();
                }
            }
        }
        "Linux".to_string()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        std::env::consts::OS.to_string()
    }
}

/// Map language code to human-readable instruction string.
fn map_language_to_instruction(lang: &str) -> &str {
    match lang {
        "zh-CN" | "zh" => "Simplified Chinese",
        "zh-TW" => "Traditional Chinese",
        "ja" => "Japanese",
        "ko" => "Korean",
        _ => lang,
    }
}

/// 检测 Git Bash 是否可用（主要用于 Windows 平台）。
fn detect_git_bash_available() -> bool {
    cc_middlewares::process::git_bash_path().is_some()
}

#[cfg(test)]
#[path = "prompt_test.rs"]
mod tests;

#[cfg(test)]
#[path = "memory_snapshot_test.rs"]
mod memory_tests;
