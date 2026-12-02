//! 把子 agent 暴露成标准 ACP 子会话。
//!
//! T3 Code / Zed 这类客户端只有在收到 `subagent_update` 通知并拿到
//! `childSessionId` 之后，才会为子 agent 建立独立会话：可以点开看它的
//! 完整对话，而不是只有一个工具卡片。
//!
//! 协议形状（客户端按 `sessionUpdate` 未知值兜底解码，无需能力协商）：
//!
//! ```json
//! {
//!   "sessionId": "<父会话>",
//!   "update": {
//!     "sessionUpdate": "subagent_update",
//!     "sessionId": "<子会话 id>",
//!     "state": { "state": "running", "stopReason": null }
//!   }
//! }
//! ```
//!
//! 子 agent 的正文与工具事件**以子会话 id 作为 `sessionId` 下发**，客户端据此
//! 路由进子会话；父会话仍通过 `peri/*` 私有通道驱动本地 TUI，两条路互不影响。

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};

/// 子 agent 实例 → ACP 子会话 id 的映射。
///
/// 以 `instance_id`（`SubagentStarted.instance_id`，并发同类型 agent 唯一）为键，
/// 保证同一实例在整个生命周期里 id 稳定。
#[derive(Default)]
pub struct ChildSessionRegistry {
    inner: Mutex<HashMap<String, ChildSession>>,
}

#[derive(Debug, Clone)]
pub struct ChildSession {
    /// 下发给客户端的子会话 id。
    pub session_id: String,
    /// 是否已向客户端宣告过 `running`，避免重复发送。
    pub announced: bool,
}

impl ChildSessionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 取得（必要时创建）某个子 agent 的子会话 id。
    ///
    /// 用父会话 id 派生，便于客户端侧把子会话和父会话关联起来；同时加实例 id
    /// 保证唯一。
    pub fn session_id_for(&self, parent_session_id: &str, instance_id: &str) -> String {
        let mut map = self.lock();
        map.entry(instance_id.to_string())
            .or_insert_with(|| ChildSession {
                session_id: derive_child_session_id(parent_session_id, instance_id),
                announced: false,
            })
            .session_id
            .clone()
    }

    /// 标记该子会话已宣告 `running`，返回是否是首次宣告。
    pub fn mark_announced(&self, instance_id: &str) -> bool {
        let mut map = self.lock();
        match map.get_mut(instance_id) {
            Some(session) if !session.announced => {
                session.announced = true;
                true
            }
            _ => false,
        }
    }

    /// 子 agent 结束后释放映射，避免长会话持续增长。
    pub fn remove(&self, instance_id: &str) -> Option<ChildSession> {
        self.lock().remove(instance_id)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, ChildSession>> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// 子会话 id：父会话 id 加实例后缀，保证与父会话可关联且全局唯一。
fn derive_child_session_id(parent_session_id: &str, instance_id: &str) -> String {
    let slug: String = instance_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "child" } else { slug };
    format!("{parent_session_id}-sub-{slug}")
}

/// 组装 `subagent_update` 通知的 `update` 字段。
///
/// `state` 取值对齐客户端解析：`running` / `completed` / `failed` / `cancelled`。
pub fn subagent_update(child_session_id: &str, state: &str, stop_reason: Option<&str>) -> Value {
    json!({
        "sessionUpdate": "subagent_update",
        "sessionId": child_session_id,
        "state": {
            "state": state,
            "stopReason": stop_reason,
        },
    })
}

/// 把子 agent 的生命周期事件翻译成 `subagent_update` 的状态。
///
/// 返回 `(state, stopReason)`；`None` 表示该事件不需要宣告状态。
pub fn lifecycle_state(kind: &str, is_error: bool) -> Option<(&'static str, Option<&'static str>)> {
    match kind {
        "started" => Some(("running", None)),
        "progress" => None,
        "stopped" if is_error => Some(("failed", Some("error"))),
        "stopped" => Some(("completed", Some("end_turn"))),
        _ => None,
    }
}

/// 子 agent 的普通 update（正文 / 工具）改写到子会话名下。
///
/// 客户端按 `sessionId` 在子会话映射里查归属，因此这里必须换成子会话 id；
/// 原有 `_peri.sourceAgentId` 保留，本地 TUI 仍按它路由。
pub fn reroute_to_child(payload: &mut Value, child_session_id: &str) {
    payload["sessionId"] = json!(child_session_id);
}

#[cfg(test)]
#[path = "child_session_test.rs"]
mod tests;
