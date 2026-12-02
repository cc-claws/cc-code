//! Shared child-thread extensions used by the in-process and stdio transports.

use agent_client_protocol::{JsonRpcNotification, JsonRpcRequest};
use cc_agent::agent::events::AgentEvent;
use cc_middlewares::BackgroundTaskRegistry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::transport::types::AcpError;

#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "session/update")]
#[serde(transparent)]
pub struct RoutedSessionNotification(pub Value);

#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "peri/subagent_lifecycle")]
#[serde(transparent)]
pub struct SubagentLifecycleNotification(pub Value);

#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "peri/agent_event")]
#[serde(transparent)]
pub struct PeriAgentNotification(pub Value);

#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "initialize", response = agent_client_protocol::schema::InitializeResponse)]
#[serde(transparent)]
pub struct RoutedInitializeRequest(pub Value);

/// Preserve extensions that the SDK's standard structs otherwise discard.
#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "session/prompt", response = agent_client_protocol::schema::PromptResponse)]
pub struct RoutedPromptRequest {
    #[serde(flatten)]
    pub request: agent_client_protocol::schema::PromptRequest,
    #[serde(rename = "targetThreadId", default)]
    pub target_thread_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "session/cancel")]
pub struct RoutedCancelNotification {
    #[serde(flatten)]
    pub notification: agent_client_protocol::schema::CancelNotification,
    #[serde(rename = "targetThreadId", default)]
    pub target_thread_id: Option<String>,
}

pub fn source_metadata(source_agent_id: &str) -> Value {
    json!({ "sourceAgentId": source_agent_id })
}

pub fn session_update_payload(
    session_id: &str,
    update: &agent_client_protocol::schema::SessionUpdate,
    source_agent_id: Option<&str>,
) -> Result<Value, serde_json::Error> {
    let mut payload = json!({ "sessionId": session_id, "update": serde_json::to_value(update)? });
    if let Some(obj) = payload.get_mut("update").and_then(Value::as_object_mut) {
        inject_tool_name(obj);
    }
    if let Some(source) = source_agent_id {
        payload["_peri"] = source_metadata(source);
    }
    Ok(payload)
}

/// 面向**外部 ACP 客户端**（T3 / Zed 等 stdio 场景）的 payload。
///
/// 与 [`session_update_payload`] 的唯一差别是多做一层形状归一：外部客户端按自己
/// 的解析规则读 `rawOutput` / `rawInput`，需要把我们的文本转成它们认识的结构。
/// **本地 TUI 不经过这里**——TUI 有自己的渲染逻辑，直接消费原始字段；在共用
/// 函数里改形状会让 TUI 把结构化对象当成结果显示出来。
pub fn client_session_update_payload(
    session_id: &str,
    update: &agent_client_protocol::schema::SessionUpdate,
    source_agent_id: Option<&str>,
) -> Result<Value, serde_json::Error> {
    let mut payload = session_update_payload(session_id, update, source_agent_id)?;
    if let Some(obj) = payload.get_mut("update").and_then(Value::as_object_mut) {
        normalize_tool_payload(obj);
    }
    Ok(payload)
}

/// 补发工具的**程序名** `name`。
///
/// ACP 的 `ToolCall.name` 是 spec 未定稿（UNSTABLE）的可选字段，我们依赖的
/// `agent-client-protocol-schema` 0.12 结构里没有它，序列化时不会出现；而客户端
/// 判断工具语义时读的正是它而不是 `title`。典型后果：T3 用
/// `tool.data.name === "Agent"` 识别子 agent，缺 `name` 就识别不出来，Agent 退化成
/// 普通工具卡片。`title` 在我们的映射里始终是工具名，直接复用它。
fn inject_tool_name(update: &mut serde_json::Map<String, Value>) {
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if kind != "tool_call" && kind != "tool_call_update" {
        return;
    }
    if update.contains_key("name") {
        return;
    }
    if let Some(title) = update.get("title").and_then(Value::as_str) {
        update.insert("name".to_string(), Value::String(title.to_string()));
    }
}

