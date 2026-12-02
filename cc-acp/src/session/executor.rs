//! Shared prompt execution logic.
//!
//! Provides [`execute_prompt`] which encapsulates the common agent execution
//! pipeline used by both TUI (via [`TransportEventSink`]) and stdio (via
//! [`StdioEventSink`]) paths.
//!
//! Compact 由 CompactMiddleware（before_model 钩子）在 ReAct 循环内原地处理，
//! 不再需要外层 loop + resubmit。

use std::sync::Arc;

use cc_agent::{
    agent::{
        events::{AgentEvent as ExecutorEvent, AgentEventHandler},
        state::AgentState,
        token::ContextBudget,
        AgentCancellationToken, State,
    },
    error::AgentError,
    interaction::{ChannelState, UserInteractionBroker},
    messages::{BaseMessage, ContentBlock, MessageContent, MessageId},
};
use tokio::sync::oneshot;
use tracing::{debug, error};

use crate::{
    agent::builder::{self, AcpAgentConfig},
    langfuse::{LangfuseSession, LangfuseTracer},
    prompt::PromptFeatures,
    provider::LlmProvider,
    session::{
        agent_pool::AgentPool,
        agent_runtime::{AgentRuntime, CancelPolicy},
        event_sink::EventSink,
        SessionManager,
    },
};

/// High-level reason why prompt execution stopped, used to derive ACP `StopReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptStopReason {
    /// Normal completion — the agent finished its turn.
    EndTurn,
    /// The user cancelled via `session/cancel`.
    Cancelled,
    /// The agent reached the maximum number of iterations.
    MaxTurnRequests,
}

/// Result of prompt execution.
pub struct PromptResult {
    /// Updated message history after execution.
    pub messages: Vec<BaseMessage>,
    /// Whether execution succeeded.
    pub ok: bool,
    /// Agent-side failure message when `ok` is false (None on success).
    pub failure: Option<String>,
    /// Why the prompt execution stopped.
    pub stop_reason: PromptStopReason,
    /// Recall items collected during execution (for next turn injection).
    pub recall_items: Vec<String>,
}

/// 事件泵 handler：把 executor 事件转发到 pump 通道。
///
/// #369：声明 `wants_llm_call_payload` = Langfuse 是否启用。
/// Langfuse 是 `LlmCallStart.messages`/`tools` 载荷的唯一消费者
/// （TUI 与 ACP mapper 均丢弃该事件）；Langfuse 未启用时 executor
/// 跳过每轮 LLM 调用的整个消息历史全量深拷贝。
struct PumpHandler {
    tx: Arc<std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedSender<ExecutorEvent>>>>,
    langfuse_enabled: bool,
}

impl AgentEventHandler for PumpHandler {
    fn on_event(&self, event: ExecutorEvent) {
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(event);
        }
    }

    fn wants_llm_call_payload(&self) -> bool {
        self.langfuse_enabled
    }
}

/// Session-scoped frozen data that locks system prompt stability.
///
/// Populated at session creation time by `session/new`, passed through to
/// every turn's agent build to guarantee the system prompt never changes
/// within a session.
#[derive(Clone)]
pub struct FrozenSessionData {
    /// Full system prompt string built at session creation.
    pub system_prompt: String,
    /// Frozen **rendered** instruction set injected as a single System message
    /// (merged candidates + dedup + provenance + limits). Some("") = frozen empty snapshot;
    /// None = legacy caller that has not captured instructions.
    /// 这是注入上下文的唯一指引来源。
    ///
    /// 注：Jev 规则提炼用的「项目级 / 个人级」两段文本来自 `frozen.rs` 的局部变量
    /// （`read_frozen_content`），**不**经由本结构体转发，故此处不再冗余保存 CLAUDE.md 原文。
    pub instructions: Option<String>,
    /// Frozen Jev rules loader, which lazily distils safety rules from CLAUDE.md.
    /// 惰性：只有门第一次真的判定时才调用模型。
    pub jev_rule_loader: Option<Arc<cc_middlewares::hitl::jev::JevRuleLoader>>,
    /// Frozen skills summary string, None if no skills.
    pub skill_summary: Option<String>,
    /// Session creation date in YYYY-MM-DD format.
    pub date: String,
    /// Whether cwd was a git repo at session creation time.
    pub is_git_repo: bool,
    /// Session creation language preference (e.g. "zh-CN", "en").
    /// None = auto-detect from user input (no explicit instruction).
    pub language: Option<String>,
    /// 兼容字段：由系统提示词的同一次读取派生，带 200 行/25KB 截断与 provenance。
    /// Some("") 表示已冻结为空；宿主不再将此字段作为另一条 System 消息注入。
    pub memory_entrypoint: Option<String>,
    /// 自动记忆存储目录路径（物理已确保存在）。
    pub memory_dir: Option<String>,
    /// 会话创建时的内核 id；resume 时据此还原，不读全局配置。
    /// None = 旧会话（缺字段），回退全局配置并记 warn。
    pub kernel_id: Option<String>,
    /// The selected native profile for ACP hosts that can configure a child session.
    pub subagent_profile: Option<Arc<super::subagent_profile::SubagentProfile>>,
}

