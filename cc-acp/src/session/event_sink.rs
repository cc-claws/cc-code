//! Event sink abstraction for ACP session event routing.
//!
//! Different frontends (TUI via MpscTransport, IDE via stdio SDK) route agent
//! execution events differently. [`EventSink`] abstracts this so the core
//! prompt execution logic can live in `cc-acp`.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use async_trait::async_trait;
use cc_agent::agent::events::AgentEvent as ExecutorEvent;
use serde_json::{json, Value};
use tracing::{debug, error};

use super::child_session::{reroute_to_child, ChildSessionRegistry};
use super::subagent_protocol::{
    client_session_update_payload, enrich_lifecycle, lifecycle_payload, session_update_payload,
    PeriAgentNotification, RoutedSessionNotification, SubagentLifecycleNotification,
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
    /// 子 agent → ACP 子会话映射，供客户端展开子 agent 对话。
    child_sessions: Arc<ChildSessionRegistry>,
}

impl TransportEventSink {
    pub fn new(transport: std::sync::Arc<dyn AcpTransport>) -> Self {
        Self {
            transport,
            background_registry: None,
            session_cwd: None,
            notified_cwd: tokio::sync::Mutex::new(String::new()),
            child_sessions: Arc::new(ChildSessionRegistry::new()),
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

    /// 子 agent 生命周期 → `subagent_update` 通知（客户端按未知 update 兜底解码）。
    ///
    /// started 首次宣告建立子会话；stopped 宣告终态并释放映射。通知的
    /// `sessionId` 是父会话，`update.sessionId` 才是子会话。
    async fn announce_child_state(&self, session_id: &str, payload: &Value) {
        let Some(update) = self.child_sessions.lifecycle_update(session_id, payload) else {
            return;
        };
        let params = json!({ "sessionId": session_id, "update": update });
        if let Err(e) = self
            .transport
            .send_notification("session/update", params)
            .await
        {
            error!(error = %e, "announce_child_state: send failed");
        }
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
            self.announce_child_state(session_id, &payload).await;
            let _ = self
                .transport
                .send_notification("peri/subagent_lifecycle", payload)
                .await;
            return;
        }
        let mapped = map_event(event, context_window);

        for m in mapped {
            // 1. session/update — standard ACP notifications。
            // 子 agent 的内容改写到子会话名下（客户端按 sessionId 路由进子会话），
            // 未宣告的子会话先跳过 standard 流，等待 started 宣告后才有归属。
            let child_route = m
                .source_agent_id
                .as_deref()
                .map(|id| self.child_sessions.session_id_for(session_id, id));
            for update in m.updates {
                let mut payload =
                    match session_update_payload(session_id, &update, m.source_agent_id.as_deref())
                    {
                        Ok(p) => p,
                        Err(e) => {
                            error!(error = %e, "EventSink: serialize SessionUpdate failed");
                            continue;
                        }
                    };
                if let Some(child) = &child_route {
                    reroute_to_child(&mut payload, child);
                }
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
    child_sessions: Option<StdioChildSessions>,
}

#[derive(Default)]
struct StdioChildSessions {
    registry: ChildSessionRegistry,
    tool_links: parking_lot::Mutex<ChildToolLinks>,
}

#[derive(Default)]
struct ChildToolLinks {
    // Parent tools and child events are drained by different pumps. Link once both are known.
    sent_calls: HashSet<String>,
    waiting_children: HashMap<String, String>,
}

impl ChildToolLinks {
    fn tool_sent(&mut self, call_id: &str) -> Option<String> {
        let child = self.waiting_children.remove(call_id);
        if child.is_none() {
            self.sent_calls.insert(call_id.to_string());
        }
        child
    }

    fn child_announced(&mut self, call_id: &str, child: &str) -> bool {
        if self.sent_calls.remove(call_id) {
            true
        } else {
            self.waiting_children
                .insert(call_id.to_string(), child.to_string());
            false
        }
    }
}

impl StdioEventSink {
    pub fn new(cx: ConnectionTo<Client>, session_id: SdkSessionId) -> Self {
        Self {
            cx,
            session_id,
            background_results: None,
            background_registry: None,
            child_sessions: None,
        }
    }

    pub fn with_child_sessions(mut self, supported: bool) -> Self {
        self.child_sessions = supported.then(StdioChildSessions::default);
        self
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

    /// These ACP updates are newer than the SDK's typed schema.
    fn send_update_value(&self, session_id: &str, update: Value) {
        let notif = json!({
            "sessionId": session_id,
            "update": update,
        });
        if let Err(e) = self.cx.send_notification(RoutedSessionNotification(notif)) {
            error!(error = %e, "StdioEventSink: failed to send extension update");
        }
    }

    fn announce_child_state(&self, payload: &Value) {
        let Some(children) = &self.child_sessions else {
            return;
        };
        let parent = self.session_id.0.as_ref();
        let Some(update) = children.registry.lifecycle_update(parent, payload) else {
            return;
        };
        let child = update["sessionId"].as_str().unwrap_or_default().to_string();
        self.send_update_value(parent, update);
        if payload["event"] == "started" {
            let call_id = payload["parentToolCallId"].as_str();
            if let Some(call_id) = call_id {
                if children.tool_links.lock().child_announced(call_id, &child) {
                    self.send_child_tool_link(parent, call_id, &child);
                }
            }
            if let Some(prompt) = payload["prompt"].as_str() {
                self.send_update_value(
                    &child,
                    json!({
                        "sessionUpdate": "session_message",
                        "messageId": call_id.unwrap_or(&child),
                        "senderSessionId": parent,
                        "recipientSessionId": child,
                        "content": [{"type": "text", "text": prompt}],
                    }),
                );
            }
        }
    }

    fn send_child_tool_link(&self, parent: &str, call_id: &str, child: &str) {
        self.send_update_value(
            parent,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": call_id,
                "content": [{"type": "session", "sessionId": child}],
            }),
        );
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
            self.announce_child_state(&payload);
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
            let child_session_id = match m.source_agent_id.as_deref() {
                Some(source) => {
                    let Some(child) = self
                        .child_sessions
                        .as_ref()
                        .and_then(|children| children.registry.announced_session_id(source))
                    else {
                        continue;
                    };
                    Some(child)
                }
                None => None,
            };
            for update in m.updates {
                // stdio 面向外部客户端，需要形状归一（TUI 不走这里）。
                let payload = match client_session_update_payload(
                    child_session_id.as_deref().unwrap_or(session_id),
                    &update,
                    m.source_agent_id.as_deref(),
                ) {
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
                if let (None, Some(children), SessionUpdate::ToolCall(call)) =
                    (&child_session_id, &self.child_sessions, &update)
                {
                    let call_id = call.tool_call_id.0.as_ref();
                    if let Some(child) = children.tool_links.lock().tool_sent(call_id) {
                        self.send_child_tool_link(session_id, call_id, &child);
                    }
                }
            }
            if m.forward_to_tui && child_session_id.is_none() {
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
    }
}

#[cfg(test)]
#[path = "event_sink_test.rs"]
mod tests;
