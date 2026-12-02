//! 子会话映射与状态翻译的单元测试。

use super::*;

#[test]
fn test_child_session_id_stable_and_unique() {
    let registry = ChildSessionRegistry::new();
    let a1 = registry.session_id_for("parent-1", "inst-a");
    let a2 = registry.session_id_for("parent-1", "inst-a");
    let b1 = registry.session_id_for("parent-1", "inst-b");
    assert_eq!(a1, a2, "同一实例必须拿到稳定 id");
    assert_ne!(a1, b1, "不同实例必须拿到不同 id");
    assert!(
        a1.starts_with("parent-1-sub-"),
        "子会话 id 应携带父会话前缀，实际: {a1}"
    );
}

#[test]
fn test_child_session_id_slugifies_instance_id() {
    let registry = ChildSessionRegistry::new();
    let id = registry.session_id_for("parent", "实例/带 空格@符");
    assert!(
        id.starts_with("parent-sub-"),
        "非法字符应被替换成 -，实际: {id}"
    );
    let tail = &id["parent-sub-".len()..];
    assert!(
        tail.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "slug 只能含 ASCII 字母数字与 -，实际: {tail}"
    );
}

#[test]
fn test_mark_announced_only_first_time() {
    let registry = ChildSessionRegistry::new();
    registry.session_id_for("parent", "inst");
    assert!(registry.mark_announced("inst"), "首次宣告应返回 true");
    assert!(!registry.mark_announced("inst"), "第二次宣告应返回 false");
}

#[test]
fn test_remove_after_terminal() {
    let registry = ChildSessionRegistry::new();
    registry.session_id_for("parent", "inst");
    registry.mark_announced("inst");
    assert!(registry.remove("inst").is_some(), "终态后应释放映射");
    assert!(registry.remove("inst").is_none());
    // 重新出现（重试）时拿到新会话。
    let again = registry.session_id_for("parent", "inst");
    assert!(again.starts_with("parent-sub-"));
}

#[test]
fn test_lifecycle_state_mapping() {
    assert_eq!(lifecycle_state("started", false), Some(("running", None)));
    assert_eq!(lifecycle_state("progress", false), None, "progress 不宣告");
    assert_eq!(
        lifecycle_state("stopped", false),
        Some(("completed", Some("end_turn")))
    );
    assert_eq!(
        lifecycle_state("stopped", true),
        Some(("failed", Some("error")))
    );
    assert_eq!(lifecycle_state("unknown", false), None);
}

#[test]
fn test_subagent_update_shape() {
    let update = subagent_update("child-1", "running", None);
    assert_eq!(update["sessionUpdate"], "subagent_update");
    assert_eq!(update["sessionId"], "child-1");
    assert_eq!(update["state"]["state"], "running");
    assert!(update["state"]["stopReason"].is_null());
}

#[test]
fn test_reroute_changes_session_id_only() {
    let mut payload = serde_json::json!({
        "sessionId": "parent",
        "update": {"sessionUpdate": "agent_message_chunk"},
        "_peri": {"sourceAgentId": "inst-a"}
    });
    reroute_to_child(&mut payload, "parent-sub-inst-a");
    assert_eq!(payload["sessionId"], "parent-sub-inst-a");
    assert_eq!(
        payload["_peri"]["sourceAgentId"], "inst-a",
        "TUI 路由元数据保留"
    );
}
