//! Event mapping from ExecutorEvent to ACP SessionUpdate and peri/agent_event routing.
//!
//! Produces [`MappedEvent`] structs with three categories:
//! - **Category ①** (Enriched SessionUpdate): TextChunk, AiReasoning, ToolPending, ToolStart, ToolOutput, ToolEnd, TodoUpdate,
//!   LlmCallEnd(usage) → `updates` only, `forward_to_tui: false`
//! - **Category ③** (TUI-only): StateSnapshot, Subagent*, Compact*, ContextWarning, LlmRetrying, etc.
//!   → `forward_to_tui: true` only
//! - **Filtered**: MessageAdded, LlmCallStart, LlmCallEnd(usage:None)
//!   → empty

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use agent_client_protocol::schema::{
    ContentBlock, ContentChunk, Diff, Plan, PlanEntry, PlanEntryPriority, PlanEntryStatus,
    SessionUpdate, TextContent, ToolCall, ToolCallContent, ToolCallLocation, ToolCallStatus,
    ToolCallUpdate, ToolCallUpdateFields, ToolKind, UsageUpdate,
};
use cc_agent::agent::events::AgentEvent as ExecutorEvent;

/// Result of mapping a single [`ExecutorEvent`].
///
/// Each ExecutorEvent produces zero or more `MappedEvent`s carrying:
/// - `updates`: standard ACP [`SessionUpdate`] list (for IDE/stdio clients)
/// - `forward_to_tui`: whether the event should also be sent via `peri/agent_event`
/// - `source_agent_id`: SubAgent routing hint
#[derive(Debug)]
pub struct MappedEvent {
    pub updates: Vec<SessionUpdate>,
    pub forward_to_tui: bool,
    pub source_agent_id: Option<String>,
}

impl MappedEvent {
    /// Category ①: full SessionUpdate, no TUI forwarding.
    pub fn standard(updates: Vec<SessionUpdate>) -> Self {
        Self {
            updates,
            forward_to_tui: false,
            source_agent_id: None,
        }
    }

    /// Category ① with source_agent_id extracted from the event.
    pub fn standard_with_src(updates: Vec<SessionUpdate>, source_agent_id: Option<String>) -> Self {
        Self {
            updates,
            forward_to_tui: false,
            source_agent_id,
        }
    }

    /// Category ③: TUI-only, no SessionUpdate.
    pub fn tui_only() -> Self {
        Self {
            updates: vec![],
            forward_to_tui: true,
            source_agent_id: None,
        }
    }

    /// Category ②: both SessionUpdate and TUI forwarding.
    pub fn both(updates: Vec<SessionUpdate>) -> Self {
        Self {
            updates,
            forward_to_tui: true,
            source_agent_id: None,
        }
    }

    /// Filtered: no output at all.
    pub fn none() -> Self {
        Self {
            updates: vec![],
            forward_to_tui: false,
            source_agent_id: None,
        }
    }
}