/// Lifecycle notifications have one authoritative route; never also send the raw event.
pub fn lifecycle_payload(session_id: &str, event: &AgentEvent) -> Option<Value> {
    let event = match event {
        AgentEvent::SubagentEvent { event, .. } => return lifecycle_payload(session_id, event),
        event => event,
    };
    let kind = match event {
        AgentEvent::SubagentStarted { .. } => "started",
        AgentEvent::SubagentProgress { .. } => "progress",
        AgentEvent::SubagentStopped { .. } => "stopped",
        _ => return None,
    };
    let serialized = serde_json::to_value(event).ok()?;
    let data = &serialized["value"];
    let mut payload = json!({
        "sessionId": session_id,
        "event": kind,
        "instanceId": data["instance_id"],
    });
    for (input, output) in [
        ("agent_name", "agentType"),
        ("task_preview", "taskPreview"),
        ("is_background", "isBackground"),
        ("timeout_secs", "timeoutSecs"),
        ("model", "model"),
        // 指令全文：TUI 详细模式（Ctrl+O）用它展开 Prompt 卡片。
        // 漏掉此项时卡片会静默退化为只有 task_preview，且不会有编译期错误。
        ("prompt", "prompt"),
        ("parent_tool_call_id", "parentToolCallId"),
        ("cwd", "cwd"),
        ("total_steps", "totalSteps"),
        ("elapsed_ms", "elapsedMs"),
        ("is_error", "isError"),
        ("result", "result"),
    ] {
        if let Some(value) = data.get(input) {
            payload[output] = value.clone();
        }
    }
    Some(payload)
}

pub fn target_thread_id(params: &Value) -> Option<&str> {
    params
        .get("targetThreadId")
        .or_else(|| params.pointer("/_meta/targetThreadId"))
        .or_else(|| params.pointer("/_meta/_peri/targetThreadId"))
        .and_then(Value::as_str)
}

pub fn enrich_lifecycle(payload: &mut Value, registry: Option<&BackgroundTaskRegistry>) {
    let Some(registry) = registry else {
        return;
    };
    let Some(id) = payload.get("instanceId").and_then(Value::as_str) else {
        return;
    };
    let Ok(snapshot) = registry.status(id) else {
        return;
    };
    payload["agentType"] = json!(snapshot.agent_name);
    payload["taskPreview"] = json!(snapshot.task_preview);
    payload["currentActivity"] = json!(snapshot.current_activity);
    payload["elapsedMs"] = json!(snapshot.elapsed_ms);
    payload["tokensUsed"] = json!(snapshot.tokens_used);
    payload["model"] = json!(snapshot.model);
    payload["timeoutSecs"] = json!(snapshot.timeout_secs);
    payload["status"] = serde_json::to_value(snapshot.status).unwrap_or_default()["type"].clone();
}

pub fn cancel_target(registry: &BackgroundTaskRegistry, target: &str) -> Result<(), AcpError> {
    if target == "*" {
        registry.cancel_all();
        Ok(())
    } else {
        registry
            .cancel(target)
            .map_err(|e| AcpError::new(-32602, e))
    }
}

pub fn enqueue_message(
    registry: &BackgroundTaskRegistry,
    params: &Value,
) -> Result<Value, AcpError> {
    let target = target_thread_id(params)
        .filter(|target| !target.is_empty() && *target != "*")
        .ok_or_else(|| AcpError::new(-32602, "missing targetThreadId"))?;
    let content = params
        .pointer("/message/content")
        .or_else(|| params.get("prompt"));
    let text = match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => {
            if blocks
                .iter()
                .any(|block| block.get("type").and_then(Value::as_str) != Some("text"))
            {
                return Err(AcpError::new(
                    -32602,
                    "child messages currently require text content",
                ));
            }
            blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => return Err(AcpError::new(-32602, "missing message content")),
    };
    if text.trim().is_empty() {
        return Err(AcpError::new(-32602, "message must not be empty"));
    }
    registry
        .send_message(target, &text)
        .map_err(|e| AcpError::new(-32602, e))?;
    Ok(json!({ "stopReason": "end_turn", "queued": true, "targetThreadId": target }))
}

#[cfg(test)]
#[path = "subagent_protocol_test.rs"]
mod tests;

