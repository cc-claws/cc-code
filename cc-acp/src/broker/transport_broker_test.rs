//! 验证 ACP broker 下发给客户端的报文与客户端（T3 Code）的解析约定一致。

use std::sync::Mutex;

use async_trait::async_trait;
use cc_agent::interaction::{
    ApprovalItem, InteractionContext, InteractionResponse, QuestionItem, QuestionOption,
    UserInteractionBroker,
};
use serde_json::Value;

use super::{describe_acp_error, truncate_for_log, unique_question_id, AcpTransportBroker};
use crate::transport::types::{AcpError, IncomingMessage, RequestId};
use crate::transport::AcpTransport;

/// 记录发出的请求并回放预设响应。
struct RecordingTransport {
    sent: Mutex<Vec<(String, Value)>>,
    response: Value,
}

impl RecordingTransport {
    fn new(response: Value) -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            response,
        }
    }

    fn sent_methods(&self) -> Vec<(String, Value)> {
        self.sent.lock().expect("锁未中毒").clone()
    }
}

#[async_trait]
impl AcpTransport for RecordingTransport {
    async fn send_notification(&self, _method: &str, _params: Value) -> Result<(), AcpError> {
        Ok(())
    }

    async fn send_request(&self, method: &str, params: Value) -> Result<Value, AcpError> {
        self.sent
            .lock()
            .expect("锁未中毒")
            .push((method.to_string(), params));
        Ok(self.response.clone())
    }

    async fn recv(&self) -> Option<IncomingMessage> {
        None
    }

    async fn send_response(
        &self,
        _id: RequestId,
        _result: Result<Value, AcpError>,
    ) -> Result<(), AcpError> {
        Ok(())
    }
}

fn broker(response: Value) -> (AcpTransportBroker, std::sync::Arc<RecordingTransport>) {
    let transport = std::sync::Arc::new(RecordingTransport::new(response));
    let broker = AcpTransportBroker::new(transport.clone(), "session-1".into());
    (broker, transport)
}

fn question(id: &str, with_options: bool) -> QuestionItem {
    QuestionItem {
        id: id.to_string(),
        question: "用哪个方案？".to_string(),
        header: "方案".to_string(),
        options: if with_options {
            vec![QuestionOption {
                label: "A".to_string(),
                description: None,
            }]
        } else {
            vec![]
        },
        multi_select: false,
    }
}

// ── 权限审批 ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_permission_request_carries_tool_kind_and_location() {
    let (broker, transport) = broker(serde_json::json!({
        "outcome": {"outcome": "selected", "optionId": "allow_once"}
    }));

    let response = broker
        .request(InteractionContext::Approval {
            items: vec![ApprovalItem {
                tool_call_id: "tc-1".to_string(),
                tool_name: "Edit".to_string(),
                tool_input: serde_json::json!({"file_path": "src/lib.rs"}),
            }],
        })
        .await;

    let sent = transport.sent_methods();
    assert_eq!(sent.len(), 1);
    let (method, params) = &sent[0];
    assert_eq!(method, "session/request_permission");

    // 客户端按 kind 决定是否需要打扰用户；缺失会回落成 "other" 导致误判。
    assert_eq!(
        params["toolCall"]["kind"], "edit",
        "编辑类审批必须声明 kind，否则 auto-accept-edits 下会被错判成需要询问"
    );
    assert_eq!(
        params["toolCall"]["locations"],
        serde_json::json!([{"path": "src/lib.rs"}]),
        "改动路径缺失时客户端无法判断沙箱越界"
    );

    assert!(matches!(
        response,
        InteractionResponse::Decisions(ref d) if d.len() == 1
    ));
}

#[tokio::test]
async fn test_permission_options_use_standard_kinds() {
    let (broker, transport) = broker(serde_json::json!({
        "outcome": {"outcome": "cancelled"}
    }));

    broker
        .request(InteractionContext::Approval {
            items: vec![ApprovalItem {
                tool_call_id: "tc-2".to_string(),
                tool_name: "Bash".to_string(),
                tool_input: serde_json::json!({"command": "ls"}),
            }],
        })
        .await;

    let sent = transport.sent_methods();
    let options = sent[0].1["options"].as_array().expect("必须有选项");
    let kinds: Vec<&str> = options.iter().filter_map(|o| o["kind"].as_str()).collect();
    assert_eq!(
        kinds,
        vec!["allow_once", "allow_always", "reject_once"],
        "客户端按 kind 选按钮，不能只靠 optionId 字符串"
    );
    assert!(
        sent[0].1["toolCall"].get("locations").is_none(),
        "Bash 不改动文件，不应声明 locations"
    );
}

// ── 提问 ────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_question_ids_are_trimmed_for_the_wire() {
    let (broker, transport) = broker(serde_json::json!({
        "action": "accept",
        "content": {"plan": "A"}
    }));

    broker
        .request(InteractionContext::Questions {
            // 首尾带空格的 id 会让客户端整张表单解析失败并直接 decline。
            requests: vec![question("  plan  ", true)],
        })
        .await;

    let sent = transport.sent_methods();
    let props = &sent[0].1["requestedSchema"]["properties"];
    assert!(
        props.get("plan").is_some(),
        "下发前应去掉 id 首尾空白，实际属性: {props}"
    );
    assert!(props.get("  plan  ").is_none());
}

