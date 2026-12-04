//! ACP Stdio 模式：通过 stdin/stdout JSON-RPC 与 IDE client 通信

use std::sync::Arc;

// ─── ACP 协议类型（别名与 peri 内部同名类型区分）─────────────────────────
use agent_client_protocol::schema::{
    ContentBlock as AcpBlock, ContentChunk, PermissionOption, PermissionOptionKind,
    RequestPermissionOutcome, RequestPermissionRequest, SessionId as AcpSessionId,
    SessionNotification, SessionUpdate, TextContent, ToolCall, ToolCallStatus, ToolCallUpdate,
    ToolCallUpdateFields,
};
use agent_client_protocol::{Client, ConnectionTo, UntypedMessage};
use cc_acp::broker::{empty_answers, AcpTransportBroker};
use cc_acp::session::{
    subagent_profile,
    subagent_protocol::{RoutedCancelNotification, RoutedInitializeRequest, RoutedPromptRequest},
};
use cc_agent::messages::{BaseMessage, ContentBlock as PeriContentBlock, MessageContent};

#[path = "acp_stdio_subagent.rs"]
mod subagent;

// ─── ACP Stdio 类型 ──────────────────────────────────────────────────────

struct SessionInfo {
    #[allow(dead_code)] // session 标识字段，保留供调试
    session_id: String,
    thread_id: String,
    /// 会话初始目录快照；运行中的当前目录以 `session_cwd` 句柄为准。
    cwd: String,
    /// 可在运行中切换的会话目录（`EnterWorktree` / `ExitWorktree` 改写它）。
    /// 必须每轮交给 `AgentPool`，否则工具会在切换后的下一轮退回初始目录。
    session_cwd: cc_agent::session_cwd::SessionCwd,
    history: Vec<cc_agent::messages::BaseMessage>,
    cancel_token: Option<cc_agent::agent::AgentCancellationToken>,
    background_registry: Arc<cc_middlewares::BackgroundTaskRegistry>,
    /// Frozen session data (built once at session/new).
    frozen: Option<cc_acp::session::executor::FrozenSessionData>,
    /// Session-scoped agent pool for LLM instance reuse.
    agent_pool: Arc<parking_lot::Mutex<cc_acp::session::agent_pool::AgentPool>>,
    prompt_lock: Arc<tokio::sync::Mutex<()>>,
    background_results:
        Option<tokio::sync::mpsc::UnboundedSender<cc_agent::agent::events::BackgroundTaskResult>>,
}

struct StdioContext {
    client: parking_lot::RwLock<StdioClientCapabilities>,
    provider: parking_lot::RwLock<cc_tui::app::agent::LlmProvider>,
    peri_config: parking_lot::RwLock<cc_tui::config::PeriConfig>,
    permission_mode: Arc<cc_middlewares::prelude::SharedPermissionMode>,
    cron_scheduler: Arc<parking_lot::Mutex<cc_middlewares::cron::CronScheduler>>,
    mcp_pool: Option<Arc<cc_middlewares::mcp::McpClientPool>>,
    channel_state: Option<Arc<cc_agent::interaction::ChannelState>>,
    plugin_skill_dirs: Vec<std::path::PathBuf>,
    plugin_agent_dirs: Vec<std::path::PathBuf>,
    hook_groups: Vec<Vec<cc_middlewares::hooks::RegisteredHook>>,
    plugin_lsp_servers: Vec<cc_lsp::config::LspServerConfig>,
    tool_search_index: Arc<cc_middlewares::tool_search::ToolSearchIndex>,
    shared_tools: Arc<
        parking_lot::RwLock<std::collections::HashMap<String, Arc<dyn cc_agent::tools::BaseTool>>>,
    >,
    sessions: parking_lot::RwLock<std::collections::HashMap<String, SessionInfo>>,
    thread_store: Arc<dyn cc_agent::thread::ThreadStore>,
    langfuse_session: Option<Arc<cc_acp::langfuse::LangfuseSession>>,
    config_path: std::path::PathBuf,
    config_update_lock: tokio::sync::Mutex<()>,
}

#[derive(Clone, Copy, Default)]
struct StdioClientCapabilities {
    subagents: bool,
    t3_code: bool,
    form_elicitation: bool,
}

impl StdioContext {
    fn set_t3_mcp(&self, session_id: &str, servers: &[agent_client_protocol::schema::McpServer]) {
        let is_t3 = self.client.read().t3_code;
        if let Some(session) = self.sessions.read().get(session_id) {
            let delegation = if is_t3 {
                cc_acp::session::t3_delegation::T3Delegation::from_servers(&session.cwd, servers)
            } else {
                None
            };
            let mut pool = session.agent_pool.lock();
            if pool.t3_delegation.as_ref().map(|d| d.server())
                != delegation.as_ref().map(|d| d.server())
            {
                pool.t3_delegation = delegation;
            }
        }
    }
}

fn publish_stdio_kernel(ctx: &StdioContext, session_id: &str, kernel: cc_agent::kernel::Kernel) {
    if let Some(session) = ctx.sessions.write().get_mut(session_id) {
        if let Some(frozen) = &mut session.frozen {
            frozen.kernel_id = Some(kernel.id().to_string());
        }
        session.agent_pool.lock().invalidate();
    }
}

async fn set_stdio_kernel(
    ctx: &StdioContext,
    session_id: &str,
    value: &str,
) -> Result<(), agent_client_protocol::Error> {
    let kernel = cc_agent::kernel::Kernel::try_from_id(value)
        .map_err(|error| agent_client_protocol::Error::invalid_params().data(error.to_string()))?;
    let _guard = ctx.config_update_lock.lock().await;
    let mut next = ctx.peri_config.read().clone();
    next.config.agent_kernel = Some(kernel.id().to_string());
    cc_acp::session::kernel::persist_switch(
        ctx.thread_store.as_ref(),
        session_id,
        &next,
        &ctx.config_path,
    )
    .await
    .map_err(|error| agent_client_protocol::Error::internal_error().data(error.to_string()))?;
    *ctx.peri_config.write() = next;
    publish_stdio_kernel(ctx, session_id, kernel);
    Ok(())
}

fn stdio_config_options(
    ctx: &StdioContext,
    session_id: &str,
) -> Vec<agent_client_protocol::schema::SessionConfigOption> {
    let mut config = ctx.peri_config.read().clone();
    let session_config = ctx.sessions.read().get(session_id).map(|session| {
        let frozen = session.frozen.as_ref();
        (
            cc_agent::session_cwd::current(&session.session_cwd),
            frozen.and_then(|state| state.kernel_id.clone()),
            frozen.and_then(|state| state.subagent_profile.clone()),
        )
    });
    if let Some((_, Some(id), _)) = &session_config {
        config.config.agent_kernel = Some(id.clone());
    }
    let mut options = cc_acp::dispatch::config_update::make_config_options(
        &config,
        &ctx.provider.read(),
        ctx.permission_mode.load(),
    );
    if ctx.client.read().t3_code {
        if let Some((cwd, _, profile)) = session_config {
            options.push(subagent_profile::config_option(
                &cwd,
                &ctx.plugin_agent_dirs,
                profile.as_deref(),
            ));
        }
    }
    options
}