/// 将 ExecutorEvent 映射为 [`MappedEvent`] 列表。
///
/// `context_window` 是当前模型的上下文窗口大小（tokens），用于填充 UsageUpdate.size。
pub fn map_event(event: &ExecutorEvent, context_window: u32) -> Vec<MappedEvent> {
    match event {
        ExecutorEvent::SubagentEvent {
            source_agent_id,
            event,
        } => {
            let mut mapped = map_event(event, context_window);
            for entry in &mut mapped {
                // Nested agents keep their innermost routing identity.
                if entry.source_agent_id.is_none() {
                    entry.source_agent_id = Some(source_agent_id.clone());
                }
            }
            mapped
        }
        // ── Category ①: Full SessionUpdate ─────────────────────────────────────────
        ExecutorEvent::TextChunk {
            chunk,
            source_agent_id,
            ..
        } => {
            vec![MappedEvent::standard_with_src(
                vec![SessionUpdate::AgentMessageChunk(ContentChunk::new(
                    ContentBlock::Text(TextContent::new(chunk.clone())),
                ))],
                source_agent_id.clone(),
            )]
        }

        ExecutorEvent::AiReasoning(text) => {
            vec![MappedEvent::standard(vec![
                SessionUpdate::AgentThoughtChunk(ContentChunk::new(ContentBlock::Text(
                    TextContent::new(text.clone()),
                ))),
            ])]
        }

        ExecutorEvent::ToolPending {
            tool_call_id,
            name,
            input,
            source_agent_id,
            ..
        } => vec![MappedEvent::standard_with_src(
            vec![SessionUpdate::ToolCall(
                ToolCall::new(tool_call_id.clone(), name.clone())
                    .kind(infer_tool_kind(name))
                    .status(ToolCallStatus::Pending)
                    .raw_input(Some(input.clone()))
                    // Pending 是 schema 默认值，序列化时省略；标记用于区分旧无状态 Start。
                    .meta(serde_json::Map::from_iter([(
                        "peri".into(),
                        serde_json::json!({"toolPhase": "queued"}),
                    )])),
            )],
            source_agent_id.clone(),
        )],

        ExecutorEvent::ToolStart {
            tool_call_id,
            name,
            input,
            file_snapshot,
            source_agent_id,
            ..
        } => {
            let mut tool_call = ToolCall::new(tool_call_id.clone(), name.clone())
                .kind(infer_tool_kind(name))
                .status(ToolCallStatus::InProgress)
                .raw_input(Some(input.clone()));
            // 标准 ACP：`locations` 是客户端把该调用归属到某个文件的唯一依据。
            // 缺它时，T3 等客户端只能拿到 rawOutput 摘要文本，无法定位文件。
            if let Some(path) = file_change_path(name, input) {
                tool_call = tool_call
                    .locations(vec![ToolCallLocation::new(std::path::PathBuf::from(path))]);
            }
            if let Some(snapshot) = file_snapshot {
                tool_call = tool_call.meta(serde_json::Map::from_iter([(
                    "peri".into(),
                    serde_json::json!({"fileSnapshot": snapshot}),
                )]));
            }
            // 执行前快照 + 入参留档，`ToolEnd` 才能组装标准 ACP diff。
            remember_file_change(tool_call_id, name, input, file_snapshot.as_ref());
            vec![MappedEvent::standard_with_src(
                vec![SessionUpdate::ToolCall(tool_call)],
                source_agent_id.clone(),
            )]
        }

        ExecutorEvent::ToolOutput {
            tool_call_id,
            tail,
            total_lines,
            total_bytes,
            elapsed_ms,
            source_agent_id,
            ..
        } => vec![MappedEvent::standard_with_src(
            vec![SessionUpdate::ToolCallUpdate(
                ToolCallUpdate::new(tool_call_id.clone(), ToolCallUpdateFields::new()).meta(
                    serde_json::Map::from_iter([(
                        "peri".into(),
                        serde_json::json!({"toolOutput": {
                            "tail": tail,
                            "totalLines": total_lines,
                            "totalBytes": total_bytes,
                            "elapsedMs": elapsed_ms,
                        }}),
                    )]),
                ),
            )],
            source_agent_id.clone(),
        )],

        ExecutorEvent::ToolEnd {
            tool_call_id,
            name,
            output,
            is_error,
            source_agent_id,
            ..
        } => {
            let raw_output = match serde_json::from_str::<serde_json::Value>(output) {
                Ok(v) => Some(v),
                Err(_) => Some(serde_json::Value::String(output.clone())),
            };
            let mut fields = ToolCallUpdateFields::new()
                .title(name.clone())
                .status(if *is_error {
                    ToolCallStatus::Failed
                } else {
                    ToolCallStatus::Completed
                })
                .raw_output(raw_output);
            // 标准 ACP：文件改动必须以 `content: [{type: "diff", path, oldText, newText}]`
            // 下发，客户端（T3 / Zed）才能渲染真实代码差异；只发 raw_output 时客户端
            // 只看到 "Added 1 line to ..." 这类摘要文本，解析不出补丁。
            if let Some(content) = tool_end_diff_meta(tool_call_id) {
                fields = fields.content(Some(content));
            }
            vec![MappedEvent::standard_with_src(
                vec![SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                    tool_call_id.clone(),
                    fields,
                ))],
                source_agent_id.clone(),
            )]
        }

        ExecutorEvent::TodoUpdate(entries) => {
            let plan_entries: Vec<PlanEntry> = entries
                .iter()
                .map(|e| {
                    PlanEntry::new(
                        e.content.clone(),
                        PlanEntryPriority::Medium,
                        match e.status {
                            cc_agent::agent::events::TodoStatus::Pending => {
                                PlanEntryStatus::Pending
                            }
                            cc_agent::agent::events::TodoStatus::InProgress => {
                                PlanEntryStatus::InProgress
                            }
                            cc_agent::agent::events::TodoStatus::Completed => {
                                PlanEntryStatus::Completed
                            }
                        },
                    )
                })
                .collect();
            vec![MappedEvent::standard(vec![SessionUpdate::Plan(Plan::new(
                plan_entries,
            ))])]
        }

        ExecutorEvent::LlmCallEnd {
            usage: Some(u),
            model,
            stop_reason,
            ..
        } => {
            let mut meta = serde_json::Map::new();
            meta.insert("inputTokens".into(), serde_json::json!(u.input_tokens));
            meta.insert("outputTokens".into(), serde_json::json!(u.output_tokens));
            if let Some(v) = u.cache_creation_input_tokens {
                meta.insert("cacheCreationTokens".into(), serde_json::json!(v));
            }
            if let Some(v) = u.cache_read_input_tokens {
                meta.insert("cacheReadTokens".into(), serde_json::json!(v));
            }
            meta.insert("model".into(), serde_json::json!(model));
            if let Some(ref sr) = stop_reason {
                meta.insert("stopReason".into(), serde_json::json!(sr.to_string()));
            }

            vec![MappedEvent::standard(vec![SessionUpdate::UsageUpdate(
                UsageUpdate::new(
                    u64::from(u.input_tokens) + u64::from(u.output_tokens),
                    u64::from(context_window),
                )
                .meta(meta),
            )])]
        }

        // ── Category ③: TUI-only (no SessionUpdate) ──────────────────────────────
        ExecutorEvent::ContextWarning { .. }
        | ExecutorEvent::LlmRetrying { .. }
        | ExecutorEvent::SystemNotice { .. }
        | ExecutorEvent::StateSnapshot(_)
        | ExecutorEvent::SubagentStarted { .. }
        | ExecutorEvent::SubagentStopped { .. }
        | ExecutorEvent::SubagentProgress { .. }
        | ExecutorEvent::CompactStarted { .. }
        | ExecutorEvent::CompactCompleted { .. }
        | ExecutorEvent::CompactError { .. }
        | ExecutorEvent::HooksStarted { .. }
        | ExecutorEvent::HooksCompleted { .. }
        | ExecutorEvent::RewindCompleted { .. }
        | ExecutorEvent::RecapCompleted { .. }
        | ExecutorEvent::RecapError { .. }
        | ExecutorEvent::BackgroundTaskCompleted(_)
        | ExecutorEvent::LspDiagnostics { .. }
        | ExecutorEvent::AgentExecutionFailed { .. } => {
            vec![MappedEvent::tui_only()]
        }

        // ── Filtered: no output ───────────────────────────────────────────────────
        ExecutorEvent::MessageAdded(_)
        | ExecutorEvent::LlmCallStart { .. }
        | ExecutorEvent::LlmCallEnd { usage: None, .. } => {
            vec![MappedEvent::none()]
        }
    }
}