/// 按工具类型把出站字段调整成客户端能解析的形状。
///
/// 只改 ACP 报文字段，工具本身对 TUI 的输出不受影响（TUI 走 `peri/agent_event`）。
fn normalize_tool_payload(update: &mut serde_json::Map<String, Value>) {
    let name = update
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    match name.as_str() {
        // 上下文行的 `path:12-: text` 不匹配客户端的任何行格式，会让整段结果解析失败、
        // 退化成纯文本；抹掉分隔符后与匹配行同形，客户端仍能拿到文件与行号。
        "Grep" => {
            if let Some(Value::String(text)) = update.get_mut("rawOutput") {
                *text = flatten_grep_context_lines(text);
            }
        }
        // 纯文本结果拿不到退出码，客户端只能显示一条无状态的命令卡片。
        // 转成 {type:"bash", output, exitCode} 后失败命令才有退出码徽标。
        "Bash" => {
            // 后台命令：客户端按 rawInput.variant 判断"这是持续运行的监控任务"，
            // 据此在后台工作面板里显示为 monitor 而不是一条已结束的命令。
            if let Some(Value::Object(input)) = update.get_mut("rawInput") {
                let background = input
                    .get("run_in_background")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if background {
                    input
                        .entry("variant".to_string())
                        .or_insert_with(|| json!("monitor"));
                }
            }
            let raw = update
                .get("rawOutput")
                .and_then(Value::as_str)
                .map(str::to_string);
            if let Some(text) = raw {
                let replacement = if text.trim_start().starts_with(BACKGROUND_START_TAG) {
                    // 任务刚启动、仍在运行：保持文本形态（不谎报 exitCode），
                    // 只把写给模型看的内部协议换成人类可读的摘要。
                    Value::String(summarize_background_start(&text))
                } else {
                    let (output, exit_code) = split_bash_output(&text);
                    json!({
                        "type": "bash",
                        "output": output,
                        "exitCode": exit_code,
                    })
                };
                *update.get_mut("rawOutput").expect("刚取过可变引用") = replacement;
            }
        }
        // 客户端只在 rawInput.variant 或 rawOutput.action 上识别"这是网搜"。
        // 补一个 variant，query 才会被当成查询词而不是结果 URL。
        "WebSearch" => {
            if let Some(Value::Object(input)) = update.get_mut("rawInput") {
                input
                    .entry("variant".to_string())
                    .or_insert_with(|| json!("web_search"));
            }
        }
        _ => {}
    }
}

/// 后台命令启动标记：由 `cc_tools::bash::format_background_task_started` 产出，
/// 面向模型（告诉它别重跑、去读输出文件）。客户端 UI 直接显示会是一坨协议文本。
const BACKGROUND_START_TAG: &str = "<background-task-started>";

/// 取出 `<tag>...</tag>` 之间的内容。
fn extract_tag<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(&text[start..end])
}

/// 把后台任务启动的 XML 摘要成几行可读文本。
///
/// 保留 command / task id / 输出路径三个客户端真正需要的信息，
/// 丢掉协议包裹，避免在 UI 里显示成一长串标签。
fn summarize_background_start(text: &str) -> String {
    let command = extract_tag(text, "command").unwrap_or("(unknown command)");
    let mut out = format!("Background task started: {command}");
    if let Some(task_id) = extract_tag(text, "task-id").filter(|v| !v.is_empty()) {
        out.push_str(&format!(
            "
Task id: {task_id}"
        ));
    }
    if let Some(output) = extract_tag(text, "output").filter(|v| !v.is_empty()) {
        out.push_str(&format!(
            "
Output: {output}"
        ));
    }
    out
}

/// 把 Grep 的上下文行 `path:12-: text` / `path:12+: text` 归一成 `path:12: text`。
fn flatten_grep_context_lines(text: &str) -> String {
    text.lines()
        .map(|line| {
            // 形如 `<path>:<line><sep>: <content>`，sep 为 '-' 或 '+'。
            let Some(idx) = line.rfind(": ") else {
                return line.to_string();
            };
            let (head, tail) = line.split_at(idx);
            let Some(stripped) = head.strip_suffix('-').or_else(|| head.strip_suffix('+')) else {
                return line.to_string();
            };
            // 冒号后必须是纯数字行号，避免误伤正文里恰好以 - / + 结尾的内容。
            let is_line_number = stripped
                .rsplit(':')
                .next()
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            if is_line_number {
                format!("{stripped}{tail}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 从 Bash 结果文本里拆出输出与退出码。
///
/// 约定来自 `cc_tools::bash::format_command_output`：非零时末尾追加
/// `[Exit code: N]`；零且无输出时整体是 `[Command completed with exit code N]`；
/// 其余情况视为成功。
fn split_bash_output(text: &str) -> (String, i32) {
    const MARKER: &str = "\n[Exit code: ";
    if let Some(pos) = text.rfind(MARKER) {
        if let Some(num) = text[pos + MARKER.len()..].strip_suffix(']') {
            if let Ok(code) = num.trim().parse::<i32>() {
                return (text[..pos].to_string(), code);
            }
        }
    }
    const EMPTY_MARKER: &str = "[Command completed with exit code ";
    if let Some(rest) = text.strip_prefix(EMPTY_MARKER) {
        if let Some(num) = rest.strip_suffix(']') {
            if let Ok(code) = num.trim().parse::<i32>() {
                return (String::new(), code);
            }
        }
    }
    (text.to_string(), 0)
}
