use super::*;
use crate::{
    event::map_event,
    session::event_sink::{EventSink, TransportEventSink},
    transport::{mpsc::mpsc_transport_pair, types::IncomingMessage, AcpTransport},
};
use std::{sync::Arc, time::Duration};

fn make_child_event(id: &str, text: &str) -> AgentEvent {
    AgentEvent::SubagentEvent {
        source_agent_id: id.into(),
        event: Box::new(AgentEvent::AiReasoning(text.into())),
    }
}

#[test]
fn test_reasoning_keeps_independent_child_sources() {
    for (id, text) in [("child-one", "武汉天气"), ("child-two", "随州天气")] {
        let event = make_child_event(id, text);
        let mapped = map_event(&event, 100_000);
        assert_eq!(mapped.len(), 1, "每个事件只能映射一次");
        assert_eq!(mapped[0].source_agent_id.as_deref(), Some(id));
        assert!(!mapped[0].forward_to_tui, "标准事件禁止重复走原始事件通道");
        let payload = session_update_payload(
            "root",
            &mapped[0].updates[0],
            mapped[0].source_agent_id.as_deref(),
        )
        .expect("事件应可以序列化");
        assert_eq!(payload["_peri"]["sourceAgentId"], id);
        assert_eq!(payload["update"]["content"]["text"], text);
    }
    let main = map_event(&AgentEvent::AiReasoning("主任务".into()), 100_000);
    assert!(
        main[0].source_agent_id.is_none(),
        "主任务不应获得子任务标识"
    );
}

#[test]
fn test_sdk_extensions_preserve_target_thread_identifier() {
    let prompt: RoutedPromptRequest = serde_json::from_value(json!({
        "sessionId": "root", "targetThreadId": "child-one",
        "prompt": [{ "type": "text", "text": "补充条件" }],
    }))
    .expect("定向输入应可解析");
    assert_eq!(prompt.target_thread_id.as_deref(), Some("child-one"));
    let cancel: RoutedCancelNotification = serde_json::from_value(json!({
        "sessionId": "root", "targetThreadId": "child-two",
    }))
    .expect("定向取消应可解析");
    assert_eq!(cancel.target_thread_id.as_deref(), Some("child-two"));
    assert_eq!(
        target_thread_id(&json!({"_meta":{"_peri":{"targetThreadId":"child-three"}}})),
        Some("child-three")
    );
}

#[test]
fn test_nested_usage_keeps_innermost_source_and_cache_statistics() {
    let event = AgentEvent::SubagentEvent {
        source_agent_id: "parent-child".into(),
        event: Box::new(AgentEvent::SubagentEvent {
            source_agent_id: "nested-child".into(),
            event: Box::new(AgentEvent::LlmCallEnd {
                step: 1,
                model: "child-model".into(),
                output: "done".into(),
                stop_reason: None,
                usage: Some(cc_agent::llm::types::TokenUsage {
                    input_tokens: 40,
                    output_tokens: 9,
                    cache_creation_input_tokens: None,
                    cache_read_input_tokens: Some(20),
                    request_id: None,
                }),
            }),
        }),
    };
    let mapped = map_event(&event, 100_000);
    assert_eq!(mapped[0].source_agent_id.as_deref(), Some("nested-child"));
    let payload = session_update_payload(
        "root",
        &mapped[0].updates[0],
        mapped[0].source_agent_id.as_deref(),
    )
    .expect("用量应可序列化");
    assert_eq!(payload["update"]["_meta"]["inputTokens"], 40);
    assert_eq!(payload["update"]["_meta"]["cacheReadTokens"], 20);
}

