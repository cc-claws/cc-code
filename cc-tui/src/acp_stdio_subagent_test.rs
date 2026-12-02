//! `turn_completion` 的协议口径回归测试。
//!
//! 重点：agent 内部失败不能以 `end_turn` 结束，否则客户端（T3）会把这一轮
//! 显示成「完成」。

use agent_client_protocol::schema::StopReason;
use cc_acp::session::executor;

use super::*;

#[test]
fn test_turn_completion_returns_end_turn_when_ok() {
    let completion = turn_completion(true, executor::PromptStopReason::EndTurn, None);
    assert!(matches!(
        completion,
        TurnCompletion::Stopped(StopReason::EndTurn)
    ));
}

#[test]
fn test_turn_completion_fails_when_agent_errored() {
    let completion = turn_completion(
        false,
        executor::PromptStopReason::EndTurn,
        Some("provider stream error".to_string()),
    );
    match completion {
        TurnCompletion::Failed(message) => assert_eq!(message, "provider stream error"),
        TurnCompletion::Stopped(_) => panic!("agent 失败必须走 JSON-RPC error，不能回 end_turn"),
    }
}

#[test]
fn test_turn_completion_uses_fallback_message_without_detail() {
    let completion = turn_completion(false, executor::PromptStopReason::EndTurn, None);
    match completion {
        TurnCompletion::Failed(message) => assert!(!message.is_empty()),
        TurnCompletion::Stopped(_) => panic!("缺少失败详情时仍必须走 JSON-RPC error"),
    }
}

#[test]
fn test_turn_completion_keeps_cancelled_as_stopped() {
    let completion = turn_completion(false, executor::PromptStopReason::Cancelled, None);
    assert!(matches!(
        completion,
        TurnCompletion::Stopped(StopReason::Cancelled)
    ));
}

#[test]
fn test_turn_completion_keeps_max_turn_requests_as_stopped() {
    let completion = turn_completion(false, executor::PromptStopReason::MaxTurnRequests, None);
    assert!(matches!(
        completion,
        TurnCompletion::Stopped(StopReason::MaxTurnRequests)
    ));
}
