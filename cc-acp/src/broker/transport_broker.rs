use agent_client_protocol::schema::{
    PermissionOption, PermissionOptionKind, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SelectedPermissionOutcome, SessionId, ToolCallLocation,
    ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields,
};
use agent_client_protocol_schema::{
    CreateElicitationRequest, CreateElicitationResponse, ElicitationAction,
    ElicitationContentValue, ElicitationFormMode, ElicitationSchema, ElicitationSessionScope,
    EnumOption, MultiSelectPropertySchema, StringPropertySchema,
};
use async_trait::async_trait;
use cc_agent::interaction::{
    ApprovalDecision, ApprovalItem, InteractionContext, InteractionResponse, QuestionAnswer,
    QuestionItem, UserInteractionBroker,
};
use std::{fmt::Display, future::Future, sync::Arc};

use crate::event::mapper::{file_change_path, infer_tool_kind};
use crate::transport::types::AcpError;
use crate::transport::AcpTransport;

/// A broker that uses [`AcpTransport`] to relay HITL and AskUser interactions
/// to the ACP client via `RequestPermission` and `elicitation/create` RPCs.
///
/// Each approval item is sent as a separate `RequestPermission` request.
/// Questions are aggregated into a single `elicitation/create` form.
pub struct AcpTransportBroker {
    transport: Arc<dyn AcpTransport>,
    session_id: SessionId,
}

impl AcpTransportBroker {
    pub fn new(transport: Arc<dyn AcpTransport>, session_id: SessionId) -> Self {
        Self {
            transport,
            session_id,
        }
    }
}

#[async_trait]
impl UserInteractionBroker for AcpTransportBroker {
    async fn request(&self, context: InteractionContext) -> InteractionResponse {
        match context {
            InteractionContext::Approval { items } => self.handle_approval(items).await,
            InteractionContext::Questions { requests } => {
                Self::request_questions(&self.session_id, requests, |method, params| {
                    self.transport.send_request(method, params)
                })
                .await
            }
        }
    }
}

impl AcpTransportBroker {
    async fn handle_approval(&self, items: Vec<ApprovalItem>) -> InteractionResponse {
        let mut decisions = Vec::with_capacity(items.len());

        for item in &items {
            let mut fields = ToolCallUpdateFields::new()
                .title(item.tool_name.clone())
                .status(ToolCallStatus::Pending)
                .raw_input(item.tool_input.clone())
                // 客户端（T3）按 `kind` 决定这次改动是否需要打扰用户：
                // 缺失时回落成 "other"，auto-accept-edits 下本可自动放行的编辑会变成弹窗，
                // 沙箱越界判定也失去依据。
                .kind(infer_tool_kind(&item.tool_name));
            if let Some(path) = file_change_path(&item.tool_name, &item.tool_input) {
                fields =
                    fields.locations(vec![ToolCallLocation::new(std::path::PathBuf::from(path))]);
            }

            let tool_update = ToolCallUpdate::new(item.tool_call_id.clone(), fields);

            let options = vec![
                PermissionOption::new("allow_once", "Allow once", PermissionOptionKind::AllowOnce),
                PermissionOption::new(
                    "allow_always",
                    "Allow for this session",
                    PermissionOptionKind::AllowAlways,
                ),
                PermissionOption::new("reject_once", "Reject", PermissionOptionKind::RejectOnce),
            ];

            let request =
                RequestPermissionRequest::new(self.session_id.clone(), tool_update, options);
            let params = serde_json::to_value(&request).unwrap_or_default();

            match self
                .transport
                .send_request("session/request_permission", params)
                .await
            {
                Ok(response) => {
                    let raw = response.clone();
                    let decision = match serde_json::from_value::<RequestPermissionResponse>(
                        response,
                    ) {
                        Ok(resp) => map_permission_response(resp),
                        Err(e) => {
                            tracing::warn!(
                                error = %e,
                                tool_call_id = %item.tool_call_id,
                                response = %truncate_for_log(&raw.to_string(), RESPONSE_LOG_LIMIT),
                                "RequestPermission 响应解析失败（客户端返回了不符合协议的结构）"
                            );
                            ApprovalDecision::Reject {
                                reason: format!("Invalid response: {e}"),
                                source: None,
                            }
                        }
                    };
                    decisions.push(decision);
                }
                Err(e) => {
                    // 客户端把真实原因放在 `data` 里（例如 handler 内部抛错的 cause），
                    // `Display` 只带 code+message，只看它会把最关键的线索丢掉。
                    let detail = describe_acp_error(&e);
                    tracing::warn!(
                        session_id = %self.session_id.0,
                        tool_call_id = %item.tool_call_id,
                        tool_name = %item.tool_name,
                        error = %detail,
                        "session/request_permission 失败（客户端拒绝或处理出错）"
                    );
                    decisions.push(ApprovalDecision::Reject {
                        reason: format!("Permission request failed: {detail}"),
                        source: None,
                    });
                }
            }
        }

        InteractionResponse::Decisions(decisions)
    }