#[tokio::test]
async fn test_lifecycle_is_sent_once_with_preview_and_timeout() {
    let (client, server) = mpsc_transport_pair();
    let sink = TransportEventSink::new(Arc::new(server));
    sink.push_event(
        "root",
        &AgentEvent::SubagentStarted {
            agent_name: "general-purpose".into(),
            instance_id: "child-one".into(),
            is_background: true,
            task_preview: "查询武汉天气".into(),
            timeout_secs: Some(3600),
            model: Some("test-model".into()),
            prompt: None,
            parent_tool_call_id: None,
            cwd: None,
        },
        100_000,
    )
    .await;
    // 先收到面向标准客户端的子会话宣告，再收到 TUI 的生命周期事件。
    let mut lifecycle = None;
    let mut subagent_update_seen = false;
    for _ in 0..2 {
        let Ok(received) = tokio::time::timeout(Duration::from_secs(1), client.recv()).await else {
            break;
        };
        let Some(IncomingMessage::Notification { method, params }) = received else {
            continue;
        };
        if method == "session/update" && params["update"]["sessionUpdate"] == "subagent_update" {
            subagent_update_seen = true;
            assert_eq!(
                params["update"]["state"]["state"], "running",
                "子会话应宣告 running"
            );
        } else if method == "peri/subagent_lifecycle" {
            lifecycle = Some(params);
        }
    }
    let params = lifecycle.expect("应收到 peri/subagent_lifecycle");
    assert_eq!(params["taskPreview"], "查询武汉天气");
    assert_eq!(params["timeoutSecs"], 3600);
    assert!(subagent_update_seen, "应同时宣告标准子会话状态");
}

#[tokio::test]
async fn test_child_events_remain_available_after_root_done() {
    let (client, server) = mpsc_transport_pair();
    let sink = TransportEventSink::new(Arc::new(server));
    sink.push_done("root").await;
    sink.push_event("root", &make_child_event("child-one", "仍在处理"), 100_000)
        .await;
    let first = client.recv().await;
    assert!(
        matches!(first, Some(IncomingMessage::Notification { method, .. }) if method == "peri/agent_event_done")
    );
    let second = client.recv().await;
    let Some(IncomingMessage::Notification { method, params }) = second else {
        panic!("后台事件应继续到达");
    };
    assert_eq!(method, "session/update");
    assert_eq!(params["_peri"]["sourceAgentId"], "child-one");
}

#[test]
fn test_unknown_child_and_empty_mailbox_messages_are_rejected() {
    let registry = BackgroundTaskRegistry::default();
    assert!(cancel_target(&registry, "missing").is_err());
    assert!(cancel_target(&registry, "*").is_ok());
    for content in [
        json!(""),
        json!([{ "type": "image", "data": "x" }]),
        json!("hello"),
    ] {
        assert!(
            enqueue_message(
                &registry,
                &json!({
                    "targetThreadId": "missing", "message": { "content": content },
                })
            )
            .is_err(),
            "无效目标或消息必须报错"
        );
    }
}

// ── 工具程序名 `name` 注入 ──────────────────────────────────────────────────

fn tool_call_update(session_update: &str, title: Option<&str>) -> serde_json::Value {
    let mut update = json!({
        "sessionUpdate": session_update,
        "toolCallId": "call-1",
        "status": "in_progress",
    });
    if let Some(title) = title {
        update["title"] = json!(title);
    }
    update
}

/// 把 JSON 走一遍真实的 payload 构造路径。
fn payload_of(update: serde_json::Value) -> serde_json::Value {
    let parsed: agent_client_protocol::schema::SessionUpdate =
        serde_json::from_value(update).expect("update 应可反序列化");
    session_update_payload("sess-1", &parsed, None).expect("payload 应可构造")
}

#[test]
fn test_tool_call_carries_programmatic_name() {
    for session_update in ["tool_call", "tool_call_update"] {
        let payload = payload_of(tool_call_update(session_update, Some("Agent")));
        assert_eq!(
            payload["update"]["name"], "Agent",
            "{session_update} 必须补发 name：客户端按 name 而非 title 判断工具语义"
        );
    }
}

