//! Event sink abstraction for ACP session event routing.
//!
//! Different frontends (TUI via MpscTransport, IDE via stdio SDK) route agent
//! execution events differently. [`EventSink`] abstracts this so the core
//! prompt execution logic can live in `cc-acp`.

use async_trait::async_trait;
use cc_agent::agent::events::AgentEvent as ExecutorEvent;
use serde_json::json;
use tracing::{debug, error};

use agent_client_protocol::schema::{ContentBlock, ContentChunk, TextContent};

use super::subagent_protocol::{
    enrich_lifecycle, lifecycle_payload, session_update_payload, PeriAgentNotification,
    RoutedSessionNotification, SubagentLifecycleNotification,
};
use crate::{event::map_event, transport::AcpTransport};

// Re-export SDK types used by StdioEventSink.
pub use agent_client_protocol::{
    schema::{SessionId as SdkSessionId, SessionNotification, SessionUpdate},
    Client, ConnectionTo,
};

/// Receives [`ExecutorEvent`]s produced during agent execution and routes them
/// to the appropriate transport.
#[async_trait]
pub trait EventSink: Send + Sync {
    /// Push a single executor event. Called from the background pump task.
    async fn push_event(&self, session_id: &str, event: &ExecutorEvent, context_window: u32);

    /// Signal that the agent execution stream has ended (no more events).
    async fn push_done(&self, session_id: &str);
}

// ── TUI transport-backed EventSink ──────────────────────────────────────────

/// [`EventSink`] backed by an [`AcpTransport`]. Sends two notification types:
/// - `session/update` — standard ACP SessionUpdate (with `_peri` metadata for TUI)
/// - `peri/agent_event` — raw serialized ExecutorEvent (for TUI-only events, categories ②③)
pub struct TransportEventSink {
    transport: std::sync::Arc<dyn AcpTransport>,
    background_registry: Option<std::sync::Arc<cc_middlewares::BackgroundTaskRegistry>>,
    session_cwd: Option<cc_agent::session_cwd::SessionCwd>,
    notified_cwd: tokio::sync::Mutex<String>,
}

impl TransportEventSink {
    pub fn new(transport: std::sync::Arc<dyn AcpTransport>) -> Self {
        Self {
            transport,
            background_registry: None,
            session_cwd: None,
            notified_cwd: tokio::sync::Mutex::new(String::new()),
        }
    }

    pub fn with_background_registry(
        mut self,
        registry: std::sync::Arc<cc_middlewares::BackgroundTaskRegistry>,
    ) -> Self {
        self.background_registry = Some(registry);
        self
    }

    /// 跟随运行中的会话目录，在工具结果到达 TUI 前通知状态栏。
    pub fn with_session_cwd(mut self, cwd: cc_agent::session_cwd::SessionCwd) -> Self {
        self.notified_cwd = tokio::sync::Mutex::new(cc_agent::session_cwd::current(&cwd));
        self.session_cwd = Some(cwd);
        self
    }

    async fn notify_cwd_changed(&self, session_id: &str) {
        let Some(cwd) = &self.session_cwd else {
            return;
        };
        // 主事件泵和后台事件泵共享 sink：比较与发送一起串行化，避免重复或倒序通知。
        let mut notified_cwd = self.notified_cwd.lock().await;
        let current_cwd = cc_agent::session_cwd::current(cwd);
        if *notified_cwd == current_cwd {
            return;
        }
        match self
            .transport
            .send_notification(
                "notifications/peri/cwd_changed",
                json!({
                    "sessionId": session_id,
                    "oldCwd": *notified_cwd,
                    "newCwd": current_cwd,
                }),
            )
            .await
        {
            Ok(()) => *notified_cwd = current_cwd,
            Err(error) => {
                error!(%session_id, %error, "EventSink: cwd_changed send failed");
            }
        }
    }
}

#[async_trait]
impl EventSink for TransportEventSink {
    async fn push_event(&self, session_id: &str, event: &ExecutorEvent, context_window: u32) {
        self.notify_cwd_changed(session_id).await;
        if let Some(mut payload) = lifecycle_payload(session_id, event) {
            enrich_lifecycle(&mut payload, self.background_registry.as_deref());
            let _ = self
                .transport
                .send_notification("peri/subagent_lifecycle", payload)
                .await;
            return;
        }
        let mapped = map_event(event, context_window);

        for m in mapped {
            // 1. session/update — standard ACP notifications
            for update in m.updates {
                let payload =
                    match session_update_payload(session_id, &update, m.source_agent_id.as_deref())
                    {
                        Ok(p) => p,
                        Err(e) => {
                            error!(error = %e, "EventSink: serialize SessionUpdate failed");
                            continue;
                        }
                    };
                let _ = self
                    .transport
                    .send_notification("session/update", payload)
                    .await;
            }

            // 2. peri/agent_event — TUI-specific events (categories ②③)
            if m.forward_to_tui {
                let event_json = match serde_json::to_string(event) {
                    Ok(s) => s,
                    Err(e) => {
                        error!(error = %e, "EventSink: serialize ExecutorEvent failed");
                        continue;
                    }
                };
                let agent_event_params = json!({
                    "sessionId": session_id,
                    "event_json": event_json,
                });
                if let Err(e) = self
                    .transport
                    .send_notification("peri/agent_event", agent_event_params)
                    .await
                {
                    error!(error = %e, "EventSink: send peri/agent_event failed");
                }
            }
        }
    }

