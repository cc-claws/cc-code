//! Shared frozen-data construction for session/new.
//!
//! Both TUI and Stdio paths build identical frozen data at session creation.
//! This module provides a single entry point to eliminate duplication.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cc_agent::llm::BaseModel;
use cc_middlewares::hitl::jev::{self, config::JevConfig, rules, JevRuleLoader, JevRulesSlot};

use crate::session::executor::FrozenSessionData;

/// 会话内共享的规则槽。惰性提炼，落位后门自动开始携带 CLAUDE.md 策略。
pub type SessionJevRulesSlot = JevRulesSlot;

/// Render the selected kernel using the frozen date, language and memory snapshot.
/// Project instructions and memory contents are data, never dialect-rewritten.
pub fn system_prompt_for_kernel(
    frozen: &FrozenSessionData,
    kernel: cc_agent::kernel::Kernel,
    cwd: &str,
    plugin_agent_dirs: &[PathBuf],
) -> String {
    if kernel.is_cc() {
        return frozen.system_prompt.clone();
    }
    let memory = frozen.memory_dir.as_ref().map(|directory| {
        let entrypoint = frozen.memory_entrypoint.as_deref().unwrap_or("");
        let (header, content) = entrypoint
            .split_once(" (auto-memory):\n\n")
            .unwrap_or(("", ""));
        let display_directory = header
            .strip_prefix("Contents of ")
            .and_then(|path| path.strip_suffix("/MEMORY.md"))
            .map(str::to_string)
            .unwrap_or_else(|| {
                dirs_next::home_dir()
                    .and_then(|home| {
                        std::path::Path::new(directory)
                            .strip_prefix(home)
                            .ok()
                            .map(|relative| {
                                format!("~/{}/", relative.to_string_lossy().replace('\\', "/"))
                            })
                    })
                    .unwrap_or_else(|| directory.clone())
            });
        crate::prompt::AutoMemorySnapshot {
            directory: PathBuf::from(directory),
            display_directory,
            content: content.to_string(),
        }
    });
    crate::prompt::build_system_prompt_with_memory_for_kernel(
        None,
        cwd,
        crate::prompt::PromptFeatures::detect(),
        plugin_agent_dirs,
        Some(&frozen.date),
        frozen.language.as_deref(),
        memory.as_ref(),
        kernel,
    )
}

/// 用当前 provider 构造**提炼专用**模型（`session/new` 调用方传入 `build_frozen_session_data`）。
///
/// 刻意走低思考档（见 [`crate::provider::LlmProvider::into_extraction_model`]）：
/// 提炼继承会话的 `xhigh` 会让单块耗时翻倍并撞超时。
pub fn rule_model_from(provider: &crate::provider::LlmProvider) -> Option<Arc<dyn BaseModel>> {
    Some(provider.clone().into_extraction_model().into())
}