pub(crate) fn infer_tool_kind(name: &str) -> ToolKind {
    match name {
        "Read" => ToolKind::Read,
        "Write" | "Edit" => ToolKind::Edit,
        "Bash" => ToolKind::Execute,
        // Grep 的输出是 `path:line:text`，客户端按 file_search 解析成逐行结果。
        "Grep" => ToolKind::Search,
        // WebSearch 必须是 search 而不是 fetch：客户端在 search 分支才走
        // `acpBackendWebSearch`，把 query 渲染成查询词和来源；走 fetch 会把
        // query 当成结果 URL，画出指向搜索词的伪链接。
        "WebSearch" => ToolKind::Search,
        "WebFetch" => ToolKind::Fetch,
        // Glob 输出的是文件清单而非匹配行，任何"搜索结果"解析都会失败并退化成
        // 单条 preview；用 Other 让客户端按通用工具卡片原样展示更准确。
        // Agent/Task 同理落到 Other：客户端靠 `name` 识别子会话（见
        // session::subagent_protocol::inject_tool_name），不依赖 kind。
        _ => ToolKind::Other,
    }
}

/// 写类工具的入参路径（`file_path` 为主，兼容 `path`）。
///
/// 只有这三个工具会改动单个文件；其它工具返回 None，`locations` 保持为空。
pub(crate) fn file_change_path(name: &str, input: &serde_json::Value) -> Option<String> {
    if !matches!(name, "Write" | "Edit" | "MultiEdit") {
        return None;
    }
    ["file_path", "path"]
        .iter()
        .find_map(|key| input.get(*key).and_then(|v| v.as_str()))
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
}