#[test]
fn test_agent_tool_name_enables_subagent_recognition() {
    // T3 的判定是 `tool.data.name === "Agent"`，缺 name 就退化成普通工具卡片。
    let payload = payload_of(tool_call_update("tool_call", Some("Agent")));
    assert_eq!(payload["update"]["name"], "Agent");
    assert!(
        payload["update"].get("kind").is_none() || payload["update"]["kind"] == "other",
        "Agent 不应声明 execute：不认识 name 的客户端会渲染成空命令卡片"
    );
}

#[test]
fn test_non_tool_updates_do_not_gain_name() {
    let update = json!({
        "sessionUpdate": "agent_message_chunk",
        "content": {"type": "text", "text": "hi"},
    });
    let payload = payload_of(update);
    assert!(
        payload["update"].get("name").is_none(),
        "只有工具类 update 才补 name"
    );
}

#[test]
fn test_name_falls_back_to_title_when_schema_drops_it() {
    // 我们依赖的 schema 0.12 没有 `name` 字段，入站 JSON 里的 name 会在反序列化时
    // 被丢弃；因此必须从 title 兜底，否则出站报文的 name 永远缺失。
    let mut update = tool_call_update("tool_call", Some("Agent"));
    update["name"] = json!("DroppedBySchema");
    let payload = payload_of(update);
    assert_eq!(
        payload["update"]["name"], "Agent",
        "schema 丢弃入站 name 后，应从 title 补回工具名"
    );
}

// ── 出站形状归一 ────────────────────────────────────────────────────────────

fn payload_with(name: &str, raw_input: Value, raw_output: Option<Value>) -> Value {
    let mut update = json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": "call-1",
        "title": name,
        "status": "completed",
        "rawInput": raw_input,
    });
    if let Some(output) = raw_output {
        update["rawOutput"] = output;
    }
    let parsed: agent_client_protocol::schema::SessionUpdate =
        serde_json::from_value(update).expect("update 应可反序列化");
    client_session_update_payload("sess-1", &parsed, None).expect("payload 应可构造")
}

#[test]
fn test_grep_context_lines_flattened_for_client_parsing() {
    let output = "src/a.ts:12: hit\nsrc/a.ts:13-: before\nsrc/a.ts:14+: after";
    let payload = payload_with("Grep", json!({"pattern": "hit"}), Some(json!(output)));
    let text = payload["update"]["rawOutput"]
        .as_str()
        .expect("Grep 结果仍是文本");
    assert_eq!(
        text, "src/a.ts:12: hit\nsrc/a.ts:13: before\nsrc/a.ts:14: after",
        "上下文行必须与匹配行同形，否则客户端解析整段失败"
    );
}

#[test]
fn test_grep_non_context_lines_untouched() {
    for output in [
        "src/a.ts:12: a - dash",
        "plain text without colon",
        r"C:\dir\file.ts:7: windows path",
    ] {
        let payload = payload_with("Grep", json!({"pattern": "x"}), Some(json!(output)));
        assert_eq!(
            payload["update"]["rawOutput"].as_str(),
            Some(output),
            "不该改动的行保持原样: {output}"
        );
    }
}

#[test]
fn test_bash_output_becomes_structured_with_exit_code() {
    let payload = payload_with(
        "Bash",
        json!({"command": "false"}),
        Some(json!("[stderr]\nboom\n[Exit code: 1]")),
    );
    let output = &payload["update"]["rawOutput"];
    assert_eq!(output["type"], "bash");
    assert_eq!(output["exitCode"], 1);
    assert_eq!(output["output"], "[stderr]\nboom");
}

#[test]
fn test_bash_success_and_empty_output() {
    let ok = payload_with("Bash", json!({"command": "ls"}), Some(json!("a\nb")));
    assert_eq!(ok["update"]["rawOutput"]["exitCode"], 0);
    assert_eq!(ok["update"]["rawOutput"]["output"], "a\nb");

    let empty = payload_with(
        "Bash",
        json!({"command": "true"}),
        Some(json!("[Command completed with exit code 0]")),
    );
    assert_eq!(empty["update"]["rawOutput"]["exitCode"], 0);
    assert_eq!(empty["update"]["rawOutput"]["output"], "");
}

