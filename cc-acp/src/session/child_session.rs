//! 把子 agent 暴露成标准 ACP 子会话。
//!
//! 支持 ACP `subagents` 能力的客户端用 `subagent_update` 注册子会话。
//!
//! 外层 `sessionId` 标记父会话，`update.sessionId` 标记子会话。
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

    pub fn announced_session_id(&self, instance_id: &str) -> Option<String> {
        self.lock()
            .get(instance_id)
            .filter(|session| session.announced)
            .map(|session| session.session_id.clone())
    }

    pub fn lifecycle_update(&self, parent: &str, event: &Value) -> Option<Value> {
        let instance = event["instanceId"].as_str()?;
        match event["event"].as_str()? {
            "started" => {
                let child = self.session_id_for(parent, instance);
                if !self.mark_announced(instance) {
                    return None;
                }
                let mut update = subagent_update(&child, "running", None);
                if let Some(title) = event["taskPreview"]
                    .as_str()
                    .or(event["agentType"].as_str())
                {
                    update["title"] = json!(title);
                }
                if let Some(cwd) = event["cwd"].as_str() {
                    update["cwd"] = json!(cwd);
                }
                Some(update)
            }
            "stopped" => {
                // The announcement and terminal report are different transitions. Removing here
                // also prevents late events and duplicate stops from reviving the child.
                let child = self.remove(instance).filter(|child| child.announced)?;
                let stop_reason = if event["status"] == "stopped" {
                    "cancelled"
                } else if event["isError"].as_bool().unwrap_or(false) {
                    "error"
                } else {
                    "end_turn"
                };
                let mut update = subagent_update(&child.session_id, "idle", Some(stop_reason));
                if stop_reason == "error" {
                    if let Some(message) = event["result"].as_str() {
                        update["state"]["error"] = json!({"code": -32603, "message": message});
                    }
                }
                Some(update)
            }
            _ => None,
        }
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