fn set_stdio_subagent_profile(ctx: &StdioContext, sid: &str, value: &str) -> Result<(), String> {
    if !ctx.client.read().t3_code {
        return Err("Peri agent profiles are unavailable to this client".to_string());
    }
    let mut sessions = ctx.sessions.write();
    let session = sessions.get_mut(sid).ok_or("session not found")?;
    let cwd = cc_agent::session_cwd::current(&session.session_cwd);
    let selected = subagent_profile::resolve_selection(value, &cwd, &ctx.plugin_agent_dirs)?;
    let frozen = session
        .frozen
        .as_mut()
        .ok_or("session has no frozen configuration")?;
    frozen.subagent_profile = selected.map(Arc::new);
    Ok(())
}

fn stdio_kernel_status(
    ctx: &StdioContext,
    session_id: &str,
    cwd: &str,
) -> Result<serde_json::Value, agent_client_protocol::Error> {
    let sessions = ctx.sessions.read();
    let session = sessions.get(session_id);
    if !session_id.is_empty() && session.is_none() {
        return Err(agent_client_protocol::Error::invalid_params().data("session not found"));
    }
    let cwd = session.map(|session| session.cwd.as_str()).unwrap_or(cwd);
    let config = stdio_project_config(ctx, cwd);
    let provider = cc_acp::provider::LlmProvider::from_config(&config)
        .unwrap_or_else(|| ctx.provider.read().clone());
    cc_acp::session::kernel::describe(
        session.and_then(|session| session.frozen.as_ref()),
        &config,
        &provider,
        cwd,
        &ctx.plugin_agent_dirs,
    )
    .map_err(|error| agent_client_protocol::Error::invalid_params().data(error.to_string()))
}

fn stdio_project_config(ctx: &StdioContext, cwd: &str) -> cc_tui::config::PeriConfig {
    let fallback = ctx.peri_config.read();
    cc_acp::provider::store::load_for_session(std::path::Path::new(cwd), &fallback).unwrap_or_else(
        |error| {
            tracing::warn!(%error, %cwd, "Failed to load stdio project settings");
            fallback.clone()
        },
    )
}

async fn resume_session(ctx: &StdioContext, sid: &str) -> Result<(), agent_client_protocol::Error> {
    let meta = ctx
        .thread_store
        .load_meta(&sid.to_string())
        .await
        .map_err(|error| {
            agent_client_protocol::Error::invalid_params()
                .data(format!("session not found: {sid}: {error}"))
        })?;
    // resume 恢复上下文但不回放历史；已有非空历史时无需再次读取。
    let needs_history = {
        let sessions = ctx.sessions.read();
        sessions
            .get(sid)
            .is_none_or(|session| session.history.is_empty())
    };
    let needs_frozen = ctx
        .sessions
        .read()
        .get(sid)
        .is_none_or(|session| session.frozen.is_none());
    if let Some(id) = meta.kernel_id.as_deref() {
        cc_agent::kernel::Kernel::try_from_id(id).map_err(|error| {
            agent_client_protocol::Error::invalid_params().data(error.to_string())
        })?;
    }
    if !needs_history && !needs_frozen {
        tracing::info!(session_id = %sid, "Session resumed (existing)");
        return Ok(());
    }
    let cwd = meta.cwd;
    let frozen_data = needs_frozen.then(|| {
        let frozen_date = chrono::Local::now().format("%Y-%m-%d").to_string();
        let mut frozen_data = cc_acp::session::frozen::build_frozen_session_data(
            &cwd,
            stdio_project_config(ctx, &cwd).config,
            &ctx.plugin_skill_dirs,
            &ctx.plugin_agent_dirs,
            &frozen_date,
            cc_acp::session::frozen::rule_model_from(&ctx.provider.read()),
        );
        if let Some(kernel_id) = meta.kernel_id.clone() {
            frozen_data.kernel_id = Some(kernel_id);
        }
        frozen_data
    });
    // parking_lot guard 不能跨 await；读取期间其他请求可能已填入历史。
    let history = if needs_history {
        cc_acp::dispatch::load_session_messages(ctx.thread_store.as_ref(), sid).await
    } else {
        Vec::new()
    };
    let mut sessions = ctx.sessions.write();
    if let Some(session) = sessions.get_mut(sid) {
        if session.history.is_empty() {
            session.history = history;
        }
        if session.frozen.is_none() {
            session.frozen = frozen_data;
        }
        tracing::info!(session_id = %sid, "Session resumed (existing)");
    } else {
        sessions.insert(
            sid.to_string(),
            SessionInfo {
                session_id: sid.to_string(),
                thread_id: sid.to_string(),
                session_cwd: cc_agent::session_cwd::new_session_cwd(&cwd),
                cwd,
                history,
                cancel_token: None,
                background_registry: Arc::default(),
                frozen: frozen_data,
                agent_pool: Arc::default(),
                prompt_lock: Arc::default(),
                background_results: None,
            },
        );
        tracing::info!(session_id = %sid, "Session resumed (new)");
    }
    Ok(())
}

async fn persist_stdio_snapshot(ctx: &StdioContext, sid: &str, cwd: &str) {
    let config = stdio_project_config(ctx, cwd);
    let provider = cc_tui::app::agent::LlmProvider::from_config(&config)
        .unwrap_or_else(|| ctx.provider.read().clone());
    cc_acp::session::executor::persist_runtime_snapshot(
        ctx.thread_store.as_ref(),
        sid,
        &provider,
        cwd,
    )
    .await;
}

async fn persist_stdio_session_snapshot(ctx: &StdioContext, sid: &str) {
    let cwd = ctx
        .sessions
        .read()
        .get(sid)
        .map(|session| session.cwd.clone());
    if let Some(cwd) = cwd {
        persist_stdio_snapshot(ctx, sid, &cwd).await;
    }
}

fn apply_stdio_model_selection(
    ctx: &StdioContext,
    model_id: &str,
) -> Option<cc_tui::app::agent::LlmProvider> {
    let (provider_id, alias) = cc_acp::provider::parse_model_selection_value(model_id);
    {
        let mut cfg = ctx.peri_config.write();
        if let Some(provider_id) = provider_id {
            if cfg.config.providers.iter().any(|p| p.id == provider_id) {
                cfg.config.active_provider_id = provider_id.to_string();
            } else {
                tracing::warn!(
                    provider_id = %provider_id,
                    model_id = %model_id,
                    "Model selection provider not found"
                );
            }
        }
        cfg.config.active_alias = alias.to_string();
    }

    let cfg = ctx.peri_config.read();
    cc_tui::app::agent::LlmProvider::from_config(&cfg)
}

/// ACP stdio 模式的权限 broker：把工具审批请求转发给 IDE 客户端
/// （`session/request_permission`），由用户在编辑器里点允许/拒绝。
///
/// 也通过 `elicitation/create` 将工具提问交给支持表单的客户端。
struct AcpPermissionBroker {
    cx: ConnectionTo<Client>,
    session_id: AcpSessionId,
    form_elicitation: bool,
}

impl AcpPermissionBroker {
    /// 审批选项 id（对外稳定：客户端回传时按此匹配）
    const ALLOW_ONCE: &'static str = "allow-once";
    const ALLOW_ALWAYS: &'static str = "allow-always";
    const REJECT_ONCE: &'static str = "reject-once";
    const REJECT_ALWAYS: &'static str = "reject-always";

    fn new(cx: ConnectionTo<Client>, session_id: AcpSessionId, form_elicitation: bool) -> Self {
        Self {
            cx,
            session_id,
            form_elicitation,
        }
    }