#[test]
fn test_web_search_gets_variant_so_query_is_not_a_url() {
    let payload = payload_with("WebSearch", json!({"query": "武汉天气"}), None);
    assert_eq!(
        payload["update"]["rawInput"]["variant"], "web_search",
        "客户端据此走网搜分支，不会把 query 当结果 URL"
    );
    assert_eq!(
        payload["update"]["rawInput"]["query"], "武汉天气",
        "原参数保留"
    );
}

#[test]
fn test_non_web_tools_do_not_gain_variant() {
    let payload = payload_with("Grep", json!({"pattern": "x"}), Some(json!("a:1: b")));
    assert!(
        payload["update"]["rawInput"].get("variant").is_none(),
        "给 Grep 加 variant 会让它被误判成网搜"
    );
}

// ── 后台命令的客户端呈现 ────────────────────────────────────────────────────

const BG_XML: &str = "<background-task-started><task-id>bg-1</task-id><command>npm run dev</command><output>/tmp/bg-1.log</output></background-task-started>";

#[test]
fn test_background_bash_marks_monitor_variant() {
    let payload = payload_with(
        "Bash",
        json!({"command": "npm run dev", "run_in_background": true}),
        None,
    );
    assert_eq!(
        payload["update"]["rawInput"]["variant"], "monitor",
        "客户端据此把命令认成持续运行的后台任务而非已结束的命令"
    );
}

#[test]
fn test_foreground_bash_has_no_monitor_variant() {
    let payload = payload_with("Bash", json!({"command": "ls"}), None);
    assert!(
        payload["update"]["rawInput"].get("variant").is_none(),
        "前台命令不能被标成 monitor"
    );
}

#[test]
fn test_background_start_xml_becomes_readable_summary() {
    let payload = payload_with(
        "Bash",
        json!({"command": "npm run dev", "run_in_background": true}),
        Some(json!(BG_XML)),
    );
    let output = &payload["update"]["rawOutput"];
    let text = output
        .as_str()
        .expect("后台任务仍以文本形态下发，不谎报 exitCode");
    assert!(
        !text.contains("<background-task-started>"),
        "协议标签必须去掉: {text}"
    );
    assert!(text.contains("npm run dev"), "保留命令");
    assert!(text.contains("bg-1"), "保留任务 id");
    assert!(text.contains("/tmp/bg-1.log"), "保留输出路径");
}

#[test]
fn test_foreground_bash_still_structured() {
    let payload = payload_with(
        "Bash",
        json!({"command": "false"}),
        Some(json!(
            "boom
[Exit code: 3]"
        )),
    );
    assert_eq!(payload["update"]["rawOutput"]["exitCode"], 3);
}

#[test]
fn test_tui_path_keeps_raw_background_xml() {
    // TUI 依赖这段 XML 渲染后台任务卡片：出站归一化必须只作用于 stdio。
    let mut update = json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": "call-1",
        "title": "Bash",
        "status": "completed",
        "rawOutput": BG_XML,
    });
    let parsed: agent_client_protocol::schema::SessionUpdate =
        serde_json::from_value(update.clone()).expect("应可反序列化");
    let tui = session_update_payload("sess-1", &parsed, None).expect("payload");
    assert_eq!(
        tui["update"]["rawOutput"], BG_XML,
        "TUI 路径必须拿到未清理的原文，否则后台任务卡片会消失"
    );

    update["sessionUpdate"] = json!("tool_call_update");
    let parsed: agent_client_protocol::schema::SessionUpdate =
        serde_json::from_value(update).expect("应可反序列化");
    let client = client_session_update_payload("sess-1", &parsed, None).expect("payload");
    assert_ne!(client["update"]["rawOutput"], BG_XML, "客户端路径才做清理");
}