#[tokio::test]
async fn test_question_form_shows_header_and_question_separately() {
    let (broker, transport) = broker(serde_json::json!({
        "action": "accept",
        "content": {"plan": "A"}
    }));

    broker
        .request(InteractionContext::Questions {
            requests: vec![question("plan", true)],
        })
        .await;

    let sent = transport.sent_methods();
    let props = &sent[0].1["requestedSchema"]["properties"];
    // 客户端把 title 渲染成问题正文、description 渲染成说明；缺了任何一个，
    // 用户就只能看到 header，或者干脆看不到卡片。
    assert_eq!(props["plan"]["title"], "方案");
    assert_eq!(props["plan"]["description"], "用哪个方案？");
    assert_eq!(
        props["plan"]["type"], "string",
        "单选题必须是可解析的字符串属性，否则整张表单被静默 decline"
    );
    // 单选答案需要一条自由文本出路，客户端据此把自定义回答折进同一张卡片。
    assert!(
        props.get("plan__other").is_some(),
        "单选题应附带 `__other` 文本字段，实际属性: {props}"
    );
}

#[tokio::test]
async fn test_multi_select_and_text_questions_have_no_companion() {
    let (broker, transport) = broker(serde_json::json!({
        "action": "accept",
        "content": {}
    }));

    let mut multi = question("colors", true);
    multi.multi_select = true;
    broker
        .request(InteractionContext::Questions {
            requests: vec![multi, question("notes", false)],
        })
        .await;

    let sent = transport.sent_methods();
    let props = &sent[0].1["requestedSchema"]["properties"];
    assert!(props.get("colors__other").is_none(), "多选不附伴随字段");
    assert_eq!(props["colors"]["title"], "方案");
    assert!(
        props.get("notes__other").is_none(),
        "纯文本题本身就是自由输入"
    );
    assert_eq!(props["notes"]["title"], "方案");
    assert_eq!(props["notes"]["description"], "用哪个方案？");
}

#[tokio::test]
async fn test_custom_answer_wins_over_the_selected_option() {
    let (broker, _transport) = broker(serde_json::json!({
        "action": "accept",
        "content": {"plan": "A", "plan__other": "用 B 方案"}
    }));

    let response = broker
        .request(InteractionContext::Questions {
            requests: vec![question("plan", true)],
        })
        .await;

    match response {
        InteractionResponse::Answers(answers) => {
            assert_eq!(answers.len(), 1);
            assert_eq!(answers[0].id, "plan");
            assert_eq!(
                answers[0].text.as_deref(),
                Some("用 B 方案"),
                "用户键入的自定义回答必须覆盖主字段里的选项值"
            );
            assert!(answers[0].selected.is_empty());
        }
        other => panic!("预期 Answers，实际: {other:?}"),
    }
}

#[tokio::test]
async fn test_question_answer_maps_back_to_original_id() {
    let (broker, _transport) = broker(serde_json::json!({
        "action": "accept",
        "content": {"plan": "A"}
    }));

    let response = broker
        .request(InteractionContext::Questions {
            requests: vec![question(" plan ", true)],
        })
        .await;

    match response {
        InteractionResponse::Answers(answers) => {
            assert_eq!(answers.len(), 1);
            assert_eq!(
                answers[0].id, " plan ",
                "回填必须还原上游原始 id，否则调用方对不上答案"
            );
            assert_eq!(answers[0].text.as_deref(), Some("A"));
        }
        other => panic!("预期 Answers，实际: {other:?}"),
    }
}

#[test]
fn test_duplicate_and_empty_ids_become_unique() {
    let taken: Vec<String> = vec![];
    assert_eq!(unique_question_id("plan", 0, &taken), "plan");
    assert_eq!(unique_question_id("", 1, &taken), "question_2");
    // 重复 id 会让表单属性互相覆盖而丢题。
    let taken = vec!["plan".to_string()];
    assert_eq!(unique_question_id("plan", 1, &taken), "plan_2");
    let taken = vec!["plan".to_string(), "plan_2".to_string()];
    assert_eq!(unique_question_id("plan", 2, &taken), "plan_3");
}

// ── 错误信息保留 ────────────────────────────────────────────────────────────

#[test]
fn test_error_description_keeps_client_data_payload() {
    let error = AcpError::new(
        -32603,
        "ACP request handler failed for method 'session/request_permission'",
    )
    .with_data(serde_json::json!({
        "detail": "ACP agent requested input without an active turn",
        "cause": "No active ACP turn"
    }));
    let text = describe_acp_error(&error);
    assert!(text.contains("-32603"), "必须保留错误码: {text}");
    assert!(text.contains("request handler failed"), "保留 message");
    assert!(
        text.contains("without an active turn"),
        "必须保留 data 里的真实成因，否则排障无从下手: {text}"
    );
}

#[test]
fn test_error_description_without_data() {
    let error = AcpError::new(-32601, "Method not found");
    assert_eq!(describe_acp_error(&error), "[-32601] Method not found");
}

#[test]
fn test_truncate_for_log_is_cjk_safe() {
    // 按字节切会 panic 或切出乱码；必须按字符边界。
    let text = "中文内容".repeat(100);
    let out = truncate_for_log(&text, 10);
    assert_eq!(out.chars().count(), 11, "10 个字符 + 省略号");
    assert!(out.ends_with('…'));

    let short = "短文本";
    assert_eq!(truncate_for_log(short, 10), short, "短文本不截断");
}
