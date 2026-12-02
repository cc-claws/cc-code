use super::*;

#[test]
fn test_tool_output_serde_preserves_counters_and_source_identity() {
    let event = AgentEvent::ToolOutput {
        message_id: crate::messages::MessageId::new(),
        tool_call_id: "stream-call".into(),
        tail: "中文\r\nlast".into(),
        total_lines: 3,
        total_bytes: 128,
        elapsed_ms: 1200,
        source_agent_id: Some("child-instance".into()),
    };
    let value = serde_json::to_value(&event).expect("展示事件可序列化");
    let decoded: AgentEvent = serde_json::from_value(value.clone()).expect("展示事件可恢复");
    assert_eq!(
        value,
        serde_json::to_value(decoded).expect("可重新序列化"),
        "输出载荷必须完整往返"
    );
    assert_eq!(value["type"], "tool_output");
}

#[test]
fn test_tool_start_deserializes_legacy_event_without_file_snapshot() {
    let value = serde_json::json!({"type": "tool_start", "value": {
        "message_id": crate::messages::MessageId::new(),
        "tool_call_id": "legacy-write", "name": "Write", "input": {}, "source_agent_id": null
    }});
    let event: AgentEvent = serde_json::from_value(value).expect("旧事件应保持兼容");
    assert!(
        matches!(
            &event,
            AgentEvent::ToolStart {
                file_snapshot: None,
                ..
            }
        ),
        "旧事件不应伪造文件快照"
    );
    let serialized = serde_json::to_value(event).expect("旧事件应可重新序列化");
    assert!(
        serialized["value"].get("file_snapshot").is_none(),
        "没有快照时不应新增字段"
    );
}

#[test]
fn test_context_warning_serde_roundtrip() {
    let ev = AgentEvent::ContextWarning {
        used_tokens: 150000,
        total_tokens: 200000,
        percentage: 75.0,
    };
    let json = serde_json::to_string(&ev).unwrap();
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::ContextWarning {
        used_tokens,
        total_tokens,
        percentage,
    } = deserialized
    {
        assert_eq!(used_tokens, 150000);
        assert_eq!(total_tokens, 200000);
        assert!((percentage - 75.0).abs() < 0.01);
    } else {
        panic!("Deserialized to wrong variant");
    }
}

#[test]
fn test_llm_retrying_serde_roundtrip() {
    let ev = AgentEvent::LlmRetrying {
        attempt: 2,
        max_attempts: 5,
        delay_ms: 2000,
        error: "API 错误 503: Service Unavailable".to_string(),
    };
    let json = serde_json::to_string(&ev).unwrap();
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::LlmRetrying {
        attempt,
        max_attempts,
        delay_ms,
        error,
    } = deserialized
    {
        assert_eq!(attempt, 2);
        assert_eq!(max_attempts, 5);
        assert_eq!(delay_ms, 2000);
        assert_eq!(error, "API 错误 503: Service Unavailable");
    } else {
        panic!("Deserialized to wrong variant");
    }
}