    /// 供 ACP 服务端和 stdio 共用提问表单与答复映射。
    pub async fn request_questions<F, E>(
        session_id: &SessionId,
        requests: Vec<QuestionItem>,
        send_request: impl FnOnce(&'static str, serde_json::Value) -> F,
    ) -> InteractionResponse
    where
        F: Future<Output = Result<serde_json::Value, E>>,
        E: Display,
    {
        // Build an elicitation form schema from the questions
        let mut schema = ElicitationSchema::new();
        // 客户端按原样比较 id 与 trim 后的值，带首尾空格的 id 会让**整张表单**解析失败
        // 并被直接 decline。这里统一用 trim 后的 id 下发，回填时再映射回原始 id。
        let mut wire_ids: Vec<String> = Vec::with_capacity(requests.len());
        // 选项题的 `<id>__other` 伴随字段，答案落在这里就说明用户选了自定义输入。
        let mut companions: Vec<Option<String>> = Vec::with_capacity(requests.len());

        for q in &requests {
            let wire_id = unique_question_id(&q.id, wire_ids.len(), &wire_ids);
            wire_ids.push(wire_id.clone());
            if q.options.is_empty() {
                companions.push(None);
                let prop = StringPropertySchema::new()
                    .title(question_title(q))
                    .description(question_body(q));
                schema = schema.property(&wire_id, prop, false);
                continue;
            }
            let options: Vec<EnumOption> = q
                .options
                .iter()
                .map(|o| EnumOption::new(&o.label, &o.label))
                .collect();
            if q.multi_select {
                // 多选客户端无法在一次回答里同时给出选项和自由文本，保持原样。
                companions.push(None);
                let prop = MultiSelectPropertySchema::titled(options)
                    .title(question_title(q))
                    .description(question_body(q));
                schema = schema.property(&wire_id, prop, false);
                continue;
            }
            let prop = StringPropertySchema::new()
                .one_of(options)
                .title(question_title(q))
                .description(question_body(q));
            schema = schema.property(&wire_id, prop, false);
            // 单选题配一个伴随文本字段，客户端据此把“自定义回答”折叠进同一张卡片：
            // 否则 `title` 会被当成问题正文渲染（截图上就是 header + 原始 JSON），
            // 而用户点选项后答复会变成空串——表单被客户端解析失败并静默 decline。
            let companion = format!("{wire_id}__other");
            schema = schema.property(&companion, StringPropertySchema::new(), false);
            companions.push(Some(companion));
        }

        let scope = ElicitationSessionScope::new(session_id.clone());
        let form_mode = ElicitationFormMode::new(scope, schema);
        let request =
            CreateElicitationRequest::new(form_mode, "Please provide the requested information");
        let mut params = serde_json::to_value(&request).unwrap_or_default();

        // EnumOption only has const+title, no description field.
        // Inject description into each option's JSON so the TUI can read it.
        inject_option_descriptions(&mut params, &requests, &wire_ids);

        match send_request("elicitation/create", params).await {
            Ok(response) => match serde_json::from_value::<CreateElicitationResponse>(response) {
                Ok(resp) => match resp.action {
                    ElicitationAction::Accept(accept) => {
                        let content = accept.content.unwrap_or_default();
                        let answers: Vec<QuestionAnswer> = requests
                            .into_iter()
                            .zip(wire_ids.iter().zip(companions.iter()))
                            .map(|(q, (wire_id, companion))| {
                                let answer = map_elicitation_answer(q, wire_id, &content);
                                merge_custom_answer(answer, &content, companion.as_deref())
                            })
                            .collect();
                        InteractionResponse::Answers(answers)
                    }
                    ElicitationAction::Decline | ElicitationAction::Cancel => {
                        tracing::info!("Elicitation declined/cancelled by user");
                        InteractionResponse::Answers(empty_answers(requests))
                    }
                    _ => {
                        tracing::warn!("Unknown elicitation action, returning empty answers");
                        InteractionResponse::Answers(empty_answers(requests))
                    }
                },
                Err(e) => {
                    tracing::warn!(error = %e, "Failed to parse elicitation response");
                    InteractionResponse::Answers(empty_answers(requests))
                }
            },
            Err(e) => {
                tracing::warn!(error = %e, "Elicitation request failed, returning empty answers");
                InteractionResponse::Answers(empty_answers(requests))
            }
        }
    }
}

// ─── helpers ────────────────────────────────────────────────────────────────────

fn map_permission_response(resp: RequestPermissionResponse) -> ApprovalDecision {
    match resp.outcome {
        RequestPermissionOutcome::Selected(selected) => {
            let SelectedPermissionOutcome { option_id, .. } = selected;
            match option_id.0.as_ref() {
                // `source` 携带放行作用域：`once` 逐次批准、`session` 本会话免问。
                // 中间件据此决定是否写入 ApprovalMemory。
                "allow_once" => ApprovalDecision::Approve {
                    source: Some("once".to_string()),
                },
                "allow_always" => ApprovalDecision::Approve {
                    source: Some("session".to_string()),
                },
                _ => ApprovalDecision::Reject {
                    reason: format!("User selected {option_id}"),
                    source: None,
                },
            }
        }
        RequestPermissionOutcome::Cancelled => ApprovalDecision::Reject {
            reason: "Cancelled by user".into(),
            source: None,
        },
        _ => ApprovalDecision::Reject {
            reason: "Unknown response".into(),
            source: None,
        },
    }
}

/// 表单里显示的短标题：`header` 是模型给的 UI Tab 名（≤12 字符），正文另有字段承载。
fn question_title(q: &QuestionItem) -> String {
    let header = q.header.trim();
    if header.is_empty() {
        q.question.trim().to_string()
    } else {
        header.to_string()
    }
}

/// 表单里显示的问题正文。缺了它客户端会回落到整张表单的通用提示语，
/// 用户就只能看到一个光秃秃的 `header`。
fn question_body(q: &QuestionItem) -> String {
    let question = q.question.trim();
    if question.is_empty() {
        question_title(q)
    } else {
        question.to_string()
    }
}

/// 客户端应答以 `wire_id` 为键，回填时仍还原成上游原始 id。
fn map_elicitation_answer(
    q: QuestionItem,
    wire_id: &str,
    content: &std::collections::BTreeMap<String, ElicitationContentValue>,
) -> QuestionAnswer {
    let mut selected = Vec::new();
    let mut text = None;

    if let Some(val) = content.get(wire_id) {
        match val {
            ElicitationContentValue::String(s) => {
                if q.multi_select {
                    selected.push(s.clone());
                } else {
                    text = Some(s.clone());
                }
            }
            ElicitationContentValue::StringArray(arr) => {
                selected = arr.clone();
            }
            ElicitationContentValue::Boolean(b) => {
                text = Some(b.to_string());
            }
            ElicitationContentValue::Integer(n) => {
                text = Some(n.to_string());
            }
            ElicitationContentValue::Number(n) => {
                text = Some(n.to_string());
            }
            _ => {
                // Non-exhaustive: future variants default to text
                text = None;
            }
        }
    }

    QuestionAnswer {
        id: q.id,
        selected,
        text,
    }
}

/// 单选答案归一：客户端把用户键入的自定义回答写在 `<id>__other` 伴随字段里，
/// 主字段此时装的是选项值或标题，要丢掉以免两段内容混进同一条回答。
fn merge_custom_answer(
    answer: QuestionAnswer,
    content: &std::collections::BTreeMap<String, ElicitationContentValue>,
    companion: Option<&str>,
) -> QuestionAnswer {
    let Some(custom) = companion
        .and_then(|id| content.get(id))
        .and_then(|value| match value {
            ElicitationContentValue::String(text) => Some(text.trim().to_string()),
            _ => None,
        })
        .filter(|text| !text.is_empty())
    else {
        return answer;
    };
    QuestionAnswer {
        id: answer.id,
        selected: Vec::new(),
        text: Some(custom),
    }
}

/// 规范化下发给客户端的提问 id。
///
/// 客户端（T3）要求 id 首尾无空白，否则整张表单解析失败并直接 decline；
/// 空 id 无处回填，重复 id 会让表单属性互相覆盖而丢题。这几种情况都退化为
/// 按序号命名的 id，原 id 回填时仍还原。
fn unique_question_id(raw: &str, index: usize, taken: &[String]) -> String {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && !taken.iter().any(|used| used == trimmed) {
        return trimmed.to_string();
    }
    let mut suffix = index + 1;
    loop {
        let candidate = if trimmed.is_empty() {
            format!("question_{suffix}")
        } else {
            format!("{trimmed}_{suffix}")
        };
        if !taken.iter().any(|used| used == &candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

/// 日志里保留多少字符的客户端响应/错误载荷。
const RESPONSE_LOG_LIMIT: usize = 1200;

/// 按字符边界截断，避免把 CJK 或多字节字符切坏（`&s[..n]` 会 panic）。
fn truncate_for_log(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

/// 把客户端返回的 ACP 错误整理成一行可读文本。
///
/// `AcpError` 的 `Display` 只有 code 和 message，而客户端（如 T3）会把真实成因
/// 塞在 `data` 里——例如 handler 内部抛错时的 cause（"no active turn" 之类）。
/// 只打印 Display 会让最关键的线索静默消失，排障时只能靠猜。
fn describe_acp_error(error: &AcpError) -> String {
    let mut text = format!("[{}] {}", error.code, error.message);
    if let Some(data) = &error.data {
        text.push_str(" | data=");
        text.push_str(&truncate_for_log(&data.to_string(), RESPONSE_LOG_LIMIT));
    }
    text
}

/// 为每道问题保留原始 id，供取消和不支持表单的客户端回填。
pub fn empty_answers(requests: Vec<QuestionItem>) -> Vec<QuestionAnswer> {
    requests
        .into_iter()
        .map(|q| QuestionAnswer {
            id: q.id,
            selected: vec![],
            text: Some(String::new()),
        })
        .collect()
}

/// Inject `description` from `QuestionOption` into the serialized JSON's
/// `oneOf`/`anyOf` arrays. `EnumOption` (external crate) only has `const` + `title`,
/// so we patch the JSON value post-serialization.
fn inject_option_descriptions(
    params: &mut serde_json::Value,
    requests: &[QuestionItem],
    wire_ids: &[String],
) {
    let Some(props) = params
        .get_mut("requestedSchema")
        .and_then(|s| s.get_mut("properties"))
        .and_then(|p| p.as_object_mut())
    else {
        return;
    };

    for (q, wire_id) in requests.iter().zip(wire_ids) {
        if q.options.is_empty() {
            continue;
        }
        let Some(prop) = props.get_mut(wire_id) else {
            continue;
        };
        let key = if prop.get("type").and_then(|t| t.as_str()) == Some("array") {
            "anyOf" // MultiSelectPropertySchema: items.anyOf
        } else {
            "oneOf" // StringPropertySchema: oneOf
        };
        // For array type, options are nested under "items"
        let container = if key == "anyOf" {
            prop.get_mut("items").and_then(|i| i.as_object_mut())
        } else {
            prop.as_object_mut()
        };
        let Some(container) = container else {
            continue;
        };
        if let Some(arr) = container.get_mut(key).and_then(|v| v.as_array_mut()) {
            for (opt_json, opt_data) in arr.iter_mut().zip(q.options.iter()) {
                if let Some(desc) = &opt_data.description {
                    opt_json["description"] = serde_json::Value::String(desc.clone());
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "transport_broker_test.rs"]
mod tests;