    /// 发给客户端的四个标准选项
    fn permission_options() -> Vec<PermissionOption> {
        vec![
            PermissionOption::new(
                Self::ALLOW_ONCE,
                "Allow once",
                PermissionOptionKind::AllowOnce,
            ),
            PermissionOption::new(
                Self::ALLOW_ALWAYS,
                "Always allow",
                PermissionOptionKind::AllowAlways,
            ),
            PermissionOption::new(
                Self::REJECT_ONCE,
                "Reject once",
                PermissionOptionKind::RejectOnce,
            ),
            PermissionOption::new(
                Self::REJECT_ALWAYS,
                "Always reject",
                PermissionOptionKind::RejectAlways,
            ),
        ]
    }

    /// 向客户端发一次 `session/request_permission`，等用户决策。
    ///
    /// 在 prompt 的后台任务里调用（非连接事件循环），`block_task()` 不会死锁。
    /// 任何失败（客户端未实现该方法、传输中断）一律按拒绝处理（fail-closed）。
    async fn ask_client(
        &self,
        item: &cc_agent::interaction::ApprovalItem,
    ) -> cc_agent::interaction::ApprovalDecision {
        use cc_agent::interaction::ApprovalDecision;

        let tool_call = ToolCallUpdate::new(
            item.tool_call_id.clone(),
            ToolCallUpdateFields::new()
                .status(ToolCallStatus::Pending)
                .title(permission_title(&item.tool_name, &item.tool_input))
                .raw_input(Some(item.tool_input.clone())),
        );
        let req = RequestPermissionRequest::new(
            self.session_id.clone(),
            tool_call,
            Self::permission_options(),
        );
        let resp = match self.cx.send_request(req).block_task().await {
            Ok(resp) => resp,
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    tool = %item.tool_name,
                    "session/request_permission 调用失败，按拒绝处理"
                );
                return ApprovalDecision::Reject {
                    reason: format!(
                        "Failed to request approval from the client ({e}); rejected by default. For unattended runs, switch to bypass via session/set_mode"
                    ),
                    source: None,
                };
            }
        };
        decision_from_outcome(&resp.outcome)
    }
}

/// 把客户端的 `session/request_permission` 回复映射为内部审批决策（纯函数，便于单测）。
///
/// 映射规则（fail-closed：任何含糊的情况都按拒绝处理）：
/// - allow-once → 本次放行（不记忆）
/// - allow-always → 本次放行且记为会话级（`source: "session"`，复用审批记忆）
/// - reject-* / cancelled / 未知选项 → 拒绝
fn decision_from_outcome(
    outcome: &RequestPermissionOutcome,
) -> cc_agent::interaction::ApprovalDecision {
    use cc_agent::interaction::ApprovalDecision;
    match outcome {
        RequestPermissionOutcome::Cancelled => ApprovalDecision::Reject {
            reason: "User cancelled the approval".to_string(),
            source: None,
        },
        RequestPermissionOutcome::Selected(sel) => match sel.option_id.to_string().as_str() {
            AcpPermissionBroker::ALLOW_ONCE => ApprovalDecision::Approve { source: None },
            AcpPermissionBroker::ALLOW_ALWAYS => ApprovalDecision::Approve {
                source: Some("session".to_string()),
            },
            AcpPermissionBroker::REJECT_ONCE | AcpPermissionBroker::REJECT_ALWAYS => {
                ApprovalDecision::Reject {
                    reason: "User rejected".to_string(),
                    source: None,
                }
            }
            other => {
                tracing::warn!(
                    option_id = %other,
                    "session/request_permission returned an unknown option; rejecting"
                );
                ApprovalDecision::Reject {
                    reason: format!("Unknown approval option: {other}; rejected by default"),
                    source: None,
                }
            }
        },
        // `RequestPermissionOutcome` 是 `#[non_exhaustive]`：协议未来新增 outcome 时保持 fail-closed
        _ => ApprovalDecision::Reject {
            reason: "Unknown approval outcome; rejected by default".to_string(),
            source: None,
        },
    }
}

/// 审批请求里展示的标题：`工具名: 关键参数`，一眼能看懂在干什么。
fn permission_title(tool_name: &str, input: &serde_json::Value) -> String {
    let detail = match tool_name {
        "Bash" => input.get("command").and_then(|v| v.as_str()),
        _ => input
            .get("file_path")
            .or_else(|| input.get("path"))
            .and_then(|v| v.as_str()),
    };
    match detail {
        Some(d) => {
            let short: String = d.chars().take(80).collect();
            let short = short.replace(['\n', '\r'], " ");
            let ellipsis = if d.chars().count() > 80 { "…" } else { "" };
            format!("{tool_name}: {short}{ellipsis}")
        }
        None => tool_name.to_string(),
    }
}

#[async_trait::async_trait]
impl cc_agent::interaction::UserInteractionBroker for AcpPermissionBroker {
    async fn request(
        &self,
        context: cc_agent::interaction::InteractionContext,
    ) -> cc_agent::interaction::InteractionResponse {
        use cc_agent::interaction::{InteractionContext, InteractionResponse};
        match context {
            InteractionContext::Approval { items } => {
                // ACP 的 request_permission 是单工具调用粒度的，逐项询问客户端
                let mut decisions = Vec::with_capacity(items.len());
                for item in &items {
                    decisions.push(self.ask_client(item).await);
                }
                InteractionResponse::Decisions(decisions)
            }
            InteractionContext::Questions { requests } => {
                if !self.form_elicitation {
                    return InteractionResponse::Answers(empty_answers(requests));
                }
                // SDK 尚无该方法的请求类型。保留表单 JSON 中补充的选项说明。
                AcpTransportBroker::request_questions(
                    &self.session_id,
                    requests,
                    |method, params| {
                        self.cx
                            .send_request(UntypedMessage {
                                method: method.to_owned(),
                                params,
                            })
                            .block_task()
                    },
                )
                .await
            }
        }
    }
}

// ─── run_acp_stdio ───────────────────────────────────────────────────────