/// Build frozen session data from the given parameters.
///
/// Called once at session/new, capturing date/language/instructions/skills/system_prompt.
///
/// 配置派生项（`language` / `claude_md_excludes`）**统一从 `app_config` 取**，不再逐个当参数传——
/// 调用点因此只有「ctx 相关」的实参，未来新增配置派生项也不用动签名与 8 个调用点。
///
/// `rule_model` 用于把 CLAUDE.md 提炼成 Jev 安全规则（完整结果按来源签名持久化）。
/// 传 `None` 则不做提炼，门不携带用户策略。
pub fn build_frozen_session_data(
    cwd: &str,
    app_config: crate::provider::config::AppConfig,
    plugin_skill_dirs: &[PathBuf],
    plugin_agent_dirs: &[PathBuf],
    frozen_date: &str,
    rule_model: Option<Arc<dyn BaseModel>>,
) -> FrozenSessionData {
    let language = app_config.language.as_deref();

    // Jev 规则提炼的「项目级 / 个人级」两段来源（注入内容另走下面的 instructions）。
    let (jev_project_md, jev_personal_md) =
        cc_middlewares::AgentsMdMiddleware::read_frozen_content(cwd);

    // 注入上下文的整段指引：同目录合并 + 去重 + 跨目录 root→cwd 拼接 + provenance + 限额 + excludes。
    let instruction_cfg = cc_middlewares::AgentsMdConfig {
        excludes: app_config.claude_md_excludes.clone().unwrap_or_default(),
        ..Default::default()
    };
    // 空结果也是已捕获的快照，不能与 legacy 的「尚未冻结」None 混用。
    let frozen_instructions = Some(
        cc_middlewares::agents_md::load_instructions(std::path::Path::new(cwd), &instruction_cfg)
            .unwrap_or_default(),
    );

    // 个人 → 项目 → hooks → 全局，越靠前越权威（超长时先丢全局）。
    // 优先级数字与 `source=` 写进标题：模型据此按小号覆盖大号，并给每条规则标注来源。
    let global_claude_md = cc_middlewares::AgentsMdMiddleware::read_global_content();
    let hook_rules = cc_middlewares::hitl::jev::sources::collect_hook_rules(cwd);
    let jev_rule_loader = build_jev_rule_loader(
        cwd,
        &[
            (
                "personal",
                "Priority 1 (highest) — personal rules ({cwd}/CLAUDE.local.md)",
                jev_personal_md.as_deref(),
            ),
            (
                "project",
                "Priority 2 — project rules ({cwd}/CLAUDE.md, {cwd}/AGENTS.md)",
                jev_project_md.as_deref(),
            ),
            (
                "hooks",
                "Priority 3 — project hook scripts ({cwd}/.claude/hooks/*.sh): each guard \
                 condition and its BLOCKED message states a standing rule",
                hook_rules.as_deref(),
            ),
            (
                "global",
                "Priority 4 (lowest) — global user rules (~/.claude/CLAUDE.md)",
                global_claude_md.as_deref(),
            ),
        ],
        rule_model,
    );

    let frozen_skill_summary =
        cc_middlewares::SkillsMiddleware::build_frozen_summary(cwd, plugin_skill_dirs);

    let features = crate::prompt::PromptFeatures::detect();
    let memory = features
        .memory_enabled
        .then(|| crate::prompt::AutoMemorySnapshot::capture(cwd));
    let frozen_system_prompt = crate::prompt::build_system_prompt_with_memory(
        None,
        cwd,
        features,
        plugin_agent_dirs,
        Some(frozen_date),
        language,
        memory.as_ref(),
    );

    let is_git_repo = std::path::Path::new(cwd).join(".git").exists();

    FrozenSessionData {
        system_prompt: frozen_system_prompt,
        instructions: frozen_instructions,
        jev_rule_loader,
        skill_summary: frozen_skill_summary,
        date: frozen_date.to_string(),
        is_git_repo,
        language: language.map(|s| s.to_string()),
        memory_entrypoint: memory
            .as_ref()
            .map(|snapshot| snapshot.rendered_entrypoint()),
        memory_dir: memory.map(|snapshot| snapshot.directory.to_string_lossy().into_owned()),
        kernel_id: Some(
            cc_agent::kernel::Kernel::from_config(app_config.agent_kernel.as_deref())
                .id()
                .to_string(),
        ),
        subagent_profile: None,
    }
}

/// 组装 CLAUDE.md 来源文本并建**惰性**规则加载器。
///
/// **这里不调用模型。** 很多会话是"问一个问题就结束"，根本不会触发门控；在建会话时
/// 提炼等于为每个会话白付一次 LLM 调用。真正提炼发生在门第一次判定时
/// （[`cc_middlewares::hitl::jev::JevRuleLoader::ensure_loaded`]）。
///
/// 完整提炼结果按来源、项目、模型与提炼配置签名缓存在内存和磁盘。
/// CLAUDE.md 保持**语义化自由文本**——用户不需要写任何特定格式，也不做解析。
fn build_jev_rule_loader(
    cwd: &str,
    sections: &[(&str, &str, Option<&str>)],
    model: Option<Arc<dyn BaseModel>>,
) -> Option<Arc<JevRuleLoader>> {
    let model = model?;
    let config = JevConfig::from_env();
    let full_source = jev::compose_policy(sections, usize::MAX);
    let source = jev::compose_policy(sections, config.max_rule_source_len);
    if source.trim().is_empty() {
        return None;
    }
    // 缓存由加载器按完整签名惰性读取，不以单独的来源文本提前填槽。
    let slot = rules::empty_slot();
    Some(Arc::new(
        JevRuleLoader::new(
            source,
            model,
            Duration::from_millis(config.rule_timeout_ms),
            config.rule_chunk_len,
            config.max_rule_chunks,
            slot,
        )
        .with_persistent_cache(
            std::path::Path::new(cwd),
            &full_source,
            config.max_rule_source_len,
            sections,
        ),
    ))
}

#[cfg(test)]
#[path = "frozen_test.rs"]
mod tests;