    async fn push_done(&self, session_id: &str) {
        // 取消或错误路径可能没有 ToolEnd，结束前仍需同步已经切换的目录。
        self.notify_cwd_changed(session_id).await;
        debug!(session_id = %session_id, "EventSink: sending agent_event_done");
        if let Err(e) = self
            .transport
            .send_notification("peri/agent_event_done", json!({ "sessionId": session_id }))
            .await
        {
            error!(session_id = %session_id, error = %e, "EventSink: agent_event_done send failed")
        }
    }
}

// ── SDK-backed EventSink for stdio path ─────────────────────────────────────

/// [`EventSink`] backed by the SDK's [`ConnectionTo<Client>`].
///
/// Sends the same routed `session/update` and lifecycle extensions as TUI.
/// Used by the stdio `peri acp` mode
/// which communicates with external IDE clients via the agent-client-protocol SDK.
pub struct StdioEventSink {
    cx: ConnectionTo<Client>,
    session_id: SdkSessionId,
    background_results:
        Option<tokio::sync::mpsc::UnboundedSender<cc_agent::agent::events::BackgroundTaskResult>>,
    background_registry: Option<std::sync::Arc<cc_middlewares::BackgroundTaskRegistry>>,
    /// 子 agent 的流式正文按实例聚合，收尾时一次性发出。
    ///
    /// stdio 客户端拿不到 `_peri.sourceAgentId`，无法把 chunk 路由到独立子视口：
    /// 逐条下发会与主 agent 正文互相穿插，读起来断断续续；turn 结束后零散到达的
    /// chunk 还会被客户端当作「后台工作仍在推进」的证据，反复唤醒新轮次。
    child_streams: std::sync::Mutex<ChildStreamBuffer>,
}

impl StdioEventSink {
    pub fn new(cx: ConnectionTo<Client>, session_id: SdkSessionId) -> Self {
        Self {
            cx,
            session_id,
            background_results: None,
            background_registry: None,
            child_streams: std::sync::Mutex::new(ChildStreamBuffer::default()),
        }
    }

    pub fn with_background_results(
        mut self,
        sender: tokio::sync::mpsc::UnboundedSender<cc_agent::agent::events::BackgroundTaskResult>,
    ) -> Self {
        self.background_results = Some(sender);
        self
    }

    pub fn with_background_registry(
        mut self,
        registry: std::sync::Arc<cc_middlewares::BackgroundTaskRegistry>,
    ) -> Self {
        self.background_registry = Some(registry);
        self
    }

    /// Send an arbitrary `SessionUpdate` notification through the SDK connection.
    pub fn send_update(&self, update: SessionUpdate) {
        let notif = SessionNotification::new(self.session_id.clone(), update);
        if let Err(e) = self.cx.send_notification(notif) {
            error!(error = %e, "StdioEventSink: failed to send SessionUpdate");
        }
    }

    /// 子 agent 的流式正文先按实例攒起来，不下发。
    ///
    /// 只收 `AgentMessageChunk` 的文本；子 agent 的思考与工具调用对 stdio 客户端
    /// 没有来源归属，一并丢弃，避免污染主消息流。
    fn capture_child_updates(&self, agent_id: &str, updates: &[SessionUpdate]) {
        let mut buffer = self
            .child_streams
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        buffer.capture(agent_id, updates);
    }

    /// 子 agent 收尾时把它聚合的正文作为一条消息发出。
    fn flush_child_stream(&self, agent_id: &str) {
        let text = {
            let mut buffer = self
                .child_streams
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            buffer.take(agent_id)
        };
        let Some(text) = text else {
            return;
        };
        self.send_update(SessionUpdate::AgentMessageChunk(ContentChunk::new(
            ContentBlock::Text(TextContent::new(text)),
        )));
    }

    /// 兜底：取消或异常终止的子 agent 不会走到 `stopped`，结束时统一清空缓冲。
    fn flush_all_child_streams(&self) {
        let texts = {
            let mut buffer = self
                .child_streams
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            buffer.take_all()
        };
        for text in texts {
            self.send_update(SessionUpdate::AgentMessageChunk(ContentChunk::new(
                ContentBlock::Text(TextContent::new(text)),
            )));
        }
    }
}