/// 从冻结数据与全局配置解析会话内核（建会话 / 每轮执行 / show 共用唯一入口）。
///
/// 优先用冻结的 kernel_id：resume / 切换后提示词与工具表必须来自同一个 Kernel。
/// 只有旧会话缺字段时才回退全局配置。
pub fn resolve_kernel(
    frozen: Option<&FrozenSessionData>,
    peri_config: &crate::provider::PeriConfig,
) -> Result<cc_agent::kernel::Kernel, cc_agent::kernel::UnknownKernel> {
    match frozen.and_then(|f| f.kernel_id.as_deref()) {
        Some(id) => cc_agent::kernel::Kernel::try_from_id(id),
        None => {
            tracing::warn!("会话缺少 kernel_id，回退全局配置");
            Ok(cc_agent::kernel::Kernel::from_config(
                peri_config.config.agent_kernel.as_deref(),
            ))
        }
    }
}

/// Shared agent execution pipeline with auto-compact support.
///
/// This function encapsulates steps 2-7 of the prompt execution flow:
/// 1. Create event channel + cancel token
/// 2. Build agent via [`crate::prompt::build_system_prompt_for_kernel`] + [`builder::build_agent_with_embedded_memory`]
/// 3. Spawn background event pump using the provided [`EventSink`]
/// 4. Execute agent
/// 5. Auto-compact handled by CompactMiddleware (before_model hook)
/// 6. Wait for pump to drain
/// 7. Return updated messages
///
/// The caller is responsible for:
/// - Session management (storing/retrieving cwd, history, cancel_token)
/// - Choosing the broker (HITL/AskUser handler)
/// - Providing the correct `EventSink` implementation
#[allow(clippy::too_many_arguments)]
pub async fn execute_prompt(
    provider: &LlmProvider,
    peri_config: Arc<crate::provider::PeriConfig>,
    cwd: &str,
    content: MessageContent,
    frozen: Option<FrozenSessionData>,
    history: Vec<BaseMessage>,
    incoming_recalls: Vec<String>,
    is_empty_history: bool,
    permission_mode: Arc<cc_middlewares::prelude::SharedPermissionMode>,
    approval_memory: Arc<cc_middlewares::hitl::ApprovalMemory>,
    event_sink: Arc<dyn EventSink>,
    cancel: AgentCancellationToken,
    broker: Arc<dyn UserInteractionBroker>,
    // Shell 执行器（注入 BashTool，支持 Ctrl+B 后台化）。
    // None = 使用默认 InlineShellExecutor（保持原 cmd.output() 同步行为）。
    shell_executor: Option<Arc<dyn cc_agent::shell::ShellExecutor>>,
    plugin_skill_dirs: Vec<std::path::PathBuf>,
    plugin_agent_dirs: Vec<std::path::PathBuf>,
    hook_groups: Vec<Vec<cc_middlewares::hooks::RegisteredHook>>,
    cron_scheduler: Option<Arc<parking_lot::Mutex<cc_middlewares::cron::CronScheduler>>>,
    session_id: String,
    mcp_pool: Option<Arc<cc_middlewares::mcp::McpClientPool>>,
    channel_state: Option<Arc<ChannelState>>,
    tool_search_index: Arc<cc_middlewares::tool_search::ToolSearchIndex>,
    shared_tools: Arc<
        parking_lot::RwLock<std::collections::HashMap<String, Arc<dyn cc_agent::tools::BaseTool>>>,
    >,
    lsp_servers: Vec<cc_lsp::config::LspServerConfig>,
    langfuse_session: Option<Arc<LangfuseSession>>,
    pool: Arc<parking_lot::Mutex<AgentPool>>,
    thread_store: Option<Arc<dyn cc_agent::thread::ThreadStore>>,
    thread_id: Option<String>,
    session_manager: Option<SessionManager>,
    bg_results: Vec<cc_agent::agent::events::BackgroundTaskResult>,
    steering: Option<cc_agent::agent::steering::SteeringQueue>,
    background_registry: Option<Arc<cc_middlewares::BackgroundTaskRegistry>>,
) -> PromptResult {
    let _steering_guard = steering.as_ref().map(|queue| queue.close_on_drop());
    let peri_config = Arc::new(crate::provider::store::load_for_session(
        std::path::Path::new(cwd), &peri_config,
    ).unwrap_or_else(|error| {
        tracing::warn!(%error, %cwd, "Failed to load project settings; retaining session settings");
        peri_config.as_ref().clone()
    }));
    let kernel = match resolve_kernel(frozen.as_ref(), &peri_config) {
        Ok(kernel) => kernel,
        Err(error) => {
            let message = format!("{error}，请显式切换到可用内核：cc / dsh / pi");
            event_sink
                .push_event(
                    &session_id,
                    &ExecutorEvent::AgentExecutionFailed {
                        message: message.clone(),
                    },
                    0,
                )
                .await;
            event_sink.push_done(&session_id).await;
            return PromptResult {
                messages: history,
                ok: false,
                failure: Some(message),
                stop_reason: PromptStopReason::EndTurn,
                recall_items: incoming_recalls,
            };
        }
    };
    let project_provider = LlmProvider::from_config(&peri_config);
    let provider = project_provider.as_ref().unwrap_or(provider);
    let hook_groups = super::project_context::project_hook_groups(hook_groups, cwd);
    let subagent_profile = frozen
        .as_ref()
        .and_then(|data| data.subagent_profile.clone());
    // 只有启动项目能沿用调用方的池，其余项目按 cwd 共享独立池（TUI 面板亦使用它）。
    let is_startup_project = std::env::current_dir()
        .ok()
        .and_then(|path| std::fs::canonicalize(path).ok())
        .is_some_and(|startup| {
            std::fs::canonicalize(cwd)
                .ok()
                .is_some_and(|target| target == startup)
        });
    let mcp_pool = if is_startup_project || mcp_pool.is_none() {
        mcp_pool
    } else {
        Some(super::project_context::project_mcp_pool(cwd, None).0)
    };
    let (mcp_pool, tool_search_index, shared_tools) = {
        let mut pool = pool.lock();
        let resources =
            pool.project_tools
                .get_or_insert_with(|| super::agent_pool::ProjectToolResources {
                    cwd: cwd.to_string(),
                    mcp_pool: mcp_pool.clone(),
                    index: if is_startup_project {
                        tool_search_index
                    } else {
                        Arc::default()
                    },
                    tools: if is_startup_project {
                        shared_tools
                    } else {
                        Arc::default()
                    },
                });
        if resources.cwd != cwd {
            *resources = super::agent_pool::ProjectToolResources {
                cwd: cwd.to_string(),
                mcp_pool,
                index: Arc::default(),
                tools: Arc::default(),
            };
        }
        (
            resources.mcp_pool.clone(),
            resources.index.clone(),
            resources.tools.clone(),
        )
    };
    // 两种 transport 共用此处，根会话的运行状态不能只由 TUI 写入。
    let runtime_thread = thread_store.as_ref().zip(thread_id.as_ref());
    if let Some((store, id)) = runtime_thread {
        persist_runtime_start(store.as_ref(), id, provider, cwd).await;
    }
    // Inject synthetic AgentResult tool_use + tool_result messages when bg_results present
    let (history, mut content) = if !bg_results.is_empty() {
        inject_bg_result_messages(history, content, &bg_results)
    } else {
        (history, content)
    };

    // Compact config — computed early for command interception and agent building.
    let invoked_skills = pool.lock().invoked_skills.clone();
    invoked_skills.seed_from_messages(&history);
    let mut compact_config = peri_config.config.compact.clone().unwrap_or_default();
    compact_config.apply_env_overrides();
    let disable_compact = std::env::var("DISABLE_COMPACT").is_ok()
        || std::env::var("DISABLE_AUTO_COMPACT").is_ok()
        || !compact_config.auto_compact_enabled;

    // Compact model — reuse AgentPool cache if available, otherwise create fresh.
    let cached_llm = {
        let pool_guard = pool.lock();
        if pool_guard.has_valid_cache(provider) {
            pool_guard.get_cached_llm().cloned()
        } else {
            None
        }
    };
    let compact_model: Option<Arc<dyn cc_agent::llm::BaseModel>> = if disable_compact {
        None
    } else {
        cached_llm
            .as_ref()
            .map(|c| c.compact_model.clone())
            .or_else(|| Some(provider.clone().into_model().into()))
    };
    // Aux model — 非 compact 的辅助 LLM 命令（如 /recap）使用，不受 compact 开关影响。
    let aux_model: Option<Arc<dyn cc_agent::llm::BaseModel>> = Some(
        cached_llm
            .as_ref()
            .map(|c| c.compact_model.clone())
            .unwrap_or_else(|| provider.clone().into_model().into()),
    );

    // Command interception — check if content is a slash command before building agent.
    if let Some(text) = subagent_profile.is_none().then(|| content.text_content()) {
        if text.starts_with('/') && text.len() > 1 {
            let command_registry = crate::session::command::default_command_registry();
            if let Some((cmd, args)) = command_registry.find(&text) {
                if cmd.kind() == crate::session::command::CommandKind::Immediate {
                    tracing::debug!(
                        command = %cmd.name(),
                        history_len = history.len(),
                        "Immediate command intercepted"
                    );
                    let ctx = crate::session::command::CommandContext {
                        invoked_skills: invoked_skills.clone(),
                        session_id: session_id.clone(),
                        history: history.clone(),
                        cwd: cwd.to_string(),
                        peri_config: Arc::new(peri_config.as_ref().clone()),
                        compact_model: compact_model.clone(),
                        aux_model: aux_model.clone(),
                        event_sink: event_sink.clone(),
                        args: args.to_string(),
                        cancel_token: cancel.clone(),
                        thread_store: thread_store.clone(),
                        thread_id: thread_id.clone(),
                    };
                    let result = tokio::select! {
                        r = cmd.execute(ctx) => r,
                        _ = cancel.cancelled() => {
                            tracing::info!(session_id = %session_id, "Immediate command cancelled");
                            crate::session::command::CommandResult {
                                messages: history,
                                stop_reason: PromptStopReason::Cancelled,
                            }
                        }
                    };
                    // Immediate 命令跳过 agent event pump，必须手动发送 push_done
                    // 通知 TUI agent 执行完成，否则界面永久卡在 loading 状态。
                    if let Some((store, id)) = runtime_thread {
                        persist_runtime_end(store.as_ref(), id, true, result.stop_reason).await;
                        persist_runtime_snapshot(store.as_ref(), id, provider, cwd).await;
                    }
                    event_sink.push_done(&session_id).await;
                    return PromptResult {
                        messages: result.messages,
                        ok: true,
                        failure: None,
                        stop_reason: result.stop_reason,
                        recall_items: Vec::new(),
                    };
                }
                // Passthrough: 调用命令 execute() 转换 content，然后 fall through 到 agent 管线
                if cmd.kind() == crate::session::command::CommandKind::Passthrough {
                    tracing::debug!(
                        command = %cmd.name(),
                        "Passthrough command intercepted, transforming content"
                    );
                    let ctx = crate::session::command::CommandContext {
                        invoked_skills: invoked_skills.clone(),
                        session_id: session_id.clone(),
                        history: history.clone(),
                        cwd: cwd.to_string(),
                        peri_config: Arc::new(peri_config.as_ref().clone()),
                        compact_model: compact_model.clone(),
                        aux_model: aux_model.clone(),
                        event_sink: event_sink.clone(),
                        args: args.to_string(),
                        cancel_token: cancel.clone(),
                        thread_store: thread_store.clone(),
                        thread_id: thread_id.clone(),
                    };
                    let result = cmd.execute(ctx).await;
                    if let Some(msg) = result.messages.into_iter().next() {
                        content = msg.message_content().clone();
                    }
                }
                // Transform/其他 → fall through to normal agent flow
            }
        }
    }

    let trace_input = content.text_content();
    let agent_input = if incoming_recalls.is_empty() {
        cc_agent::agent::react::AgentInput::blocks(content)
    } else {
        use cc_agent::messages::ContentBlock;
        let reminder_text = format!(
            "<system-reminder>\n{}\n</system-reminder>",
            incoming_recalls.join("\n")
        );
        let mut blocks = content.content_blocks();
        blocks.push(ContentBlock::text(reminder_text));
        cc_agent::agent::react::AgentInput::blocks(MessageContent::blocks(blocks))
    };

    // Context budget (computed once, uses compact_config from above)
    let context_window = provider.context_window();
    let context_1m = peri_config.config.context_1m.unwrap_or(false);
    let effective_context_window = if context_1m {
        1_000_000
    } else {
        context_window
    };
    let budget = ContextBudget::new(effective_context_window)
        .with_auto_compact_threshold(compact_config.auto_compact_threshold)
        .with_warning_threshold(compact_config.micro_compact_threshold);

    // Event channel (lives for entire execute_prompt lifetime)
    let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel::<ExecutorEvent>();
    let event_tx = Arc::new(std::sync::Mutex::new(Some(event_tx)));

    // Main event pump
    let sink = event_sink;
    let bg_sink = Arc::clone(&sink);
    let sid = session_id.clone();
    let (pump_done_tx, pump_done_rx) = oneshot::channel();
    let (pump_stop_tx, mut pump_stop_rx) = oneshot::channel();
    let pump_cw = effective_context_window;

    // Langfuse per-turn tracer
    let langfuse_tracer = langfuse_session
        .as_ref()
        .map(|s| parking_lot::Mutex::new(LangfuseTracer::new(Arc::clone(s), session_id.clone())));
    // #369：tracer 将被 move 进下方 pump task，先捕获「Langfuse 是否启用」，
    // 供 event_handler 声明是否需要 LlmCallStart 载荷。
    let langfuse_enabled = langfuse_tracer.is_some();
    if langfuse_tracer.is_some() {
        debug!(session_id = %session_id, "Langfuse tracer created for turn");
    }

    let provider_display_name = provider.display_name().to_string();

    tokio::spawn(async move {
        // Start Langfuse trace
        if let Some(ref tracer) = langfuse_tracer {
            tracer.lock().on_trace_start(&trace_input);
        }

        while let Some(exec_event) = next_pump_event(&mut event_rx, &mut pump_stop_rx).await {
            // Langfuse tracing
            if let Some(ref tracer) = langfuse_tracer {
                match &exec_event {
                    ExecutorEvent::LlmCallStart {
                        step,
                        messages,
                        tools,
                    } => {
                        tracer.lock().on_llm_start(*step, messages, tools);
                    }
                    ExecutorEvent::LlmCallEnd {
                        step,
                        model,
                        output,
                        usage,
                        stop_reason: _,
                    } => {
                        tracer.lock().on_llm_end(
                            *step,
                            model,
                            &provider_display_name,
                            output,
                            usage.as_ref(),
                        );
                    }
                    ExecutorEvent::ToolStart {
                        tool_call_id,
                        name,
                        input,
                        ..
                    } => {
                        tracer.lock().on_tool_start(tool_call_id, name, input);
                    }
                    ExecutorEvent::ToolEnd {
                        tool_call_id,
                        output,
                        is_error,
                        ..
                    } => {
                        tracer.lock().on_tool_end(tool_call_id, output, *is_error);
                    }
                    ExecutorEvent::TextChunk { chunk, .. } => {
                        tracer.lock().on_text_chunk(chunk);
                    }
                    ExecutorEvent::LlmRetrying {
                        attempt,
                        max_attempts,
                        delay_ms,
                        error,
                    } => {
                        tracer
                            .lock()
                            .on_llm_retrying(*attempt, *max_attempts, *delay_ms, error);
                    }
                    ExecutorEvent::CompactStarted { .. } => {
                        tracer.lock().on_compact_start();
                    }
                    ExecutorEvent::CompactCompleted {
                        summary,
                        files,
                        skills,
                        micro_cleared,
                        ..
                    } => {
                        tracer.lock().on_compact_end(
                            summary,
                            files.len(),
                            skills.len(),
                            *micro_cleared,
                            false,
                            "",
                        );
                    }
                    ExecutorEvent::CompactError { message } => {
                        tracer.lock().on_compact_end("", 0, 0, 0, true, message);
                    }
                    _ => {}
                }
            }

            sink.push_event(&sid, &exec_event, pump_cw).await;
        }

        // End Langfuse trace and flush
        let langfuse_flush = if let Some(tracer) = langfuse_tracer {
            let handle = tracer.into_inner().on_trace_end(None);
            Some(handle)
        } else {
            None
        };

        sink.push_done(&sid).await;

        // Signal pump completion BEFORE Langfuse flush.
        // Langfuse is telemetry — it must never block the execution pipeline.
        // Without this, a slow/unreachable Langfuse API blocks pump_done_tx,
        // which blocks wait_for_pump(), which blocks execute_prompt() from
        // returning, which holds the prompt_lock and prevents the next prompt
        // from starting. Ctrl+C can't recover because the new prompt's cancel
        // token hasn't been created yet (still waiting on the lock).
        let _ = pump_done_tx.send(());

        // Langfuse flush: fire-and-forget. The spawned task runs independently;
        // worst-case it blocks for ~150s (HTTP 30s × 3 retries + backoff) then
        // logs warnings. The pump has already signaled completion above, so this
        // never blocks the execution pipeline.
        drop(langfuse_flush);
    });

    // 单次 Agent 执行（compact 由 CompactMiddleware 在循环内处理）
    let event_handler: Arc<dyn AgentEventHandler> = Arc::new(PumpHandler {
        tx: event_tx.clone(),
        // #369：仅 Langfuse 启用时需要 LlmCallStart 的 messages/tools 载荷
        langfuse_enabled,
    });

    let language = frozen
        .as_ref()
        .and_then(|f| f.language.clone())
        .or_else(|| peri_config.config.language.clone());

    let (system_prompt, frozen_instructions, frozen_skill_summary, frozen_date, frozen_jev_rules) =
        if let Some(ref f) = frozen {
            // 使用 session 创建时冻结的数据，跳过重建
            (
                super::frozen::system_prompt_for_kernel(f, kernel, cwd, &plugin_agent_dirs),
                f.instructions.clone(),
                f.skill_summary.clone(),
                Some(f.date.clone()),
                f.jev_rule_loader.clone(),
            )
        } else {
            // Legacy: per-turn rebuild（子 Agent 等场景未提供 frozen 数据时使用）
            let features = PromptFeatures::detect();
            let sp = crate::prompt::build_system_prompt_for_kernel(
                None,
                cwd,
                features,
                &plugin_agent_dirs,
                None,
                language.as_deref(),
                kernel,
            );
            (sp, None, None, None, None)
        };

    // Build register/deregister closures for SubAgentMiddleware
    let register_runtime = session_manager.clone().map(|sm| {
        let sid = session_id.clone();
        Arc::new(
            move |thread_id: String, cancel_token: AgentCancellationToken, policy: String| {
                if let Some(mut session) = sm.get_session_mut(&sid) {
                    let runtime =
                        AgentRuntime::new(thread_id.clone(), CancelPolicy::from_str(&policy));
                    // Store the provided cancel_token so external cancellation works
                    let rt = AgentRuntime {
                        thread_id,
                        cancel_token,
                        cancel_policy: runtime.cancel_policy,
                        status: runtime.status,
                    };
                    session.active_agents.insert(rt.thread_id.clone(), rt);
                }
            },
        ) as crate::agent::builder::RegisterRuntimeFn
    });
    let deregister_runtime = session_manager.clone().map(|sm| {
        let sid = session_id.clone();
        Arc::new(move |thread_id: &str| {
            if let Some(mut session) = sm.get_session_mut(&sid) {
                session.active_agents.remove(thread_id);
            }
        }) as crate::agent::builder::DeregisterRuntimeFn
    });

    let (agent_output, new_cache) = builder::build_agent_with_embedded_memory(
        AcpAgentConfig {
            provider: provider.clone(),
            cwd: cwd.to_string(),
            system_prompt,
            kernel,
            frozen_instructions,
            frozen_memory_entrypoint: None,
            frozen_skill_summary,
            frozen_date,
            jev_rule_loader: frozen_jev_rules,
            event_handler,
            cancel: cancel.clone(),
            permission_mode: permission_mode.clone(),
            approval_memory: approval_memory.clone(),
            peri_config: Arc::new(peri_config.as_ref().clone()),
            cron_scheduler: cron_scheduler.clone(),
            agent_overrides: None,
            preload_skills: Vec::new(),
            session_id: Some(session_id.clone()),
            broker: broker.clone(),
            shell_executor: shell_executor.as_ref().map(|executor| {
                Arc::new(cc_agent::shell::SessionShellExecutor::new(
                    Arc::clone(executor),
                    session_id.clone(),
                )) as Arc<dyn cc_agent::shell::ShellExecutor>
            }),
            plugin_skill_dirs: plugin_skill_dirs.clone(),
            plugin_agent_dirs: plugin_agent_dirs.clone(),
            hook_groups: hook_groups.clone(),
            hook_session_start: is_empty_history,
            mcp_pool: mcp_pool.clone(),
            channel_state: channel_state.clone(),
            tool_search_index: tool_search_index.clone(),
            shared_tools: shared_tools.clone(),
            child_handler_factory: None,
            lsp_servers: lsp_servers.clone(),
            compact_config: if disable_compact {
                None
            } else {
                Some(compact_config)
            },
            compact_budget: if disable_compact { None } else { Some(budget) },
            compact_model, // already Option<Arc<dyn BaseModel>> from pool/fresh logic
            compact_event_tx: Some(event_tx.clone()),
            hook_event_tx: Some(event_tx.clone()),
            thread_store: thread_store.clone(),
            parent_thread_id: thread_id.clone(),
            register_runtime,
            deregister_runtime,
            background_registry,
            subagent_profile: subagent_profile.clone(),
        },
        cached_llm.as_ref(),
        &pool,
    );

    // Store updated cache back into pool
    if let Some(cache) = new_cache {
        pool.lock().store_llm(cache);
    }

    // Phase 2: bg event pump — starts before executor runs so events arrive
    // promptly even for tasks completing mid-execution. Outlives executor;
    // exits when all bg spawn closures finish and drop their senders.
    {
        let mut bg_event_rx = agent_output.bg_event_rx;
        let bg_session_id = session_id.clone();
        let bg_cw = effective_context_window;
        tokio::spawn(async move {
            let mut bg_event_count: u64 = 0;
            while let Some(bg_event) = bg_event_rx.recv().await {
                bg_event_count += 1;
                if matches!(&bg_event, ExecutorEvent::BackgroundTaskCompleted(_)) {
                    tracing::info!(
                        count = bg_event_count,
                        "[bg-diag] bg-event-pump: received BackgroundTaskCompleted"
                    );
                }
                bg_sink.push_event(&bg_session_id, &bg_event, bg_cw).await;
            }
            tracing::info!(
                total_bg_events = bg_event_count,
                "[bg-diag] bg-event-pump: channel closed, exiting"
            );
        });
    }

    // 转发 todo 更新为 ExecutorEvent::TodoUpdate
    let mut todo_rx = agent_output.todo_rx;
    let tx_for_todo = event_tx.clone();
    tokio::spawn(async move {
        while let Some(todos) = todo_rx.recv().await {
            let entries: Vec<cc_agent::agent::events::TodoEntry> = todos
                .into_iter()
                .map(|t| cc_agent::agent::events::TodoEntry {
                    content: t.content,
                    active_form: t.active_form,
                    status: match t.status {
                        cc_middlewares::tools::todo::TodoStatus::Pending => {
                            cc_agent::agent::events::TodoStatus::Pending
                        }
                        cc_middlewares::tools::todo::TodoStatus::InProgress => {
                            cc_agent::agent::events::TodoStatus::InProgress
                        }
                        cc_middlewares::tools::todo::TodoStatus::Completed => {
                            cc_agent::agent::events::TodoStatus::Completed
                        }
                    },
                })
                .collect();
            if let Some(tx) = tx_for_todo.lock().unwrap().as_ref() {
                let _ = tx.send(ExecutorEvent::TodoUpdate(entries));
            }
        }
    });

    // Execute agent
    let mut agent_state = AgentState::with_messages(cwd.to_string(), history);
    let agent_executor = match steering {
        Some(queue) => agent_output.executor.with_steering(queue),
        None => agent_output.executor,
    };
    let profile_hooks = subagent_profile.as_ref().map(|profile| {
        let hooks: Vec<_> = hook_groups.iter().flatten().cloned().collect();
        let sender = event_tx.lock().unwrap().clone();
        (profile, hooks, sender)
    });
    if let Some((profile, hooks, sender)) = &profile_hooks {
        cc_middlewares::subagent::fire_subagent_lifecycle_hooks_static(
            hooks,
            cc_middlewares::hooks::types::HookEvent::SubagentStart,
            cwd,
            &session_id,
            &profile.id,
            None,
            sender.clone(),
        )
        .await;
    }
    let result = agent_executor
        .execute(agent_input.clone(), &mut agent_state, Some(cancel.clone()))
        .await;
    drop(agent_executor);
    if let Some((profile, hooks, sender)) = profile_hooks {
        cc_middlewares::subagent::fire_subagent_lifecycle_hooks_static(
            &hooks,
            cc_middlewares::hooks::types::HookEvent::SubagentStop,
            cwd,
            &session_id,
            &profile.id,
            result.as_ref().ok().map(|output| output.text.as_str()),
            sender,
        )
        .await;
    }

    let failure = result.as_ref().err().map(|e| e.to_string());
    let ok = failure.is_none();
    if let Some(message) = &failure {
        error!(session_id = %session_id, error = %message, "Agent execution failed");
        if let Some(tx) = event_tx.lock().unwrap().as_ref() {
            let _ = tx.send(ExecutorEvent::AgentExecutionFailed {
                message: message.clone(),
            });
        }
    }

    let stop_reason = if cancel.is_cancelled() {
        PromptStopReason::Cancelled
    } else if matches!(&result, Err(AgentError::MaxIterationsExceeded(_))) {
        PromptStopReason::MaxTurnRequests
    } else if matches!(&result, Err(AgentError::Interrupted)) {
        PromptStopReason::Cancelled
    } else {
        PromptStopReason::EndTurn
    };

    // Cancel cascade children when this agent is cancelled
    if stop_reason == PromptStopReason::Cancelled {
        if let Some(ref sm) = session_manager {
            if let Some(session) = sm.get_session(&session_id) {
                session.cancel_cascade_children();
            }
        }
    }

    if let Some((store, id)) = runtime_thread {
        persist_runtime_end(store.as_ref(), id, ok, stop_reason).await;
        persist_runtime_snapshot(store.as_ref(), id, provider, cwd).await;
    }
    close_channel(&event_tx);
    // 缓存工具仍可能持有 HookRuntime 的 sender；结束不应依赖所有克隆被释放。
    let _ = pump_stop_tx.send(());
    wait_for_pump(pump_done_rx, &session_id).await;

    let recall_items = agent_state.drain_recall();
    PromptResult {
        messages: agent_state.into_messages(),
        ok,
        failure,
        stop_reason,
        recall_items,
    }
}