/// `ToolStart` 记录的改动上下文，供 `ToolEnd` 组装标准 ACP diff 内容。
///
/// `ToolEnd` 事件本身只带工具名与结果文本，旧内容只能来自执行前采集的快照，
/// 因此在这里按 `tool_call_id` 暂存（单事件泵顺序处理，Start 必先于 End）。
struct FileChangeContext {
    name: String,
    input: serde_json::Value,
    old_text: Option<String>,
}

static FILE_CHANGE_CONTEXTS: LazyLock<Mutex<HashMap<String, FileChangeContext>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 记录写类工具的执行前快照；非写类工具不记录。
fn remember_file_change(
    tool_call_id: &str,
    name: &str,
    input: &serde_json::Value,
    file_snapshot: Option<&cc_agent::tools::FileSnapshot>,
) {
    let Some(_path) = file_change_path(name, input) else {
        return;
    };
    let context = FileChangeContext {
        name: name.to_string(),
        input: input.clone(),
        old_text: file_snapshot.and_then(|s| s.old_content.clone()),
    };
    // 同一 id 重复上报（重试）时后到者覆盖；上下文没有跨轮用途，无需保留历史。
    FILE_CHANGE_CONTEXTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(tool_call_id.to_string(), context);
}

/// 取出并清除某个工具调用记录的改动上下文。
fn take_file_change(tool_call_id: &str) -> Option<FileChangeContext> {
    FILE_CHANGE_CONTEXTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(tool_call_id)
}

/// 按 ACP 规范组装 `content: [{type: "diff", ...}]`。
///
/// 只在能确定改动时才返回：`oldText` 必须来自 `ToolStart` 快照（未知时不猜），
/// `newText` 优先取工具入参里的新内容，其次读磁盘上的当前内容。
fn file_change_content(context: FileChangeContext) -> Option<Vec<ToolCallContent>> {
    let path = file_change_path(&context.name, &context.input)?;
    let new_text = match context.name.as_str() {
        "Write" => context
            .input
            .get("content")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        // Edit 的 new_string 是片段而非全文，全文只能读落盘结果。
        _ => None,
    }
    .or_else(|| std::fs::read_to_string(&path).ok())?;
    // 新旧一致时没有可展示的差异，发出去只会变成空补丁。
    if context.old_text.as_deref() == Some(new_text.as_str()) {
        return None;
    }
    Some(vec![ToolCallContent::Diff(
        Diff::new(std::path::PathBuf::from(&path), new_text).old_text(context.old_text),
    )])
}

/// `ToolEnd` 场景：取出 `ToolStart` 记录的上下文并回填 diff 内容。
fn tool_end_diff_meta(tool_call_id: &str) -> Option<Vec<ToolCallContent>> {
    file_change_content(take_file_change(tool_call_id)?)
}

#[cfg(test)]
#[path = "mapper_test.rs"]
mod tests;