pub async fn run_acp_stdio(cwd: String) -> anyhow::Result<()> {
    let _telemetry = cc_agent::telemetry::init_tracing("cc-acp");

    // 解析工作目录
    let cwd = std::path::Path::new(&cwd)
        .canonicalize()
        .unwrap_or_else(|_| std::path::PathBuf::from(&cwd))
        .to_string_lossy()
        .to_string();

    // 加载配置
    let peri_config = cc_tui::config::load().unwrap_or_default();
    let provider = cc_tui::app::agent::LlmProvider::from_config(&peri_config)
        .or_else(cc_tui::app::agent::LlmProvider::from_env)
        .ok_or_else(|| anyhow::anyhow!("No LLM provider configured. Set ANTHROPIC_API_KEY or OPENAI_API_KEY, or configure ~/.cc-code/settings.json"))?;

    tracing::info!(
        provider = %provider.display_name(),
        model = %provider.model_name(),
        cwd = %cwd,
        "ACP stdio mode starting"
    );

    // 初始化 cron scheduler
    let cron_scheduler = {
        let scheduler =
            cc_middlewares::cron::CronScheduler::new(tokio::sync::mpsc::unbounded_channel().0);
        Arc::new(parking_lot::Mutex::new(scheduler))
    };

    // 初始化 MCP 连接池（后台）
    let mcp_pool = {
        use cc_middlewares::mcp::{McpClientPool, McpInitStatus};
        let pool = Arc::new(McpClientPool::new_pending());
        let pool_clone = pool.clone();
        let (init_tx, _init_rx) = tokio::sync::watch::channel(McpInitStatus::Pending);
        let cwd_clone = cwd.clone();
        let claude_home = dirs_next::home_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join(".claude");
        tokio::spawn(async move {
            McpClientPool::run_initialize(
                pool_clone,
                std::path::Path::new(&cwd_clone),
                &claude_home,
                init_tx,
                None,
                None,
            )
            .await;
        });
        Some(pool)
    };

    // 加载插件数据
    let claude_dir = dirs_next::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(".claude");
    let plugin_data = cc_middlewares::plugin::load_enabled_plugins_aggregated(&claude_dir);

    let plugin_skill_dirs = plugin_data.all_skill_dirs.clone();
    let plugin_agent_dirs = plugin_data.all_agent_dirs.clone();
    let plugin_lsp_servers = plugin_data.all_lsp_servers.clone();
    let plugin_hooks = plugin_data.all_hooks.clone();

    // 组装 hook groups
    let mut hook_groups: Vec<Vec<cc_middlewares::hooks::RegisteredHook>> = Vec::new();
    if !plugin_hooks.is_empty() {
        hook_groups.push(plugin_hooks);
    }
    let global_hooks = cc_middlewares::hooks::loader::load_global_settings_hooks();
    if !global_hooks.is_empty() {
        hook_groups.push(global_hooks);
    }
    let project_hooks = cc_middlewares::hooks::loader::load_settings_project_hooks(&cwd);
    if !project_hooks.is_empty() {
        hook_groups.push(project_hooks);
    }
    let local_hooks = cc_middlewares::hooks::loader::load_settings_local_hooks(&cwd);
    if !local_hooks.is_empty() {
        hook_groups.push(local_hooks);
    }

    // ACP stdio 模式默认 AutoMode：敏感工具调用先过 Jev 门/分类器判定，
    // 不确定的经 AcpPermissionBroker 以 session/request_permission 交给 IDE
    // 客户端审批。之前默认 Bypass 等价于全放行，HITL 形同虚设；无人值守
    // 场景仍可用 session/set_mode 显式切换到 bypass。
    let permission_mode = cc_middlewares::prelude::SharedPermissionMode::new(
        cc_middlewares::prelude::PermissionMode::AutoMode,
    );
    let tool_search_index = Arc::new(cc_middlewares::tool_search::ToolSearchIndex::new());
    let shared_tools = Arc::new(parking_lot::RwLock::new(std::collections::HashMap::new()));

    // 初始化 thread 存储（失败时 fallback 到临时目录）
    let thread_store: Arc<dyn cc_agent::thread::ThreadStore> =
        match cc_tui::thread::SqliteThreadStore::default_path().await {
            Ok(store) => Arc::new(store),
            // #318: 双路径都失败时降级为内存模式，而非 panic
            Err(_) => {
                match cc_tui::thread::SqliteThreadStore::new(
                    std::env::temp_dir().join("peri-threads").join("threads.db"),
                )
                .await
                {
                    Ok(store) => Arc::new(store),
                    Err(e) => {
                        tracing::warn!("SQLite 持久化不可用（{}），降级为内存模式运行", e);
                        Arc::new(
                            cc_tui::thread::SqliteThreadStore::new(":memory:")
                                .await
                                .expect("内存 SQLite 初始化不应失败"),
                        )
                    }
                }
            }
        };

    // 初始化 Langfuse
    let langfuse_session = if let Some(config) = cc_acp::langfuse::LangfuseConfig::from_env() {
        cc_acp::langfuse::LangfuseSession::new(config)
            .await
            .map(Arc::new)
    } else {
        None
    };
    if langfuse_session.is_some() {
        tracing::info!("Langfuse tracing enabled (stdio mode)");
    }

    // 构建共享的 ServerContext，所有请求处理器通过 Arc 共享
    let ctx = Arc::new(StdioContext {
        client: Default::default(),
        provider: parking_lot::RwLock::new(provider),
        peri_config: parking_lot::RwLock::new(peri_config),
        permission_mode,
        cron_scheduler,
        mcp_pool,
        channel_state: None,
        plugin_skill_dirs,
        plugin_agent_dirs,
        hook_groups,
        plugin_lsp_servers,
        tool_search_index,
        shared_tools,
        sessions: parking_lot::RwLock::new(std::collections::HashMap::new()),
        thread_store,
        langfuse_session,
        config_path: cc_acp::provider::store::config_path(),
        config_update_lock: tokio::sync::Mutex::new(()),
    });

    use agent_client_protocol::{
        schema::{
            AvailableCommandsUpdate, CloseSessionRequest, CloseSessionResponse, ConfigOptionUpdate,
            ForkSessionRequest, ForkSessionResponse, InitializeRequest, ListSessionsRequest,
            ListSessionsResponse, LoadSessionRequest, LoadSessionResponse, NewSessionRequest,
            NewSessionResponse, PromptResponse, ResumeSessionRequest, ResumeSessionResponse,
            SessionId, SessionNotification, SessionUpdate, SetSessionConfigOptionRequest,
            SetSessionConfigOptionResponse, SetSessionModeRequest, SetSessionModeResponse,
            SetSessionModelRequest, SetSessionModelResponse, StopReason,
        },
        Agent, Client, ConnectionTo,
    };
    use agent_client_protocol_tokio::Stdio;
    use cc_acp::{
        dispatch,
        session::state_builders::{
            apply_thinking_effort, build_mode_state, build_model_state, parse_permission_mode,
        },
    };

    let ctx_clone = ctx.clone();

    Agent
        .builder()
        .name("cc-acp")
        // ── initialize ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: RoutedInitializeRequest, responder, _cx| {
                    let subagents = req.0["clientCapabilities"]["subagents"].is_object();
                    let capabilities = match serde_json::from_value::<InitializeRequest>(req.0) {
                        Ok(request) => StdioClientCapabilities {
                            subagents,
                            t3_code: request.client_info.is_some_and(|info| {
                                matches!(info.name.as_str(), "t3-code" | "t3-code-provider-test" | "t3-code-session-manager")
                            }),
                            form_elicitation: request
                                .client_capabilities
                                .elicitation
                                .is_some_and(|capabilities| capabilities.form.is_some()),
                        },
                        Err(error) => return responder.respond_with_error(
                            agent_client_protocol::Error::invalid_params().data(error.to_string()),
                        ),
                    };
                    *ctx.client.write() = capabilities;
                    tracing::info!("ACP initialize");
                    responder.respond(dispatch::build_initialize_response())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/new ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: NewSessionRequest, responder, cx: ConnectionTo<Client>| {
                    let cwd_str = req.cwd.to_string_lossy().to_string();
                    let frozen_date = chrono::Local::now().format("%Y-%m-%d").to_string();
                    let frozen_data = cc_acp::session::frozen::build_frozen_session_data(
                        &cwd_str,
                        stdio_project_config(&ctx, &cwd_str).config,
                        &ctx.plugin_skill_dirs,
                        &ctx.plugin_agent_dirs,
                        &frozen_date,
                        cc_acp::session::frozen::rule_model_from(&ctx.provider.read()),
                    );
                    let mut meta = cc_agent::thread::ThreadMeta::new(&cwd_str);
                    meta.kernel_id = frozen_data.kernel_id.clone();
                    let thread_id = match ctx.thread_store.create_thread(meta).await {
                        Ok(id) => id,
                        Err(e) => {
                            tracing::error!(error = %e, "Thread creation failed");
                            // 协议要求以 JSON-RPC 错误结束请求；返回伪造的 sessionId 会让
                            // 客户端把无效会话当成合法会话继续使用。
                            let _ = responder.respond_with_error(
                                agent_client_protocol::Error::internal_error()
                                    .data(format!("Thread creation failed: {e}")),
                            );
                            return Ok(());
                        }
                    };
                    let sid = thread_id.clone();
                    persist_stdio_snapshot(&ctx, &sid, &cwd_str).await;
                    // Scan skills for AvailableCommands
                    let skill_dirs = cc_middlewares::SkillsMiddleware::resolve_dirs_static(
                        &cwd_str,
                        &ctx.plugin_skill_dirs,
                    );
                    let skills = cc_middlewares::skills::list_skills(&skill_dirs);

                    {
                        let mut sessions = ctx.sessions.write();
                        sessions.insert(
                            sid.clone(),
                            SessionInfo {
                                session_id: sid.clone(),
                                thread_id: thread_id.clone(),
                                session_cwd: cc_agent::session_cwd::new_session_cwd(&cwd_str),
                                cwd: cwd_str,
                                history: Vec::new(),
                                cancel_token: None,
                                background_registry: Arc::default(),
                                frozen: Some(frozen_data),
                                agent_pool: Arc::default(),
                                prompt_lock: Arc::default(),
                                background_results: None,
                            },
                        );
                    }
                    ctx.set_t3_mcp(&sid, &req.mcp_servers);
                    tracing::info!(session_id = %sid, skill_count = skills.len(), "ACP session created with ThreadStore");
                    let modes = build_mode_state(&ctx.permission_mode);
                    let models = {
                        let p = ctx.provider.read();
                        let c = ctx.peri_config.read();
                        build_model_state(&p, &c)
                    };
                    let config_options = stdio_config_options(&ctx, &sid);
                    let _ = responder.respond(
                        NewSessionResponse::new(SessionId::new(&*sid))
                            .modes(modes)
                            .models(models)
                            .config_options(config_options),
                    );
                    // Push AvailableCommandsUpdate notification
                    let cmds = dispatch::build_available_commands(&skills);
                    let ac_notif = SessionNotification::new(
                        SessionId::new(&*sid),
                        SessionUpdate::AvailableCommandsUpdate(AvailableCommandsUpdate::new(cmds)),
                    );
                    let _ = cx.send_notification(ac_notif);
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/list ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: ListSessionsRequest, responder, _cx: ConnectionTo<Client>| {
                    let cwd_filter = req
                        .cwd
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string());
                    let entries = dispatch::list_sessions_as_info(
                        ctx.thread_store.as_ref(),
                        cwd_filter.as_deref(),
                    )
                    .await
                    .unwrap_or_else(|e| {
                        tracing::warn!(error = %e, "session/list: failed to list threads");
                        Vec::new()
                    });
                    let _ = responder.respond(ListSessionsResponse::new(entries));
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/prompt ──
        // Execution is spawned into a background task to avoid blocking the
        // event loop.  This is required so that session/cancel (and
        // {"type":"cancel"}) can interrupt an in-progress agent execution.
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |routed: RoutedPromptRequest, responder, cx: ConnectionTo<Client>| {
                    let params = serde_json::to_value(&routed).unwrap_or_default();
                    if cc_acp::session::subagent_protocol::target_thread_id(&params).is_some() {
                        let result = {
                            let sessions = ctx.sessions.read();
                            sessions.get(routed.request.session_id.0.as_ref())
                                .ok_or_else(|| cc_acp::transport::types::AcpError::new(-32602, "session not found"))
                                .and_then(|session| cc_acp::session::subagent_protocol::enqueue_message(&session.background_registry, &params))
                        };
                        match result {
                            Ok(_) => { let _ = responder.respond(PromptResponse::new(StopReason::EndTurn)); }
                            Err(error) => { let _ = responder.respond_with_error(agent_client_protocol::Error::invalid_params().data(error.message)); }
                        }
                        return Ok(());
                    }
                    let req = routed.request;
                    let sid = req.session_id.0.to_string();
                    // Convert ACP SDK ContentBlocks to cc-agent MessageContent.
                    // Text / Image / ResourceLink / Resource 均有映射；未声明能力的类型
                    // 直接报错，避免「整条 prompt 被过滤成空消息」。
                    let content = match prompt_content_from_acp(&req.prompt) {
                        Ok(content) => content,
                        Err(e) => {
                            let _ = responder.respond_with_error(
                                agent_client_protocol::Error::invalid_params().data(e),
                            );
                            return Ok(());
                        }
                    };

                    let ctx_for_task = Arc::clone(&ctx);
                    tokio::spawn(async move {
                        let result = subagent::execute_turn(&ctx_for_task, cx, &sid, content, vec![]).await;
                        match result {
                            Ok(subagent::TurnCompletion::Stopped(reason)) => {
                                let _ = responder.respond(PromptResponse::new(reason));
                            }
                            // agent 内部失败：回 JSON-RPC error，客户端才会把这一轮标记为失败。
                            // 用 end_turn 回成功会让客户端显示「完成」（T3 的完成标识即由此派生）。
                            Ok(subagent::TurnCompletion::Failed(message)) => {
                                let _ = responder.respond_with_error(
                                    agent_client_protocol::Error::internal_error().data(message),
                                );
                            }
                            Err(error) => {
                                let _ = responder.respond_with_error(
                                    agent_client_protocol::Error::invalid_params().data(error),
                                );
                            }
                        }
                    });

                    // Return immediately — the event loop stays free to
                    // process session/cancel and {"type":"cancel"}.
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/set_mode ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: SetSessionModeRequest, responder, cx: ConnectionTo<Client>| {
                    let mode_id = req.mode_id.0.as_ref();
                    let mode = parse_permission_mode(mode_id);
                    ctx.permission_mode.store(mode);
                    tracing::info!(mode_id = %mode_id, "Permission mode changed");
                    let config_options = stdio_config_options(&ctx, req.session_id.0.as_ref());
                    let notif = SessionNotification::new(
                        req.session_id.clone(),
                        SessionUpdate::ConfigOptionUpdate(ConfigOptionUpdate::new(config_options)),
                    );
                    let _ = cx.send_notification(notif);
                    responder.respond(SetSessionModeResponse::new())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/set_model ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: SetSessionModelRequest, responder, cx: ConnectionTo<Client>| {
                    let model_id = req.model_id.0.to_string();
                    let new_provider = apply_stdio_model_selection(&ctx, &model_id);
                    if let Some(new_provider) = new_provider {
                        tracing::info!(model_id = %model_id, model = %new_provider.model_name(), "Model changed");
                        *ctx.provider.write() = new_provider;
                    }
                    // Model switch → invalidate cached LLM instances for the session
                    {
                        let sid = req.session_id.0.to_string();
                        let mut sessions = ctx.sessions.write();
                        if let Some(s) = sessions.get_mut(&sid) {
                            s.agent_pool.lock().invalidate();
                        }
                    }
                    persist_stdio_session_snapshot(&ctx, req.session_id.0.as_ref()).await;
                    let config_options = stdio_config_options(&ctx, req.session_id.0.as_ref());
                    let notif = SessionNotification::new(
                        req.session_id.clone(),
                        SessionUpdate::ConfigOptionUpdate(ConfigOptionUpdate::new(config_options)),
                    );
                    let _ = cx.send_notification(notif);
                    responder.respond(SetSessionModelResponse::new())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/set_config_option ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: SetSessionConfigOptionRequest, responder, cx: ConnectionTo<Client>| {
                    let config_id = req.config_id.0.as_ref();
                    match &req.value {
                        agent_client_protocol_schema::SessionConfigOptionValue::ValueId { value } => {
                            let v = value.0.as_ref();
                            match config_id {
                                "mode" => {
                                    let mode = parse_permission_mode(v);
                                    ctx.permission_mode.store(mode);
                                    tracing::info!(mode = %v, "Permission mode changed via configOption");
                                }
                                "model" => {
                                    let new_provider = apply_stdio_model_selection(&ctx, v);
                                    if let Some(new_provider) = new_provider {
                                        tracing::info!(model_id = %v, model = %new_provider.model_name(), "Model changed via configOption");
                                        *ctx.provider.write() = new_provider;
                                    }
                                    // Model switch → invalidate cached LLM instances
                                    {
                                        let sid = req.session_id.0.to_string();
                                        let mut sessions = ctx.sessions.write();
                                        if let Some(s) = sessions.get_mut(&sid) {
                                            s.agent_pool.lock().invalidate();
                                        }
                                    }
                                }
                                "thinking_effort" => {
                                    apply_thinking_effort(&ctx.peri_config, v);
                                    tracing::info!(effort = %v, "Thinking effort changed via configOption");
                                }
                                "agent_kernel" => {
                                    if let Err(error) = set_stdio_kernel(&ctx, req.session_id.0.as_ref(), v).await {
                                        let _ = responder.respond_with_error(error);
                                        return Ok(());
                                    }
                                }
                                subagent_profile::CONFIG_ID => {
                                    if let Err(error) = set_stdio_subagent_profile(&ctx, req.session_id.0.as_ref(), v) {
                                        let _ = responder.respond_with_error(
                                            agent_client_protocol::Error::invalid_params().data(error),
                                        );
                                        return Ok(());
                                    }
                                }
                                _ => {
                                    tracing::debug!(config_id = %config_id, "Unknown config option");
                                }
                            }
                        }
                        agent_client_protocol_schema::SessionConfigOptionValue::Boolean { value: _ } => {
                            tracing::debug!(config_id = %config_id, "Boolean config option not handled");
                        }
                        _ => {
                            tracing::debug!(config_id = %config_id, "Unknown config option value type");
                        }
                    }
                    if matches!(config_id, "model" | "thinking_effort") {
                        persist_stdio_session_snapshot(&ctx, req.session_id.0.as_ref()).await;
                    }
                    let config_options = stdio_config_options(&ctx, req.session_id.0.as_ref());
                    let notif = SessionNotification::new(
                        req.session_id.clone(),
                        SessionUpdate::ConfigOptionUpdate(ConfigOptionUpdate::new(config_options.clone())),
                    );
                    let _ = cx.send_notification(notif);
                    responder.respond(SetSessionConfigOptionResponse::new(config_options))
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/cancel ──
        .on_receive_notification(
            {
                let ctx = ctx_clone.clone();
                async move |notif: RoutedCancelNotification, _cx| {
                    let params = serde_json::to_value(&notif).unwrap_or_default();
                    let sid: &str = &notif.notification.session_id.0;
                    let sessions = ctx.sessions.read();
                    if let Some(s) = sessions.get(sid) {
                        if let Some(target) = cc_acp::session::subagent_protocol::target_thread_id(&params) {
                            if let Err(error) = cc_acp::session::subagent_protocol::cancel_target(&s.background_registry, target) {
                                tracing::warn!(%error, target, "Child cancellation failed");
                            }
                            return Ok(());
                        }
                        if let Some(ref token) = s.cancel_token {
                            token.cancel();
                            tracing::info!(session_id = %sid, "Cancel requested");
                        }
                    }
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_notification!(),
        )
        // ── session/close ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: CloseSessionRequest, responder, _cx: ConnectionTo<Client>| {
                    let sid = req.session_id.0.to_string();
                    let mut sessions = ctx.sessions.write();
                    if let Some(s) = sessions.remove(&sid) {
                        s.background_registry.cancel_all();
                        if let Some(ref token) = s.cancel_token {
                            token.cancel();
                        }
                        tracing::info!(session_id = %sid, "Session closed");
                    }
                    let _ = responder.respond(CloseSessionResponse::new());
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/resume ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: ResumeSessionRequest, responder, _cx: ConnectionTo<Client>| {
                    let sid = req.session_id.0.to_string();
                    match resume_session(&ctx, &sid).await {
                        Ok(()) => {
                            ctx.set_t3_mcp(&sid, &req.mcp_servers);
                            let _ = responder.respond(ResumeSessionResponse::new());
                        }
                        Err(error) => {
                            let _ = responder.respond_with_error(error);
                        }
                    }
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/load ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: LoadSessionRequest, responder, cx: ConnectionTo<Client>| {
                    let sid = req.session_id.0.to_string();
                    let meta = match ctx.thread_store.load_meta(&sid).await {
                        Ok(meta) => meta,
                        Err(error) => {
                            let _ = responder.respond_with_error(agent_client_protocol::Error::invalid_params()
                                .data(format!("session not found: {sid}: {error}")));
                            return Ok(());
                        }
                    };
                    if let Some(id) = meta.kernel_id.as_deref() {
                        if let Err(error) = cc_agent::kernel::Kernel::try_from_id(id) {
                            let _ = responder.respond_with_error(agent_client_protocol::Error::invalid_params().data(error.to_string()));
                            return Ok(());
                        }
                    }
                    let cwd = meta.cwd;
                    let cwd_for_skills = cwd.clone();

                    // 重复 load 沿用已冻结的数据，避免重新读取指引或重建记忆入口。
                    let needs_frozen = ctx.sessions.read().get(&sid).is_none_or(|session| session.frozen.is_none());
                    let frozen_data = needs_frozen.then(|| {
                        let frozen_date = chrono::Local::now().format("%Y-%m-%d").to_string();
                        let mut frozen = cc_acp::session::frozen::build_frozen_session_data(
                            &cwd,
                            stdio_project_config(&ctx, &cwd).config,
                            &ctx.plugin_skill_dirs,
                            &ctx.plugin_agent_dirs,
                            &frozen_date,
                            cc_acp::session::frozen::rule_model_from(&ctx.provider.read()),
                        );
                        if let Some(kernel_id) = meta.kernel_id.clone() {
                            frozen.kernel_id = Some(kernel_id);
                        }
                        frozen
                    });

                    // Load history from ThreadStore via dispatch function
                    let history = dispatch::load_session_messages(
                        ctx.thread_store.as_ref(),
                        &sid,
                    ).await;

                    // 规范要求：Agent 必须在响应 session/load 之前，用 session/update
                    // 通知把整个会话回放给 Client。顺序不能颠倒。
                    replay_history(&cx, &req.session_id, &history);

                    // Insert into sessions if not already present
                    {
                        let mut sessions = ctx.sessions.write();
                        if let Some(s) = sessions.get_mut(&sid) {
                            if s.history.is_empty() {
                                s.history = history;
                            }
                            if s.frozen.is_none() {
                                s.frozen = frozen_data;
                            }
                        } else {
                            sessions.insert(
                                sid.clone(),
                                SessionInfo {
                                    session_id: sid.clone(),
                                    thread_id: sid.clone(),
                                    session_cwd: cc_agent::session_cwd::new_session_cwd(&cwd),
                                    cwd,
                                    history,
                                    cancel_token: None,
                                    background_registry: Arc::default(),
                                    frozen: frozen_data,
                                    agent_pool: Arc::default(),
                                prompt_lock: Arc::default(),
                                background_results: None,
                                },
                            );
                        }
                    }

                    ctx.set_t3_mcp(&sid, &req.mcp_servers);
                    let modes = build_mode_state(&ctx.permission_mode);
                    let models = {
                        let p = ctx.provider.read();
                        let c = ctx.peri_config.read();
                        build_model_state(&p, &c)
                    };
                    let config_options = stdio_config_options(&ctx, &sid);
                    let resp = LoadSessionResponse::new()
                        .modes(modes)
                        .models(models)
                        .config_options(config_options);
                    let _ = responder.respond(resp);

                    // Scan skills for AvailableCommands notification
                    let skill_dirs = cc_middlewares::SkillsMiddleware::resolve_dirs_static(
                        &cwd_for_skills,
                        &ctx.plugin_skill_dirs,
                    );
                    let skills = cc_middlewares::skills::list_skills(&skill_dirs);
                    let cmds = dispatch::build_available_commands(&skills);
                    let ac_notif = SessionNotification::new(
                        SessionId::new(&*sid),
                        SessionUpdate::AvailableCommandsUpdate(AvailableCommandsUpdate::new(cmds)),
                    );
                    let _ = cx.send_notification(ac_notif);
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/fork ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: ForkSessionRequest, responder, _cx: ConnectionTo<Client>| {
                    let source_id = req.session_id.0.to_string();
                    let cwd_str = req.cwd.to_string_lossy().to_string();

                    // Get source history
                    let source_history = {
                        let sessions = ctx.sessions.read();
                        sessions.get(&source_id)
                            .map(|s| s.history.clone())
                            .ok_or_else(|| String::from("source session not found"))
                    };
                    let source_history = match source_history {
                        Ok(h) => h,
                        Err(e) => {
                            tracing::warn!(session_id = %source_id, error = %e, "session/fork: source session not found");
                            let _ = responder.respond_with_error(
                                agent_client_protocol::Error::invalid_params()
                                    .data(format!("source session not found: {source_id}")),
                            );
                            return Ok(());
                        }
                    };

                    if source_history.is_empty() {
                        let _ = responder.respond_with_error(
                            agent_client_protocol::Error::invalid_params()
                                .data(format!("source session has no history: {source_id}")),
                        );
                        return Ok(());
                    }

                    let frozen_date = chrono::Local::now().format("%Y-%m-%d").to_string();
                    let mut frozen_data = cc_acp::session::frozen::build_frozen_session_data(
                        &cwd_str, stdio_project_config(&ctx, &cwd_str).config,
                        &ctx.plugin_skill_dirs, &ctx.plugin_agent_dirs, &frozen_date,
                        cc_acp::session::frozen::rule_model_from(&ctx.provider.read()),
                    );
                    let mut source_kernel_id = ctx.sessions.read().get(&source_id)
                        .and_then(|session| session.frozen.as_ref())
                        .and_then(|frozen| frozen.kernel_id.clone());
                    if source_kernel_id.is_none() {
                        source_kernel_id = ctx.thread_store.load_meta(&source_id).await
                            .map_err(|error| agent_client_protocol::Error::invalid_params().data(error.to_string()))?.kernel_id;
                    }
                    if let Some(id) = source_kernel_id {
                        frozen_data.kernel_id = Some(id);
                    }
                    // Persist the effective kernel in the same create as the fork.
                    let (new_thread_id, copied_history) = match dispatch::session_fork::fork_session_with_kernel(
                        ctx.thread_store.as_ref(),
                        &source_id,
                        &source_history,
                        &cwd_str,
                        frozen_data.kernel_id.clone(),
                    ).await {
                        Ok((id, msgs)) => (id, msgs),
                        Err(e) => {
                            tracing::error!(error = %e, "session/fork: fork failed");
                            let _ = responder.respond_with_error(
                                agent_client_protocol::Error::internal_error()
                                    .data(format!("fork failed: {e}")),
                            );
                            return Ok(());
                        }
                    };

                    // Insert new session
                    let new_session_id = new_thread_id.clone();
                    persist_stdio_snapshot(&ctx, &new_session_id, &cwd_str).await;
                    {
                        let mut sessions = ctx.sessions.write();
                        sessions.insert(
                            new_session_id.clone(),
                            SessionInfo {
                                session_id: new_session_id.clone(),
                                thread_id: new_thread_id.clone(),
                                session_cwd: cc_agent::session_cwd::new_session_cwd(&cwd_str),
                                cwd: cwd_str,
                                history: copied_history,
                                cancel_token: None,
                                background_registry: Arc::default(),
                                frozen: Some(frozen_data),
                                agent_pool: Arc::default(),
                                prompt_lock: Arc::default(),
                                background_results: None,
                            },
                        );
                    }

                    ctx.set_t3_mcp(&new_session_id, &req.mcp_servers);
                    let resp = ForkSessionResponse::new(SessionId::new(new_session_id));
                    let _ = responder.respond(resp);
                    Ok(())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        // ── session/update_config (custom extension) ──
        .on_receive_request(
            {
                let ctx = ctx_clone.clone();
                async move |req: agent_client_protocol::UntypedMessage, responder, cx: ConnectionTo<Client>| {
                    if req.method() == "session/kernel" {
                        let id = req.params().get("sessionId").and_then(|value| value.as_str()).unwrap_or("");
                        let cwd = req.params().get("cwd").and_then(|value| value.as_str()).unwrap_or(".");
                        let status = stdio_kernel_status(&ctx, id, cwd)?;
                        let _ = responder.respond(status);
                        return Ok(agent_client_protocol::Handled::Yes);
                    }
                    if req.method() != "session/update_config" {
                        return Ok(agent_client_protocol::Handled::No {
                            message: (req, responder),
                            retry: false,
                        });
                    }

                    let session_id = req.params()
                        .get("sessionId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let config_val = req.params().get("config").cloned().unwrap_or_default();

                    let new_cfg: cc_tui::config::PeriConfig =
                        serde_json::from_value(config_val)
                            .map_err(|e| agent_client_protocol::Error::invalid_request()
                                .data(format!("Invalid config: {e}")))?;

                    // Validate providers
                    if new_cfg.config.providers.is_empty() {
                        return Err(agent_client_protocol::Error::invalid_request()
                            .data("providers cannot be empty"));
                    }
                    let active_pid = new_cfg.config.active_provider_id.as_str();
                    if !active_pid.is_empty()
                        && !new_cfg.config.providers.iter().any(|p| p.id == active_pid)
                    {
                        return Err(agent_client_protocol::Error::invalid_request()
                            .data(format!("active_provider_id '{active_pid}' not found")));
                    }

                    let _guard = ctx.config_update_lock.lock().await;
                    cc_acp::session::kernel::persist_switch(
                        ctx.thread_store.as_ref(), &session_id, &new_cfg, &ctx.config_path,
                    ).await.map_err(|error| agent_client_protocol::Error::internal_error().data(error.to_string()))?;
                    *ctx.peri_config.write() = new_cfg.clone();
                    publish_stdio_kernel(&ctx, &session_id,
                        cc_agent::kernel::Kernel::from_config(new_cfg.config.agent_kernel.as_deref()));

                    if let Some(p) = cc_tui::app::agent::LlmProvider::from_config(&new_cfg) {
                        tracing::info!(model = %p.model_name(), "Provider updated via session/update_config");
                        *ctx.provider.write() = p;
                    }

                    // Model switch → invalidate cached LLM instances
                    if !session_id.is_empty() {
                        let mut sessions = ctx.sessions.write();
                        if let Some(s) = sessions.get_mut(&session_id) {
                            s.agent_pool.lock().invalidate();
                        }
                    }

                    let config_options = stdio_config_options(&ctx, &session_id);
                    let notif = SessionNotification::new(
                        SessionId::new(&*session_id),
                        SessionUpdate::ConfigOptionUpdate(ConfigOptionUpdate::new(config_options.clone())),
                    );
                    let _ = cx.send_notification(notif);
                    let resp = serde_json::to_value(SetSessionConfigOptionResponse::new(config_options))
                        .map_err(|e| agent_client_protocol::Error::internal_error()
                            .data(format!("Serialize failed: {e}")))?;
                    let _ = responder.respond(resp);
                    Ok(agent_client_protocol::Handled::Yes)
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_to(
            Stdio::new().with_debug({
                let ctx_for_cancel = ctx_clone.clone();
                move |line: &str, _direction: agent_client_protocol_tokio::LineDirection| {
                    if line.trim() == r#"{"type":"cancel"}"# {
                        let guard = ctx_for_cancel.sessions.read();
                        for (sid, s) in guard.iter() {
                            if let Some(ref token) = s.cancel_token {
                                token.cancel();
                                tracing::info!(session_id = %sid, "Cancelled via type:cancel");
                            }
                        }
                    }
                }
            }),
        )
        .await
        .map_err(|e| anyhow::anyhow!("ACP error: {e}"))
}

// ─── ACP 内容转换 / 历史回放辅助函数 ────────────────────────────────────────

/// 将 ACP `session/prompt` 的内容块转换为 peri 内部消息内容。
///
/// 规范基线要求 Agent 至少支持 `Text` 与 `ResourceLink`；`Image` 由
/// `promptCapabilities.image` 声明。未声明能力的类型返回错误而不是静默丢弃——
/// 静默丢弃会让「只带一个 resource link 的 prompt」退化成空消息。
fn prompt_content_from_acp(blocks: &[AcpBlock]) -> Result<MessageContent, String> {
    if blocks.is_empty() {
        return Ok(MessageContent::text(""));
    }

    let mut converted = Vec::with_capacity(blocks.len());
    for block in blocks {
        match block {
            AcpBlock::Text(t) => converted.push(PeriContentBlock::text(t.text.as_str())),
            AcpBlock::Image(img) => {
                converted.push(PeriContentBlock::image_base64(&img.mime_type, &img.data))
            }
            AcpBlock::ResourceLink(link) => {
                converted.push(PeriContentBlock::text(render_resource_link(link)))
            }
            AcpBlock::Resource(res) => {
                converted.push(PeriContentBlock::text(render_embedded_resource(res)))
            }
            AcpBlock::Audio(_) => {
                return Err(
                    "audio content block is not supported (promptCapabilities.audio is false)"
                        .to_string(),
                )
            }
            // ContentBlock 是 #[non_exhaustive]，未来新增类型同样显式报错
            other => return Err(format!("unsupported content block: {other:?}")),
        }
    }
    Ok(MessageContent::Blocks(converted))
}

/// 把 `ResourceLink` 渲染成引用文本，交由 agent 用 Read 工具自行取内容。
fn render_resource_link(link: &agent_client_protocol::schema::ResourceLink) -> String {
    let label = link.title.as_deref().unwrap_or(link.name.as_str());
    match link.mime_type.as_deref() {
        Some(mime) => format!("@{label} ({mime}, {})", link.uri),
        None => format!("@{label} ({})", link.uri),
    }
}

/// 把内嵌资源渲染成文本：文本资源直接内联，二进制资源只保留引用与类型说明。
fn render_embedded_resource(res: &agent_client_protocol::schema::EmbeddedResource) -> String {
    use agent_client_protocol::schema::EmbeddedResourceResource as Res;
    match &res.resource {
        Res::TextResourceContents(t) => format!("@{} (embedded)\n{}", t.uri, t.text),
        Res::BlobResourceContents(b) => {
            format!(
                "@{} (embedded binary omitted, base64 {} chars)",
                b.uri,
                b.blob.len()
            )
        }
        // EmbeddedResourceResource 是 #[non_exhaustive]
        other => format!("[embedded resource omitted: {other:?}]"),
    }
}

/// 把 ThreadStore 中的历史消息回放为 `session/update` 通知。
///
/// 规范要求 `session/load` 在响应之前把整个会话回放给 Client
/// （`/protocol/v1/session-setup#loading-a-session`）。
fn replay_history(cx: &ConnectionTo<Client>, session_id: &AcpSessionId, history: &[BaseMessage]) {
    for message in history {
        for update in history_message_updates(message) {
            let notif = SessionNotification::new(session_id.clone(), update);
            if let Err(e) = cx.send_notification(notif) {
                tracing::warn!(error = %e, "session/load: aborted history replay");
                return;
            }
        }
    }
}

/// 单条历史消息 → `session/update` 列表。
///
/// System 消息是内部提示词状态，不回放；图片/文档块不回放（文本足以恢复上下文语义）。
fn history_message_updates(message: &BaseMessage) -> Vec<SessionUpdate> {
    let mut updates: Vec<SessionUpdate> = Vec::new();
    match message {
        BaseMessage::Human { .. } => {
            for block in message.content_blocks() {
                if let PeriContentBlock::Text { text } = block {
                    if text.is_empty() {
                        continue;
                    }
                    updates.push(SessionUpdate::UserMessageChunk(ContentChunk::new(
                        AcpBlock::Text(TextContent::new(text.to_string())),
                    )));
                }
            }
        }
        BaseMessage::Ai { tool_calls, .. } => {
            // content 里的 ToolUse block 与 tool_calls 字段可能指向同一次调用，
            // 用 id 去重，避免回放出重复的工具卡片。
            let mut seen: Vec<String> = Vec::new();
            for block in message.content_blocks() {
                match block {
                    PeriContentBlock::Text { text } => {
                        if text.is_empty() {
                            continue;
                        }
                        updates.push(SessionUpdate::AgentMessageChunk(ContentChunk::new(
                            AcpBlock::Text(TextContent::new(text.to_string())),
                        )));
                    }
                    PeriContentBlock::Reasoning { text, .. } => {
                        updates.push(SessionUpdate::AgentThoughtChunk(ContentChunk::new(
                            AcpBlock::Text(TextContent::new(text)),
                        )));
                    }
                    PeriContentBlock::ToolUse { id, name, input } => {
                        seen.push(id.clone());
                        updates.push(SessionUpdate::ToolCall(history_tool_call(
                            &id, &name, &input,
                        )));
                    }
                    _ => {}
                }
            }
            for call in tool_calls {
                if seen.contains(&call.id) {
                    continue;
                }
                updates.push(SessionUpdate::ToolCall(history_tool_call(
                    &call.id,
                    &call.name,
                    &call.arguments,
                )));
            }
        }
        BaseMessage::Tool {
            tool_call_id,
            content,
            is_error,
            ..
        } => {
            updates.push(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                tool_call_id.clone(),
                ToolCallUpdateFields::new()
                    .status(if *is_error {
                        ToolCallStatus::Failed
                    } else {
                        ToolCallStatus::Completed
                    })
                    .raw_output(Some(serde_json::Value::String(content.text_content()))),
            )));
        }
        BaseMessage::System { .. } => {}
    }
    updates
}

/// 历史工具调用 → `ToolCall`。回放的一定是已结束的调用，故状态取 `Completed`
/// （`kind` 留空，由 Client 按标题推断）。
fn history_tool_call(id: &str, name: &str, input: &serde_json::Value) -> ToolCall {
    ToolCall::new(id.to_string(), name.to_string())
        .status(ToolCallStatus::Completed)
        .raw_input(Some(input.clone()))
}

#[cfg(test)]
#[path = "acp_stdio_test.rs"]
mod tests;

#[cfg(test)]
#[path = "acp_stdio_resume_test.rs"]
mod resume_tests;