async fn persist_runtime_start(
    store: &dyn cc_agent::thread::ThreadStore,
    id: &str,
    provider: &LlmProvider,
    cwd: &str,
) {
    let id = id.to_string();
    if let Err(error) = store.update_thread_status(&id, "active").await {
        tracing::warn!(thread_id = %id, %error, "Failed to persist running thread status");
    }
    persist_runtime_snapshot(store, &id, provider, cwd).await;
}

/// 会话创建或模型设置变化时也可更新详情快照，不改变线程运行状态。
pub async fn persist_runtime_snapshot(
    store: &dyn cc_agent::thread::ThreadStore,
    id: &str,
    provider: &LlmProvider,
    cwd: &str,
) {
    let id = id.to_string();
    let mut branch_command = cc_middlewares::process::shell_command(
        "git",
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
    );
    branch_command.current_dir(cwd);
    tracing::debug!(thread_id = %id, cwd, "Probing branch for runtime snapshot");
    let branch_started = std::time::Instant::now();
    let branch = cc_middlewares::process::output_with_input_timeout(
        branch_command,
        b"",
        std::time::Duration::from_secs(2),
    )
    .await
    .ok()
    .filter(|output| output.status.success())
    .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
    .filter(|branch| !branch.is_empty());
    tracing::debug!(
        thread_id = %id,
        branch = branch.as_deref().unwrap_or(""),
        elapsed_ms = branch_started.elapsed().as_millis(),
        "Finished branch probe for runtime snapshot"
    );
    let reasoning_effort = match provider {
        LlmProvider::OpenAi { thinking, .. } | LlmProvider::Anthropic { thinking, .. } => thinking
            .as_ref()
            .filter(|value| value.enabled)
            .map(|value| value.effort.clone()),
    };
    if let Err(error) = store
        .update_runtime_snapshot(
            &id,
            Some(provider.model_name().to_string()),
            reasoning_effort,
            branch,
        )
        .await
    {
        tracing::warn!(thread_id = %id, %error, "Failed to persist thread runtime snapshot");
    }
}