#[test]
fn test_subagent_started_serde_roundtrip() {
    let ev = AgentEvent::SubagentStarted {
        agent_name: "test-agent".to_string(),
        instance_id: "sub_test123".to_string(),
        is_background: false,
        task_preview: "preview".to_string(),
        timeout_secs: None,
        model: None,
        prompt: None,
        parent_tool_call_id: None,
        cwd: None,
    };
    let json = serde_json::to_string(&ev).unwrap();
    assert!(json.contains(r#""type":"subagent_started""#));
    assert!(json.contains(r#""agent_name":"test-agent""#));
    assert!(json.contains(r#""instance_id":"sub_test123""#));
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::SubagentStarted {
        agent_name,
        instance_id,
        is_background,
        ..
    } = deserialized
    {
        assert_eq!(agent_name, "test-agent");
        assert_eq!(instance_id, "sub_test123");
        assert!(!is_background);
    } else {
        panic!("Deserialized to wrong variant");
    }
}

#[test]
fn test_subagent_stopped_serde_roundtrip() {
    let ev = AgentEvent::SubagentStopped {
        agent_name: "test-agent".to_string(),
        result: "done".to_string(),
        is_error: false,
        instance_id: "sub_test456".to_string(),
        elapsed_ms: 1234,
    };
    let json = serde_json::to_string(&ev).unwrap();
    assert!(json.contains(r#""type":"subagent_stopped""#));
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::SubagentStopped {
        agent_name,
        result,
        is_error,
        instance_id,
        elapsed_ms,
    } = deserialized
    {
        assert_eq!(agent_name, "test-agent");
        assert_eq!(result, "done");
        assert!(!is_error);
        assert_eq!(instance_id, "sub_test456");
        assert_eq!(elapsed_ms, 1234);
    } else {
        panic!("Deserialized to wrong variant");
    }
}

#[test]
fn test_subagent_progress_serde_roundtrip() {
    let ev = AgentEvent::SubagentProgress {
        instance_id: "sub_test789".to_string(),
        total_steps: 5,
    };
    let json = serde_json::to_string(&ev).unwrap();
    assert!(json.contains(r#""type":"subagent_progress""#));
    assert!(json.contains(r#""instance_id":"sub_test789""#));
    assert!(json.contains(r#""total_steps":5"#));
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::SubagentProgress {
        instance_id,
        total_steps,
    } = deserialized
    {
        assert_eq!(instance_id, "sub_test789");
        assert_eq!(total_steps, 5);
    } else {
        panic!("Deserialized to wrong variant");
    }
}

#[test]
fn test_compact_started_serde() {
    let ev = AgentEvent::CompactStarted { manual: true };
    let json = serde_json::to_string(&ev).unwrap();
    assert!(json.contains(r#""type":"compact_started""#));
    assert!(json.contains(r#""manual":true"#));
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    assert!(matches!(
        deserialized,
        AgentEvent::CompactStarted { manual: true }
    ));

    let ev_auto = AgentEvent::CompactStarted { manual: false };
    let json_auto = serde_json::to_string(&ev_auto).unwrap();
    let deserialized_auto: AgentEvent = serde_json::from_str(&json_auto).unwrap();
    assert!(matches!(
        deserialized_auto,
        AgentEvent::CompactStarted { manual: false }
    ));
}

#[test]
fn test_compact_completed_serde_roundtrip() {
    // full compact 场景：summary 非空，micro_cleared 为 0
    let ev = AgentEvent::CompactCompleted {
        summary: "对话摘要内容".to_string(),
        files: vec![
            CompactFileInfo {
                path: "src/main.rs".to_string(),
                lines: 42,
            },
            CompactFileInfo {
                path: "src/lib.rs".to_string(),
                lines: 15,
            },
        ],
        skills: vec!["code-review".to_string(), "refactor".to_string()],
        micro_cleared: 0,
        messages: vec![],
    };
    let json = serde_json::to_string(&ev).unwrap();
    assert!(json.contains(r#""type":"compact_completed""#));
    assert!(json.contains(r#""summary":"对话摘要内容""#));
    assert!(json.contains(r#""path":"src/main.rs""#));
    assert!(json.contains(r#""skills":["code-review","refactor"]"#));
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::CompactCompleted {
        summary,
        files,
        skills,
        micro_cleared,
        messages: _,
    } = deserialized
    {
        assert_eq!(summary, "对话摘要内容");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, "src/main.rs");
        assert_eq!(files[0].lines, 42);
        assert_eq!(files[1].path, "src/lib.rs");
        assert_eq!(files[1].lines, 15);
        assert_eq!(skills, vec!["code-review", "refactor"]);
        assert_eq!(micro_cleared, 0);
    } else {
        panic!("Deserialized to wrong variant");
    }
}

#[test]
fn test_compact_completed_micro_serde() {
    // micro-compact 场景：summary 为空，micro_cleared > 0
    let ev = AgentEvent::CompactCompleted {
        summary: String::new(),
        files: vec![],
        skills: vec![],
        micro_cleared: 8,
        messages: vec![],
    };
    let json = serde_json::to_string(&ev).unwrap();
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::CompactCompleted {
        summary,
        files,
        skills,
        micro_cleared,
        messages: _,
    } = deserialized
    {
        assert!(summary.is_empty());
        assert!(files.is_empty());
        assert!(skills.is_empty());
        assert_eq!(micro_cleared, 8);
    } else {
        panic!("Deserialized to wrong variant");
    }
}

#[test]
fn test_compact_error_serde_roundtrip() {
    let ev = AgentEvent::CompactError {
        message: "LLM 调用超时".to_string(),
    };
    let json = serde_json::to_string(&ev).unwrap();
    assert!(json.contains(r#""type":"compact_error""#));
    assert!(json.contains(r#""message":"LLM 调用超时""#));
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::CompactError { message } = deserialized {
        assert_eq!(message, "LLM 调用超时");
    } else {
        panic!("Deserialized to wrong variant");
    }
}

#[test]
fn test_agent_execution_failed_serde_roundtrip() {
    let event = AgentEvent::AgentExecutionFailed {
        message: "LLM HTTP 错误 (400): invalid request".to_string(),
    };
    let json = serde_json::to_string(&event).unwrap();
    let de: AgentEvent = serde_json::from_str(&json).unwrap();
    assert!(
        matches!(de, AgentEvent::AgentExecutionFailed { ref message } if message == "LLM HTTP 错误 (400): invalid request"),
        "AgentExecutionFailed serde roundtrip failed"
    );
}

#[test]
fn test_system_notice_serde_roundtrip() {
    let ev = AgentEvent::SystemNotice {
        level: NoticeLevel::Warn,
        message: "安全判定服务不可用，已降级到兜底分类器".to_string(),
    };
    let json = serde_json::to_string(&ev).unwrap();
    let deserialized: AgentEvent = serde_json::from_str(&json).unwrap();
    if let AgentEvent::SystemNotice { level, message } = deserialized {
        assert_eq!(level, NoticeLevel::Warn);
        assert_eq!(message, "安全判定服务不可用，已降级到兜底分类器");
    } else {
        panic!("Deserialized to wrong variant");
    }
}

fn make_bg_result(task_id: &str, success: bool) -> BackgroundTaskResult {
    BackgroundTaskResult {
        task_id: task_id.into(),
        agent_name: "reviewer".into(),
        prompt_summary: String::new(),
        success,
        output: "结果正文".into(),
        tool_calls_count: 2,
        duration_ms: 1500,
        child_thread_id: None,
    }
}

/// 通知正文必须以前缀标记开头：这是 `cc-acp` 侧 `is_bg_result_delivered`
/// 判重的唯一依据，二者同源才能保证已完成结果不被重复注入。
#[test]
fn test_notification_text_starts_with_its_prefix() {
    for success in [true, false] {
        let result = make_bg_result("bg-prefix-0001", success);
        let prefix = result.notification_prefix();
        let notification = result.to_notification();
        assert!(
            notification.starts_with(&prefix),
            "success={success} 时通知正文须以前缀开头：prefix={prefix:?} notification={notification:?}"
        );
    }
}

/// 前缀只取 task_id 前 8 位，并保留结尾空格作为 completed/failed 的分界。
#[test]
fn test_notification_prefix_uses_short_id_and_trailing_space() {
    let result = make_bg_result("0123456789abcdef", true);
    assert_eq!(result.notification_prefix(), "[Background task 01234567 ");
}

/// 即使 task_id 短于 8 位也不得 panic（切片边界由 min 兜底）。
#[test]
fn test_notification_prefix_handles_short_task_id() {
    let result = make_bg_result("abc", true);
    assert_eq!(result.notification_prefix(), "[Background task abc ");
}

/// 成功与失败两条路径的正文措辞：结果体接在 completed 之后、错误接在 failed 之后。
#[test]
fn test_notification_text_distinguishes_success_and_failure() {
    let ok_result = make_bg_result("bg-status-0002", true);
    let ok = ok_result.to_notification();
    assert!(ok.starts_with(&ok_result.notification_prefix()), "{ok}");
    assert!(ok.contains("completed]"), "{ok}");
    assert!(ok.contains("Result:\n结果正文"), "{ok}");

    let failed_result = make_bg_result("bg-status-0002", false);
    let failed = failed_result.to_notification();
    assert!(
        failed.starts_with(&failed_result.notification_prefix()),
        "{failed}"
    );
    assert!(failed.contains("failed]"), "{failed}");
    assert!(failed.contains("Error:\n结果正文"), "{failed}");
    assert!(!failed.contains("Result:"), "{failed}");
}