/// 子 agent 流式正文的聚合缓冲：按实例累积，收尾时整段交出。
#[derive(Default)]
struct ChildStreamBuffer {
    pending: std::collections::HashMap<String, String>,
}

impl ChildStreamBuffer {
    fn capture(&mut self, agent_id: &str, updates: &[SessionUpdate]) {
        let text: String = updates.iter().filter_map(session_update_text).collect();
        if text.is_empty() {
            return;
        }
        self.pending
            .entry(agent_id.to_string())
            .or_default()
            .push_str(&text);
    }

    /// 取出并清空该实例的正文；空白内容当作没有。
    fn take(&mut self, agent_id: &str) -> Option<String> {
        self.pending
            .remove(agent_id)
            .filter(|text| !text.trim().is_empty())
    }

    /// 取出所有实例的正文，按实例标识排序，保证输出顺序稳定。
    fn take_all(&mut self) -> Vec<String> {
        let mut ids: Vec<String> = self.pending.keys().cloned().collect();
        ids.sort();
        ids.into_iter().filter_map(|id| self.take(&id)).collect()
    }
}

/// 取 `AgentMessageChunk` 的文本；其他更新（思考、工具、用量）不参与聚合。
fn session_update_text(update: &SessionUpdate) -> Option<&str> {
    match update {
        SessionUpdate::AgentMessageChunk(chunk) => match &chunk.content {
            ContentBlock::Text(text) => Some(text.text.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// stdio 仅传输既有开始/结果协议，TUI 瞬时状态不写 stdout。
fn map_stdio_event(event: &ExecutorEvent, context_window: u32) -> Vec<crate::event::MappedEvent> {
    fn is_ui_tool_progress(event: &ExecutorEvent) -> bool {
        match event {
            ExecutorEvent::SubagentEvent { event, .. } => is_ui_tool_progress(event),
            ExecutorEvent::ToolPending { .. } | ExecutorEvent::ToolOutput { .. } => true,
            _ => false,
        }
    }
    if is_ui_tool_progress(event) {
        Vec::new()
    } else {
        map_event(event, context_window)
    }
}

#[async_trait]
impl EventSink for StdioEventSink {
    async fn push_event(&self, session_id: &str, event: &ExecutorEvent, context_window: u32) {
        if let Some(mut payload) = lifecycle_payload(session_id, event) {
            enrich_lifecycle(&mut payload, self.background_registry.as_deref());
            // 子 agent 收尾时先交出聚合正文，再发生命周期事件。
            if payload.get("event").and_then(|value| value.as_str()) == Some("stopped") {
                if let Some(agent_id) = payload.get("instanceId").and_then(|value| value.as_str()) {
                    self.flush_child_stream(agent_id);
                }
            }
            if let Err(e) = self
                .cx
                .send_notification(SubagentLifecycleNotification(payload))
            {
                error!(error = %e, "StdioEventSink: failed to send lifecycle");
            }
            return;
        }
        if let (Some(sender), ExecutorEvent::BackgroundTaskCompleted(result)) =
            (&self.background_results, event)
        {
            let _ = sender.send(result.clone());
        }
        let mapped = map_stdio_event(event, context_window);
        for m in mapped {
            // 子 agent 的输出不逐条下发：与主 agent 正文交错会让界面断断续续，
            // 聚合到该实例收尾时一次性发送。
            if let Some(source) = m.source_agent_id.as_deref() {
                self.capture_child_updates(source, &m.updates);
                continue;
            }
            for update in m.updates {
                let payload =
                    match session_update_payload(session_id, &update, m.source_agent_id.as_deref())
                    {
                        Ok(payload) => payload,
                        Err(e) => {
                            error!(error = %e, "StdioEventSink: serialize update failed");
                            continue;
                        }
                    };
                if let Err(e) = self
                    .cx
                    .send_notification(RoutedSessionNotification(payload))
                {
                    error!(error = %e, "StdioEventSink: failed to send SessionNotification");
                    break;
                }
            }
            if m.forward_to_tui {
                if let Ok(event_json) = serde_json::to_string(event) {
                    let _ = self.cx.send_notification(PeriAgentNotification(json!({
                        "sessionId": session_id,
                        "event_json": event_json,
                    })));
                }
            }
        }
    }

    async fn push_done(&self, _session_id: &str) {
        // No explicit done signal in standard ACP protocol.
        // 没有走到 `stopped` 的子 agent（取消、异常）也要把已聚合正文交出去。
        self.flush_all_child_streams();
    }
}

#[cfg(test)]
#[path = "event_sink_test.rs"]
mod tests;