async fn persist_runtime_end(
    store: &dyn cc_agent::thread::ThreadStore,
    id: &str,
    ok: bool,
    stop_reason: PromptStopReason,
) {
    let status = if stop_reason == PromptStopReason::Cancelled {
        "cancelled"
    } else if ok {
        "done"
    } else {
        "error"
    };
    if let Err(error) = store.update_thread_status(&id.to_string(), status).await {
        tracing::warn!(thread_id = %id, %error, "Failed to persist terminal thread status");
    }
}

fn close_channel(
    event_tx: &Arc<std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedSender<ExecutorEvent>>>>,
) {
    let mut tx_guard = event_tx.lock().unwrap();
    *tx_guard = None;
}

/// 收到执行结束信号后拒绝迟到事件，但完整排空已入队事件，再由事件泵发送 Done。
async fn next_pump_event(
    event_rx: &mut tokio::sync::mpsc::UnboundedReceiver<ExecutorEvent>,
    pump_stop_rx: &mut oneshot::Receiver<()>,
) -> Option<ExecutorEvent> {
    tokio::select! {
        biased;
        _ = pump_stop_rx, if !event_rx.is_closed() => {
            event_rx.close();
            event_rx.recv().await
        }
        event = event_rx.recv() => event,
    }
}

async fn wait_for_pump(pump_done_rx: oneshot::Receiver<()>, session_id: &str) {
    match tokio::time::timeout(std::time::Duration::from_secs(10), pump_done_rx).await {
        Ok(Ok(())) => debug!(session_id, "Event pump done"),
        Ok(Err(_)) => error!(session_id, "Event pump done channel closed unexpectedly"),
        Err(_) => error!(
            session_id,
            "Event pump timed out (10s) before sending completion"
        ),
    }
}

/// 判断该后台结果是否已由 executor 的 `drain_notifications` 以 Human 通知写入历史。
///
/// 通知文本由 [`BackgroundTaskResult::to_notification`] 生成，本函数复用其
/// [`BackgroundTaskResult::notification_prefix`] 作为判据，共享同一份事实来源——
/// 两处各写一份字面量时，一方改措辞会让守卫静默失配，导致已完成的后台结果被重复
/// 注入上下文（#613 回归）。命中即说明该结果已在上下文里出现过，续接时不得再以
/// 合成 tool_result 重复注入。
fn is_bg_result_delivered(
    history: &[BaseMessage],
    result: &cc_agent::agent::events::BackgroundTaskResult,
) -> bool {
    let prefix = result.notification_prefix();
    history.iter().any(|message| {
        matches!(message, BaseMessage::Human { .. }) && message.content().starts_with(&prefix)
    })
}

/// Inject synthetic AgentResult tool_use + tool_result messages into the conversation history.
///
/// When background agents complete, the TUI sends a `prompt_with_bg_results` request.
/// This function prepends synthetic messages to the history so the LLM sees them as
/// prior tool calls and results:
///
/// ```text
/// history (prepended):
///   AI: [ToolUse(AgentResult, task_id=xxx), ToolUse(AgentResult, task_id=yyy)]
///   Tool: [tool_result for xxx]
///   Tool: [tool_result for yyy]
/// ```
///
/// Returns modified history with synthetic messages prepended.
fn inject_bg_result_messages(
    mut history: Vec<BaseMessage>,
    user_content: MessageContent,
    bg_results: &[cc_agent::agent::events::BackgroundTaskResult],
) -> (Vec<BaseMessage>, MessageContent) {
    // Build tool_use blocks (one per bg result) and collect ID mappings
    let mut tool_use_blocks = Vec::new();
    let mut tool_result_data: Vec<(String, &cc_agent::agent::events::BackgroundTaskResult)> =
        Vec::new();

    for result in bg_results {
        // 运行期间完成的任务已由 executor 的 drain_notifications 以 Human 写入 history，
        // 这里再注入一遍会让同一份 output 在上下文里出现两次（#613）。
        if is_bg_result_delivered(&history, result) {
            tracing::debug!(
                task_id = %result.task_id,
                "background result already delivered by drain_notifications, skip synthetic injection"
            );
            continue;
        }
        let tool_use_id = MessageId::new().as_uuid().to_string();
        tool_use_blocks.push(ContentBlock::ToolUse {
            id: tool_use_id.clone(),
            name: "AgentResult".to_string(),
            input: serde_json::json!({
                "task_id": result.task_id,
            }),
        });
        tool_result_data.push((tool_use_id, result));
    }

    // 全部结果都已在 history 中（由 drain_notifications 注入）时，不写空的工具调用消息。
    if tool_use_blocks.is_empty() {
        return (history, user_content);
    }

    // 1. AI message with tool_use blocks
    let ai_msg = BaseMessage::ai_from_blocks(tool_use_blocks);
    history.push(ai_msg);

    // 2. One tool_result message per bg result
    for (tool_use_id, result) in tool_result_data {
        let result_text = result.to_notification();
        let tool_msg = if result.success {
            BaseMessage::tool_result(&tool_use_id, result_text)
        } else {
            BaseMessage::tool_error(&tool_use_id, result_text)
        };
        history.push(tool_msg);
    }

    (history, user_content)
}

#[cfg(test)]
#[path = "executor_test.rs"]
mod tests;
