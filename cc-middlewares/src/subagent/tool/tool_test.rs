use super::*;
use crate::claude_agent_parser::ToolsValue;
use crate::subagent::background::BackgroundTaskStatus;
use cc_agent::{
    agent::react::{ReactLLM, Reasoning},
    messages::BaseMessage,
    tools::BaseTool,
};
use parking_lot::RwLock;
use std::sync::Arc;
use tempfile::tempdir;

// Mock LLM: returns final answer directly
struct EchoLLM;

#[async_trait::async_trait]
impl ReactLLM for EchoLLM {
    async fn generate_reasoning(
        &self,
        messages: &[BaseMessage],
        _tools: &[&dyn BaseTool],
        _streaming: Option<cc_agent::llm::types::StreamingContext>,
    ) -> cc_agent::error::AgentResult<Reasoning> {
        let last = messages.last().map(|m| m.content()).unwrap_or_default();
        Ok(Reasoning::with_answer("", format!("echo: {}", last)))
    }
}

#[tokio::test]
async fn attached_subagent_returns_result_in_the_tool_call_once() {
    let dir = tempdir().unwrap();
    let (notification_tx, mut notifications) = tokio::sync::mpsc::unbounded_channel();
    let (event_tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let registry = Arc::new(crate::subagent::BackgroundTaskRegistry::new(
        notification_tx,
    ));
    let tool = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_| Box::new(EchoLLM)),
        dir.path().to_string_lossy().into_owned(),
    )
    .with_background_registry(registry.clone())
    .with_bg_event_sender(event_tx)
    .with_attached_result(true);

    let output = tool
        .invoke(serde_json::json!({"subagent_type": "general-purpose", "prompt": "verify"}))
        .await
        .unwrap();
    assert!(output.contains("echo: verify"), "{output}");
    assert_eq!(registry.active_count(), 0);
    assert!(notifications.try_recv().is_err());
    let mut stopped = false;
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(
            event,
            cc_agent::agent::events::AgentEvent::BackgroundTaskCompleted(_)
        ));
        stopped |= matches!(
            event,
            cc_agent::agent::events::AgentEvent::SubagentStopped { .. }
        );
    }
    assert!(stopped);
}

fn make_tool(name: &'static str) -> Arc<dyn BaseTool> {
    struct DummyTool(&'static str);

    #[async_trait::async_trait]
    impl BaseTool for DummyTool {
        fn name(&self) -> &str {
            self.0
        }
        fn description(&self) -> &str {
            "dummy"
        }
        fn parameters(&self) -> serde_json::Value {
            serde_json::json!({})
        }
        async fn invoke(
            &self,
            _input: serde_json::Value,
        ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
            Ok(format!("{} result", self.0))
        }
    }

    Arc::new(DummyTool(name))
}

fn make_subagent_tool(parent_tools: Vec<Arc<dyn BaseTool>>) -> SubAgentTool {
    SubAgentTool::new(
        Arc::new(parent_tools),
        None,
        Arc::new(|_: Option<&str>| Box::new(EchoLLM) as Box<dyn ReactLLM + Send + Sync>),
        "/tmp".to_string(),
    )
}

/// 构造一条最小可用的 hook 注册项（只关心 event + hook 本体）。
fn make_registered_hook(event: HookEvent, hook: crate::hooks::types::HookType) -> RegisteredHook {
    RegisteredHook {
        hook,
        event,
        matcher: None,
        plugin_name: "test-plugin".to_string(),
        plugin_id: "test-plugin-id".to_string(),
        plugin_root: std::path::PathBuf::from("/tmp/test-plugin"),
        plugin_data_dir: std::path::PathBuf::from("/tmp/test-plugin-data"),
        plugin_options: std::collections::HashMap::new(),
    }
}

/// 生产**只有后台模式**：测试把「附加注册表 → 启动 → 等完成」合成一次调用。
///
/// 用例继续断言执行语义（工具/权限/上下文继承），不必被后台管道细节淹没；
/// 需要观察事件或取消的用例用 `start_subagent` / `await_completion` 自行编排。
fn attach_background(
    tool: &SubAgentTool,
) -> (
    SubAgentTool,
    tokio::sync::mpsc::UnboundedReceiver<cc_agent::agent::events::BackgroundTaskResult>,
) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let tool = tool.clone().with_background_registry(Arc::new(
        crate::subagent::background::BackgroundTaskRegistry::new(tx),
    ));
    (tool, rx)
}

/// 启动后台子 Agent（不等待完成），返回「已启动」提示串。
async fn start_subagent(
    tool: &SubAgentTool,
    input: serde_json::Value,
) -> (
    String,
    tokio::sync::mpsc::UnboundedReceiver<cc_agent::agent::events::BackgroundTaskResult>,
) {
    let (tool, rx) = attach_background(tool);
    let started = tool
        .invoke(input)
        .await
        .expect("子 Agent 必须能启动后台任务");
    assert!(
        started.starts_with("Background task"),
        "子 Agent 只有后台模式，返回应是启动提示：{started}"
    );
    (started, rx)
}

/// 等待后台子 Agent 完成结果。
async fn await_completion(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<cc_agent::agent::events::BackgroundTaskResult>,
) -> cc_agent::agent::events::BackgroundTaskResult {
    tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv())
        .await
        .expect("后台子 Agent 应在超时内完成")
        .expect("后台通道应给出完成结果")
}

/// 启动并等待完成，返回子 Agent 的最终输出文本。
async fn run_subagent(tool: &SubAgentTool, input: serde_json::Value) -> String {
    let (_started, mut rx) = start_subagent(tool, input).await;
    await_completion(&mut rx).await.output
}

#[test]
fn test_tool_name() {
    let t = make_subagent_tool(vec![]);
    assert_eq!(t.name(), "Agent");
}

#[test]
fn test_agent_parameters_required_is_prompt_only() {
    let t = make_subagent_tool(vec![]);
    let params = t.parameters();
    // `prompt` **不再**写入 schema 的 required：action=stop 时无需 prompt，
    // 若强制必填，模型会为通过校验而凭空编造 prompt（PRD §4.4.1）。
    // 必填性下沉到 invoke 内按 action 分支校验，由下方用例守住。
    assert!(
        params
            .get("required")
            .is_none_or(|r| r.as_array().is_none_or(|a| a.is_empty())),
        "prompt 不得出现在 required（会波及 action=stop）：{params:?}"
    );
    let props = params["properties"].as_object().unwrap();
    assert!(props.contains_key("prompt"), "prompt 仍应声明在 properties");
    assert!(
        props.contains_key("action") && props.contains_key("task_id"),
        "action / task_id 必须声明，否则模型发现不了停止能力"
    );
    assert_eq!(
        props["action"]["enum"].as_array().unwrap().len(),
        2,
        "action 应为 spawn|stop 两值"
    );
}

/// `action="stop"` 缺少 `task_id` 必须报错，且错误可读、可操作。
#[tokio::test]
async fn test_agent_stop_without_task_id_errors() {
    let t = make_subagent_tool(vec![]);
    let err = t
        .invoke(serde_json::json!({"action": "stop"}))
        .await
        .expect_err("action=stop 缺 task_id 必须失败");
    assert!(
        err.to_string().contains("task_id"),
        "错误信息应指明缺少 task_id：{err}"
    );
}

/// `action="stop"` 时**不需要** `prompt`：缺失 prompt 不应因 action=spawn 的校验而报错。
#[tokio::test]
async fn test_agent_stop_does_not_require_prompt() {
    let t = make_subagent_tool(vec![]);
    let err = t
        .invoke(serde_json::json!({"action": "stop", "task_id": "bg-nonexistent"}))
        .await
        .expect_err("无注册表时必须失败");
    let msg = err.to_string();
    assert!(
        !msg.contains("missing required parameter prompt"),
        "action=stop 不应要求 prompt：{msg}"
    );
}

/// 未知 action 必须报错，而不是静默当作 spawn 执行。
#[tokio::test]
async fn test_agent_unknown_action_errors() {
    let t = make_subagent_tool(vec![]);
    let err = t
        .invoke(serde_json::json!({"action": "explode", "prompt": "x"}))
        .await
        .expect_err("未知 action 必须失败");
    assert!(
        err.to_string().contains("unknown action"),
        "错误信息应指明 action 非法：{err}"
    );
}

/// Verify error returned when prompt parameter is missing
#[tokio::test]
async fn test_agent_prompt_missing_returns_error() {
    let dir = tempdir().unwrap();
    let agents_dir = dir.path().join(".claude").join("agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("test-agent.md"),
        "---\nname: test-agent\ndescription: A test agent\n---\n\nYou are a test agent.\n",
    )
    .unwrap();

    let t = make_subagent_tool(vec![]);
    let result = t
        .invoke(serde_json::json!({
            "subagent_type": "test-agent",
            "cwd": dir.path().to_str().unwrap()
        }))
        .await;
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("prompt"),
        "Should return missing prompt error: {}",
        err_msg
    );
}

/// Verify error returned when subagent_type parameter is missing and fork is not set
#[tokio::test]
async fn test_agent_subagent_type_missing_returns_error() {
    let t = make_subagent_tool(vec![]);
    let result = t
        .invoke(serde_json::json!({
            "prompt": "do something"
        }))
        .await;
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("subagent_type") || err_msg.contains("fork"),
        "Should return missing subagent_type error with fork hint: {}",
        err_msg
    );
}

/// Verify subagent_type="fork" is treated as fork:true (common LLM mistake)
#[tokio::test]
async fn test_subagent_type_fork_treated_as_fork_mode() {
    let parent_messages: Arc<RwLock<Vec<BaseMessage>>> = Arc::new(RwLock::new(Vec::new()));
    parent_messages.write().push(BaseMessage::human("Hello"));

    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_: Option<&str>| Box::new(EchoLLM) as Box<dyn ReactLLM + Send + Sync>),
        "/tmp".to_string(),
    )
    .with_parent_messages(parent_messages);

    // subagent_type: "fork" should trigger fork mode, NOT try to load an agent named "fork"
    let result = run_subagent(
        &t,
        serde_json::json!({
            "subagent_type": "fork",
            "prompt": "do something"
        }),
    )
    .await;
    assert!(
        result.contains("echo") || result.contains("Fork") || result.contains("fork-done"),
        "subagent_type='fork' should trigger fork mode: {}",
        result
    );
}

#[tokio::test]
async fn test_tool_agent_not_found() {
    let t = make_subagent_tool(vec![]);
    let result = t
        .invoke(serde_json::json!({
            "subagent_type": "nonexistent-agent",
            "prompt": "do something",
            "cwd": "/tmp"
        }))
        .await;
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("cannot find"),
        "Should return not found error: {}",
        err_msg
    );
}

#[tokio::test]
async fn test_tool_filter_inherit_all() {
    // tools is Empty -> inherit all parent tools, but exclude Agent
    let parent_tools = vec![
        make_tool("Read"),
        make_tool("Write"),
        make_tool("Agent"), // this should be excluded
    ];
    let t = make_subagent_tool(parent_tools);

    let allowed = ToolsValue::Empty;
    let disallowed = ToolsValue::Empty;
    let filtered = t.filter_tools(&allowed, &disallowed);
    let names: Vec<&str> = filtered.iter().map(|t| t.name()).collect();

    assert!(names.contains(&"Read"));
    assert!(names.contains(&"Write"));
    assert!(!names.contains(&"Agent"), "Agent should not be inherited");
}

#[test]
fn test_tool_filter_allowlist() {
    // tools has value -> only keep specified tools
    let parent_tools = vec![make_tool("Read"), make_tool("Write"), make_tool("Glob")];
    let t = make_subagent_tool(parent_tools);

    let allowed = ToolsValue::List(vec!["Read".to_string(), "Glob".to_string()]);
    let disallowed = ToolsValue::Empty;
    let filtered = t.filter_tools(&allowed, &disallowed);
    let names: Vec<&str> = filtered.iter().map(|t| t.name()).collect();

    assert!(names.contains(&"Read"));
    assert!(names.contains(&"Glob"));
    assert!(
        !names.contains(&"Write"),
        "Write not in allowlist should be excluded"
    );
}

#[test]
fn test_tool_filter_disallow() {
    // disallowedTools -> exclude from inherited set
    let parent_tools = vec![make_tool("Read"), make_tool("Write"), make_tool("Edit")];
    let t = make_subagent_tool(parent_tools);

    let allowed = ToolsValue::Empty;
    let disallowed = ToolsValue::List(vec!["Write".to_string(), "Edit".to_string()]);
    let filtered = t.filter_tools(&allowed, &disallowed);
    let names: Vec<&str> = filtered.iter().map(|t| t.name()).collect();

    assert!(names.contains(&"Read"));
    assert!(
        !names.contains(&"Write"),
        "Write in disallow list should be excluded"
    );
    assert!(
        !names.contains(&"Edit"),
        "Edit in disallow list should be excluded"
    );
}

#[test]
fn test_tool_filter_wildcard_star() {
    // tools: "*" -> inherit all parent tools (same as Empty), but still exclude Agent
    let parent_tools = vec![
        make_tool("Read"),
        make_tool("Write"),
        make_tool("Bash"),
        make_tool("Agent"), // should still be excluded
    ];
    let t = make_subagent_tool(parent_tools);

    let allowed = ToolsValue::List(vec!["*".to_string()]);
    let disallowed = ToolsValue::Empty;
    let filtered = t.filter_tools(&allowed, &disallowed);
    let names: Vec<&str> = filtered.iter().map(|t| t.name()).collect();

    assert!(
        names.contains(&"Read"),
        "Read should be inherited with tools: *"
    );
    assert!(
        names.contains(&"Write"),
        "Write should be inherited with tools: *"
    );
    assert!(
        names.contains(&"Bash"),
        "Bash should be inherited with tools: *"
    );
    assert!(
        !names.contains(&"Agent"),
        "Agent should still be excluded even with tools: *"
    );
}

#[test]
fn test_tool_filter_wildcard_star_with_disallowed() {
    // tools: "*" + disallowedTools -> inherit all except disallowed
    let parent_tools = vec![
        make_tool("Read"),
        make_tool("Write"),
        make_tool("Edit"),
        make_tool("Bash"),
    ];
    let t = make_subagent_tool(parent_tools);

    let allowed = ToolsValue::List(vec!["*".to_string()]);
    let disallowed = ToolsValue::List(vec!["Write".to_string(), "Edit".to_string()]);
    let filtered = t.filter_tools(&allowed, &disallowed);
    let names: Vec<&str> = filtered.iter().map(|t| t.name()).collect();

    assert!(names.contains(&"Read"), "Read should be inherited");
    assert!(names.contains(&"Bash"), "Bash should be inherited");
    assert!(
        !names.contains(&"Write"),
        "Write in disallow list should be excluded even with tools: *"
    );
    assert!(
        !names.contains(&"Edit"),
        "Edit in disallow list should be excluded even with tools: *"
    );
}

#[tokio::test]
async fn test_tool_executes_with_valid_agent_file() {
    let dir = tempdir().unwrap();
    let agents_dir = dir.path().join(".claude").join("agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("test-agent.md"),
        "---\nname: test-agent\ndescription: A test agent\n---\n\nYou are a test agent.\n",
    )
    .unwrap();

    let t = make_subagent_tool(vec![]);
    let result = run_subagent(
        &t,
        serde_json::json!({
            "subagent_type": "test-agent",
            "prompt": "hello",
            "cwd": dir.path().to_str().unwrap()
        }),
    )
    .await;
    // EchoLLM returns echo: hello
    assert!(
        result.contains("echo"),
        "Should receive sub-agent output: {}",
        result
    );
}

/// Verify Agent reserved fields (isolation/run_in_background/description/name) don't affect execution
#[tokio::test]
async fn test_agent_worktree_isolation_requires_git_repository() {
    let dir = tempdir().unwrap();
    let agents_dir = dir.path().join(".claude").join("agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("test-agent.md"),
        "---
name: test-agent
description: A test agent
---

You are a test agent.
",
    )
    .unwrap();

    let (tool, _rx) = attach_background(&make_subagent_tool(vec![]));
    let error = tool
        .invoke(serde_json::json!({
            "prompt": "hello",
            "subagent_type": "test-agent",
            "isolation": "worktree",
            "cwd": dir.path().to_str().unwrap()
        }))
        .await
        .expect_err("非 git 目录必须拒绝 worktree 隔离");

    assert!(
        error.to_string().contains("isolation worktree"),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn test_agent_reserved_fields_parsed() {
    let dir = tempdir().unwrap();
    let agents_dir = dir.path().join(".claude").join("agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("test-agent.md"),
        "---\nname: test-agent\ndescription: A test agent\n---\n\nYou are a test agent.\n",
    )
    .unwrap();

    let t = make_subagent_tool(vec![]);
    let result = run_subagent(
        &t,
        serde_json::json!({
            "prompt": "hello",
            "subagent_type": "test-agent",
            "description": "test desc",
            "name": "test-alias",
            "run_in_background": true,
            "cwd": dir.path().to_str().unwrap()
        }),
    )
    .await;
    // name / run_in_background 不影响执行，仍应正常返回
    assert!(
        result.contains("echo"),
        "Should execute normally: {}",
        result
    );
}

#[tokio::test]
async fn test_agent_tool_in_list() {
    // Verify SubAgentTool's tool name is correct, can join tool list
    let t = make_subagent_tool(vec![]);
    assert_eq!(t.name(), "Agent");
    let def = t.definition();
    assert_eq!(def.name, "Agent");
}

/// Recursion prevention: even if agent.md tools field explicitly includes Agent, it must be excluded
#[test]
fn test_agent_excluded_even_when_explicitly_allowed() {
    let parent_tools = vec![
        make_tool("Read"),
        make_tool("Agent"), // parent tool set has Agent
    ];
    let t = make_subagent_tool(parent_tools);

    // agent.md has tools: ["Agent", "Read"]
    let allowed = ToolsValue::List(vec!["Agent".to_string(), "Read".to_string()]);
    let disallowed = ToolsValue::Empty;
    let filtered = t.filter_tools(&allowed, &disallowed);
    let names: Vec<&str> = filtered.iter().map(|t| t.name()).collect();

    assert!(names.contains(&"Read"), "Read should be kept");
    assert!(
        !names.contains(&"Agent"),
        "Agent must be excluded even when explicitly in allowlist (recursion prevention)"
    );
}

/// tools/disallowedTools filtering: case-insensitive (users often write PascalCase)
#[test]
fn test_tool_filter_case_insensitive() {
    let parent_tools = vec![make_tool("Read"), make_tool("Write"), make_tool("Glob")];
    let t = make_subagent_tool(parent_tools);

    // User writes different cases in agent.md: tools: READ, glob
    let allowed = ToolsValue::List(vec!["READ".to_string(), "glob".to_string()]);
    let disallowed = ToolsValue::Empty;
    let filtered = t.filter_tools(&allowed, &disallowed);
    let names: Vec<&str> = filtered.iter().map(|t| t.name()).collect();

    assert!(
        names.contains(&"Read"),
        "Case-insensitive: READ should match Read"
    );
    assert!(
        names.contains(&"Glob"),
        "Case-insensitive: glob should match Glob"
    );
    assert!(
        !names.contains(&"Write"),
        "Write not in allowlist should be excluded"
    );

    // disallowedTools case-insensitive
    let allowed2 = ToolsValue::Empty;
    let disallowed2 = ToolsValue::List(vec!["WRITE".to_string()]);
    let filtered2 = t.filter_tools(&allowed2, &disallowed2);
    let names2: Vec<&str> = filtered2.iter().map(|t| t.name()).collect();

    assert!(names2.contains(&"Read"));
    assert!(names2.contains(&"Glob"));
    assert!(
        !names2.contains(&"Write"),
        "WRITE should case-insensitively exclude Write"
    );
}

/// Recursion prevention: Agent in disallowedTools is redundant but should not error
#[test]
fn test_agent_excluded_when_in_disallowed() {
    let parent_tools = vec![make_tool("Read"), make_tool("Agent")];
    let t = make_subagent_tool(parent_tools);

    let allowed = ToolsValue::Empty;
    let disallowed = ToolsValue::List(vec!["Agent".to_string()]);
    let filtered = t.filter_tools(&allowed, &disallowed);
    let names: Vec<&str> = filtered.iter().map(|t| t.name()).collect();

    assert!(names.contains(&"Read"));
    assert!(!names.contains(&"Agent"), "Agent should not appear");
}

/// Verify with_system_builder correctly injects system prompt
#[tokio::test]
async fn test_system_builder_injects_system_message() {
    let dir = tempdir().unwrap();
    let agents_dir = dir.path().join(".claude").join("agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("tone-test.md"),
        "---\nname: tone-test\ndescription: Test tone injection\n---\n\nYou are a tone tester.\n",
    )
    .unwrap();

    // LLM echoes system message content
    struct SystemEchoLLM;
    #[async_trait::async_trait]
    impl ReactLLM for SystemEchoLLM {
        async fn generate_reasoning(
            &self,
            messages: &[BaseMessage],
            _tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            // Find system message and return its content
            let system_content = messages
                .iter()
                .find(|m| matches!(m, BaseMessage::System { .. }))
                .map(|m| m.content())
                .unwrap_or_else(|| "no-system".to_string());
            Ok(Reasoning::with_answer(
                "",
                format!("system={system_content}"),
            ))
        }
    }

    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_: Option<&str>| Box::new(SystemEchoLLM) as Box<dyn ReactLLM + Send + Sync>),
        dir.path().to_str().unwrap().to_string(),
    )
    .with_system_builder(Arc::new(|_overrides, _cwd, _tools| {
        "tone: be concise".to_string()
    }));

    let result = run_subagent(
        &t,
        serde_json::json!({
            "subagent_type": "tone-test",
            "prompt": "hello",
            "cwd": dir.path().to_str().unwrap()
        }),
    )
    .await;
    assert!(
        result.contains("tone: be concise"),
        "System prompt should be injected: {}",
        result
    );
}

/// Verify SkillPreloadMiddleware is correctly registered when agent.md contains skills field
/// LLM received messages should contain "(system: preloaded skill file)"
#[tokio::test]
async fn test_skill_preload_registered() {
    let dir = tempdir().unwrap();
    let agents_dir = dir.path().join(".claude").join("agents");
    let skills_dir = dir.path().join(".claude").join("skills").join("test-skill");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::create_dir_all(&skills_dir).unwrap();

    // agent.md with skills field
    std::fs::write(
            agents_dir.join("skill-user.md"),
            "---\nname: skill-user\ndescription: Uses skills\nskills:\n  - test-skill\n---\n\nYou use skills.\n",
        )
        .unwrap();

    // SKILL.md content
    std::fs::write(
            skills_dir.join("SKILL.md"),
            "---\nname: 'test-skill'\ndescription: 'A test skill'\n---\n\n# Test Skill\n\nThis is the test skill content.\n",
        )
        .unwrap();

    // LLM searches all messages for skill content in tool results
    struct SkillPreloadCheckLLM;
    #[async_trait::async_trait]
    impl ReactLLM for SkillPreloadCheckLLM {
        async fn generate_reasoning(
            &self,
            messages: &[BaseMessage],
            _tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            let found = messages.iter().any(|m| m.content().contains("Test Skill"));
            Ok(Reasoning::with_answer(
                "",
                if found {
                    "skill_preload_found"
                } else {
                    "skill_preload_not_found"
                },
            ))
        }
    }

    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_: Option<&str>| {
            Box::new(SkillPreloadCheckLLM) as Box<dyn ReactLLM + Send + Sync>
        }),
        dir.path().to_str().unwrap().to_string(),
    );

    let result = run_subagent(
        &t,
        serde_json::json!({
            "subagent_type": "skill-user",
            "prompt": "test task",
            "cwd": dir.path().to_str().unwrap()
        }),
    )
    .await;

    assert!(
        result.contains("skill_preload_found"),
        "LLM should receive message containing 'preloaded skill file', actual result: {}",
        result
    );
}

#[test]
fn test_agent_description_extended() {
    let t = make_subagent_tool(vec![]);
    let desc = t.description();
    assert!(
        desc.contains("Usage:"),
        "description should contain Usage section"
    );
    assert!(
        desc.contains("sub-agent") || desc.contains("sub agent"),
        "description should mention sub-agent"
    );
    assert!(
        desc.contains("isolated") || desc.contains("isolation"),
        "description should mention context isolation"
    );
    assert!(
        desc.contains("inherited conversation snapshot"),
        "description should describe fork snapshots"
    );
    assert!(
        desc.len() > 300,
        "description should be extended multi-paragraph text"
    );
}

/// Verify overrides_from_agent_def correctly extracts AgentOverrides from parsed data
#[test]
fn test_overrides_from_agent_def_with_all_fields() {
    let ov = SubAgentTool::overrides_from_agent_def(
        "You are a reviewer.",
        &Some("Be thorough.".to_string()),
        &Some("Proactively suggest.".to_string()),
    );
    let ov = ov.unwrap();
    assert_eq!(ov.persona.as_deref().unwrap(), "You are a reviewer.");
    assert_eq!(ov.tone.as_deref().unwrap(), "Be thorough.");
    assert_eq!(ov.proactiveness.as_deref().unwrap(), "Proactively suggest.");
}

#[test]
fn test_overrides_from_agent_def_empty() {
    let ov = SubAgentTool::overrides_from_agent_def("", &None, &None);
    assert!(ov.is_none(), "All-empty fields should return None");
}

#[test]
fn test_overrides_from_agent_def_persona_only() {
    let ov = SubAgentTool::overrides_from_agent_def("I am a helper.", &None, &None);
    let ov = ov.unwrap();
    assert_eq!(ov.persona.as_deref().unwrap(), "I am a helper.");
    assert!(ov.tone.is_none());
    assert!(ov.proactiveness.is_none());
}

/// Verify cancellation token can interrupt sub-agent execution
#[tokio::test]
async fn test_cancel_token_interrupts_subagent() {
    let dir = tempdir().unwrap();
    let agents_dir = dir.path().join(".claude").join("agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("forever.md"),
        "---\nname: forever\ndescription: Runs forever\n---\n\nYou run forever.\n",
    )
    .unwrap();

    // LLM always calls a never-registered tool, causing ToolNotFound but no infinite loop
    struct ToolNotFoundLLM;
    #[async_trait::async_trait]
    impl ReactLLM for ToolNotFoundLLM {
        async fn generate_reasoning(
            &self,
            messages: &[BaseMessage],
            _tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            if messages
                .iter()
                .any(|m| matches!(m, BaseMessage::Tool { .. }))
            {
                Ok(Reasoning::with_answer("", "done"))
            } else {
                Ok(Reasoning::with_tools(
                    "call missing",
                    vec![cc_agent::agent::react::ToolCall::new(
                        "id1",
                        "nonexistent",
                        serde_json::json!({}),
                    )],
                ))
            }
        }
    }

    // 后台模式下的取消走注册表：`registry.cancel(task_id)` → 取消该子 Agent 的
    // CancellationToken（父级 token 对后台任务无效）→ 执行体以 Interrupted 收尾。
    //
    // 观测点说明（#829）：停止态不再通过 notification 通道上报，因此这里改为
    // 轮询 registry 的终态快照来确认「执行体已收尾、槽位已释放」——
    // 这正是本用例要验证的取消链路有效性，通知只是过去的观测手段。
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let registry = Arc::new(crate::subagent::background::BackgroundTaskRegistry::new(tx));
    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_: Option<&str>| Box::new(ToolNotFoundLLM) as Box<dyn ReactLLM + Send + Sync>),
        dir.path().to_str().unwrap().to_string(),
    )
    .with_background_registry(Arc::clone(&registry));

    let started = t
        .invoke(serde_json::json!({
            "subagent_type": "forever",
            "prompt": "run",
            "cwd": dir.path().to_str().unwrap()
        }))
        .await
        .expect("应能启动后台任务");
    let task_id = started
        .split_whitespace()
        .nth(2)
        .expect("启动提示应含 task_id")
        .to_string();
    assert!(
        task_id.starts_with("bg-"),
        "后台任务 id 形如 bg-xxx：{task_id}"
    );

    registry.cancel(&task_id).expect("活跃任务应可取消");
    // 轮询等待取消链路收尾：终态标记为 Stopped 即证明执行体已被中断并完成清理。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut snapshot = None;
    while std::time::Instant::now() < deadline {
        if let Ok(s) = registry.status(&task_id) {
            if s.status == BackgroundTaskStatus::Stopped {
                snapshot = Some(s);
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let snapshot = snapshot.expect("取消后必须在超时内收尾（否则取消链路失效）");
    let output = snapshot.result.unwrap_or_default();
    assert!(
        output.to_lowercase().contains("interrupt"),
        "取消的输出应说明被中断：{output}"
    );
    assert_eq!(registry.active_count(), 0, "取消后必须释放并发槽位");
}

// ─── Fork path tests ────────────────────────────────────────────────────

/// Fork inherits parent messages
#[tokio::test]
async fn test_fork_inherits_parent_messages() {
    let parent_messages: Arc<RwLock<Vec<BaseMessage>>> = Arc::new(RwLock::new(Vec::new()));
    parent_messages.write().push(BaseMessage::human("Hello"));
    parent_messages.write().push(BaseMessage::ai("Hi there"));

    let msg_capture: Arc<std::sync::Mutex<usize>> = Arc::new(std::sync::Mutex::new(0));
    let msg_capture_clone = Arc::clone(&msg_capture);

    struct ForkTestLLM {
        msg_count: Arc<std::sync::Mutex<usize>>,
    }
    #[async_trait::async_trait]
    impl ReactLLM for ForkTestLLM {
        async fn generate_reasoning(
            &self,
            messages: &[BaseMessage],
            _tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            *self.msg_count.lock().unwrap() = messages.len();
            Ok(Reasoning::with_answer("", "fork-done"))
        }
    }

    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(move |_: Option<&str>| {
            Box::new(ForkTestLLM {
                msg_count: Arc::clone(&msg_capture_clone),
            }) as Box<dyn ReactLLM + Send + Sync>
        }),
        "/tmp".to_string(),
    )
    .with_parent_messages(Arc::clone(&parent_messages));

    let result = run_subagent(
        &t,
        serde_json::json!({
            "fork": true,
            "prompt": "do the thing"
        }),
    )
    .await;

    assert!(
        result.contains("fork-done"),
        "Fork should execute: {}",
        result
    );
    // Messages should include: 2 parent history + 1 system + 1 fork directive (human) = 4+
    let count = *msg_capture.lock().unwrap();
    assert!(
        count >= 3,
        "Fork should receive parent messages (got {})",
        count
    );
}

/// Fork 继承其他工具，但移除 Agent 以保持禁递归约束。
#[tokio::test]
async fn test_fork_registers_inherited_tools_except_agent() {
    let parent_messages: Arc<RwLock<Vec<BaseMessage>>> = Arc::new(RwLock::new(Vec::new()));

    let tools_capture: Arc<std::sync::Mutex<Vec<String>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let tools_capture_clone = Arc::clone(&tools_capture);

    struct ToolsCheckLLM {
        captured: Arc<std::sync::Mutex<Vec<String>>>,
    }
    #[async_trait::async_trait]
    impl ReactLLM for ToolsCheckLLM {
        async fn generate_reasoning(
            &self,
            _messages: &[BaseMessage],
            tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            *self.captured.lock().unwrap() = tools.iter().map(|t| t.name().to_string()).collect();
            Ok(Reasoning::with_answer("", "tools-check"))
        }
    }

    let parent_tools = vec![make_tool("Read"), make_tool("Agent")];

    let t = SubAgentTool::new(
        Arc::new(parent_tools),
        None,
        Arc::new(move |_: Option<&str>| {
            Box::new(ToolsCheckLLM {
                captured: Arc::clone(&tools_capture_clone),
            }) as Box<dyn ReactLLM + Send + Sync>
        }),
        "/tmp".to_string(),
    )
    .with_parent_messages(parent_messages);

    run_subagent(
        &t,
        serde_json::json!({
            "fork": true,
            "prompt": "check tools"
        }),
    )
    .await;

    let captured = tools_capture.lock().unwrap();
    assert!(
        !captured.contains(&"Agent".to_string()),
        "Fork 不得继承 Agent 工具以绕过禁递归约束，实际工具：{:?}",
        *captured
    );
    assert!(
        captured.contains(&"Read".to_string()),
        "Fork should register Read tool, got: {:?}",
        *captured
    );
}

/// Fork without parent_messages returns error
#[tokio::test]
async fn test_fork_without_parent_messages_returns_error() {
    let t = make_subagent_tool(vec![]);

    let result = t
        .invoke(serde_json::json!({
            "fork": true,
            "prompt": "do something"
        }))
        .await;

    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("parent_messages is not set")
            || err_msg.contains("parent message history"),
        "Fork without parent_messages should return error, got: {}",
        err_msg
    );
}

/// Fork system prompt is consistent with system_builder
#[tokio::test]
async fn test_fork_system_prompt_consistent() {
    let parent_messages: Arc<RwLock<Vec<BaseMessage>>> = Arc::new(RwLock::new(Vec::new()));

    let sys_capture: Arc<std::sync::Mutex<String>> = Arc::new(std::sync::Mutex::new(String::new()));
    let sys_capture_clone = Arc::clone(&sys_capture);

    struct SystemCheckLLM {
        captured: Arc<std::sync::Mutex<String>>,
    }
    #[async_trait::async_trait]
    impl ReactLLM for SystemCheckLLM {
        async fn generate_reasoning(
            &self,
            messages: &[BaseMessage],
            _tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            let sys = messages
                .iter()
                .find(|m| matches!(m, BaseMessage::System { .. }))
                .map(|m| m.content())
                .unwrap_or_default();
            *self.captured.lock().unwrap() = sys;
            Ok(Reasoning::with_answer("", "sys-check"))
        }
    }

    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(move |_: Option<&str>| {
            Box::new(SystemCheckLLM {
                captured: Arc::clone(&sys_capture_clone),
            }) as Box<dyn ReactLLM + Send + Sync>
        }),
        "/tmp".to_string(),
    )
    .with_parent_messages(parent_messages)
    .with_system_builder(Arc::new(|_ov, _cwd, _tools| "FORK-TEST-SYSTEM".to_string()));

    run_subagent(
        &t,
        serde_json::json!({
            "fork": true,
            "prompt": "check system"
        }),
    )
    .await;

    let captured = sys_capture.lock().unwrap();
    assert!(
        captured.contains("FORK-TEST-SYSTEM"),
        "Fork system prompt should contain builder output, got: {}",
        *captured
    );
}

/// Fork directive includes RULES
#[tokio::test]
async fn test_fork_directive_includes_rules() {
    let parent_messages: Arc<RwLock<Vec<BaseMessage>>> = Arc::new(RwLock::new(Vec::new()));

    let last_capture: Arc<std::sync::Mutex<String>> =
        Arc::new(std::sync::Mutex::new(String::new()));
    let last_capture_clone = Arc::clone(&last_capture);

    struct DirectiveCheckLLM {
        last: Arc<std::sync::Mutex<String>>,
    }
    #[async_trait::async_trait]
    impl ReactLLM for DirectiveCheckLLM {
        async fn generate_reasoning(
            &self,
            messages: &[BaseMessage],
            _tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            let last = messages.last().map(|m| m.content()).unwrap_or_default();
            *self.last.lock().unwrap() = last;
            Ok(Reasoning::with_answer("", "directive-check"))
        }
    }

    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(move |_: Option<&str>| {
            Box::new(DirectiveCheckLLM {
                last: Arc::clone(&last_capture_clone),
            }) as Box<dyn ReactLLM + Send + Sync>
        }),
        "/tmp".to_string(),
    )
    .with_parent_messages(parent_messages);

    run_subagent(
        &t,
        serde_json::json!({
            "fork": true,
            "prompt": "my directive task"
        }),
    )
    .await;

    let last = last_capture.lock().unwrap();
    assert!(
        last.contains("<fork_directive>"),
        "Fork directive should contain <fork_directive>, got: {}",
        *last
    );
    assert!(
        last.contains("RULES"),
        "Fork directive should contain RULES, got: {}",
        *last
    );
    assert!(
        last.contains("my directive task"),
        "Fork directive should contain the prompt, got: {}",
        *last
    );
}

// ─── build_subagent_middlewares 单元测试 ───────────────────────────────────

use super::{build_subagent_middlewares, SubAgentMiddlewareConfig};

#[test]
fn test_build_middleware_fork_config_without_skill_preload() {
    let middlewares = build_subagent_middlewares(SubAgentMiddlewareConfig::for_fork("/tmp"));
    assert_eq!(middlewares.len(), 4);
    let names: Vec<&str> = middlewares.iter().map(|m| m.name()).collect();
    assert_eq!(
        names,
        vec![
            "AgentsMdMiddleware",
            "SkillsMiddleware",
            "TodoMiddleware",
            "SubAgentPermissionMiddleware"
        ]
    );
}

#[test]
fn test_build_middleware_agent_def_with_empty_skills_skips_skill_preload() {
    let middlewares =
        build_subagent_middlewares(SubAgentMiddlewareConfig::for_agent_def(vec![], "/tmp"));
    assert_eq!(middlewares.len(), 4);
    assert!(!middlewares
        .iter()
        .any(|m| m.name() == "SkillPreloadMiddleware"));
}

#[test]
fn test_build_middleware_agent_def_with_skills_includes_skill_preload() {
    let middlewares = build_subagent_middlewares(SubAgentMiddlewareConfig::for_agent_def(
        vec!["test-skill".to_string()],
        "/tmp",
    ));
    assert_eq!(middlewares.len(), 5);
    let names: Vec<&str> = middlewares.iter().map(|m| m.name()).collect();
    assert_eq!(
        names,
        vec![
            "AgentsMdMiddleware",
            "SkillsMiddleware",
            "SkillPreloadMiddleware",
            "TodoMiddleware",
            "SubAgentPermissionMiddleware"
        ]
    );
}

/// 取子 Agent 链里的 AgentsMdMiddleware 并跑一次注入，返回注入内容（未注入则 None）。
///
/// `state_cwd` 要与真实链路一致——非冻结路径是按 `state.cwd()` 读盘的
/// （`execute_fork` 也是 `AgentState::new(cwd)`）。
async fn subagent_injected_content(
    cfg: SubAgentMiddlewareConfig,
    state_cwd: &str,
) -> Option<String> {
    let middlewares = build_subagent_middlewares(cfg);
    let agents_md = middlewares
        .iter()
        .find(|m| m.name() == "AgentsMdMiddleware")
        .expect("子 Agent 链应含 AgentsMdMiddleware");
    let mut state = cc_agent::agent::state::AgentState::new(state_cwd);
    agents_md.before_agent(&mut state).await.unwrap();
    use cc_agent::agent::state::State as _;
    match state.messages() {
        [] => None,
        msgs => Some(msgs[0].content()),
    }
}

fn inherited(cwd: &str, rendered: &str) -> crate::subagent::InheritedInstructions {
    crate::subagent::InheritedInstructions {
        cwd: Arc::from(cwd),
        rendered: Arc::from(rendered),
    }
}

#[tokio::test]
async fn test_subagent_chain_inherits_frozen_instructions() {
    // cwd 故意选不存在的路径：注入内容只能来自继承的快照，证明**没有**回读磁盘。
    let cwd = "/nonexistent/for/inherit/test";
    let content = subagent_injected_content(
        SubAgentMiddlewareConfig::for_fork(cwd)
            .with_inherited_instructions(Some(inherited(cwd, "INHERITED_RULES"))),
        cwd,
    )
    .await
    .expect("应注入单条 System 消息");
    assert!(content.contains("INHERITED_RULES"), "{content}");
}

#[tokio::test]
async fn test_subagent_empty_frozen_instructions_skip_disk() {
    let directory = tempdir().unwrap();
    std::fs::create_dir(directory.path().join(".git")).unwrap();
    std::fs::write(directory.path().join("AGENTS.md"), "NEW_DISK_RULES").unwrap();
    let cwd = directory.path().to_str().unwrap();
    let content = subagent_injected_content(
        SubAgentMiddlewareConfig::for_fork(cwd)
            .with_inherited_instructions(Some(inherited(cwd, ""))),
        cwd,
    )
    .await;
    assert!(
        content.is_none(),
        "继承空快照的子 Agent 不得重新加载磁盘规则"
    );
}

#[tokio::test]
async fn test_subagent_other_cwd_falls_back_to_disk() {
    // `Agent` 工具的 cwd 是 LLM 可传参：子 Agent 跑在别的项目时，
    // **不能**套用父的指引（否则串味 + 因冻结短路读不到目标项目自己的指引）。
    let dir = tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    std::fs::write(dir.path().join("AGENTS.md"), "CHILD_PROJECT_RULES").unwrap();
    let child_cwd = dir.path().to_str().unwrap();

    let content = subagent_injected_content(
        SubAgentMiddlewareConfig::for_fork(child_cwd)
            .with_inherited_instructions(Some(inherited("/parent/project", "PARENT_RULES"))),
        child_cwd,
    )
    .await
    .expect("应回退读盘并注入目标项目的指引");
    assert!(content.contains("CHILD_PROJECT_RULES"), "{content}");
    assert!(
        !content.contains("PARENT_RULES"),
        "父的指引不得串味: {content}"
    );
}

#[tokio::test]
async fn test_subagent_chain_without_inheritance_reads_disk() {
    // 反向对照：不继承 + cwd 无文件 → 不注入任何消息（旧行为保留）。
    // 必须钉死 user_global：默认配置会去读 `~/.cc-code/AGENTS.md`，
    // 一旦开发机存在该文件，断言就会因环境而变红（本文件其余用例同此约定）。
    let dir = tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    let hermetic = crate::agents_md::AgentsMdConfig {
        user_global_file: dir.path().join("__no_such_global__.md"),
        ..Default::default()
    };
    let config = SubAgentMiddlewareConfig {
        instruction_config: Some(hermetic),
        ..SubAgentMiddlewareConfig::for_fork(dir.path().to_str().unwrap())
    };
    let injected = subagent_injected_content(config, dir.path().to_str().unwrap()).await;
    assert!(injected.is_none(), "无文件不应注入: {injected:?}");
}

#[test]
fn test_build_middleware_order_is_fixed() {
    // 有 skills 时验证完整顺序
    let middlewares = build_subagent_middlewares(SubAgentMiddlewareConfig::for_agent_def(
        vec!["a".to_string()],
        "/tmp",
    ));
    let names: Vec<&str> = middlewares.iter().map(|m| m.name()).collect();
    assert_eq!(
        names,
        vec![
            "AgentsMdMiddleware",
            "SkillsMiddleware",
            "SkillPreloadMiddleware",
            "TodoMiddleware",
            "SubAgentPermissionMiddleware"
        ]
    );
}

/// 回归：抽屉/启动摘要的预览必须用模型给的 `description`，而不是 prompt 首行。
///
/// 真机症状：主时间线的 `2 background agents launched` 摘要里，两个子任务标题
/// 都显示成 `【必须全程用中文思考和回复】`——那是注入给子 Agent 的指令行。
#[test]
fn test_subagent_task_preview_prefers_description_over_prompt_first_line() {
    let preview = subagent_task_preview(
        Some("武汉 sleep 120"),
        "【必须全程用中文思考和回复】\n\n在武汉机器上 sleep 120 秒",
    );
    assert_eq!(preview, "武汉 sleep 120");
}

/// 没有 `description` 时退回 prompt，但必须跳过纯指令行。
#[test]
fn test_subagent_task_preview_skips_instruction_only_line() {
    let preview = subagent_task_preview(
        None,
        "【必须全程用中文思考和回复】\n\n在武汉机器上 sleep 120 秒",
    );
    assert_eq!(preview, "在武汉机器上 sleep 120 秒");
    assert_eq!(
        subagent_task_preview(None, "[respond in Chinese]\nquery Shenzhen weather"),
        "query Shenzhen weather"
    );
}

/// 预览最长 40 字符（抽屉列宽另有截断，这里只防超长 payload 灌进状态）。
#[test]
fn test_subagent_task_preview_truncates_to_40_chars() {
    let preview = subagent_task_preview(Some(&"任".repeat(60)), "");
    assert_eq!(preview.chars().count(), 40);
    assert_eq!(
        subagent_task_preview(None, "   \n  "),
        "",
        "没有可用的行时返回空串"
    );
}

/// 回归：fork 与普通子 Agent 共用构建路径，启动事件的 task_preview 必须同源。
///
/// 曾经 sync fork 硬编码 `task_preview: String::new()`，运行中的分组标题是空白。
#[tokio::test]
async fn test_fork_started_event_preview_comes_from_description() {
    use cc_agent::agent::events::{AgentEvent, AgentEventHandler};

    struct CaptureStartedHandler {
        previews: Arc<std::sync::Mutex<Vec<String>>>,
    }
    #[async_trait::async_trait]
    impl AgentEventHandler for CaptureStartedHandler {
        fn on_event(&self, event: AgentEvent) {
            if let AgentEvent::SubagentStarted { task_preview, .. } = event {
                self.previews.lock().unwrap().push(task_preview);
            }
        }
    }

    let previews: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
    let handler = Arc::new(CaptureStartedHandler {
        previews: Arc::clone(&previews),
    });
    let t = SubAgentTool::new(
        Arc::new(vec![]),
        Some(handler),
        Arc::new(|_: Option<&str>| Box::new(EchoLLM) as Box<dyn ReactLLM + Send + Sync>),
        "/tmp".to_string(),
    )
    .with_parent_messages(Arc::new(RwLock::new(vec![BaseMessage::human("Hello")])));

    run_subagent(
        &t,
        serde_json::json!({
            "fork": true,
            "description": "勾股需求排查",
            "prompt": "【必须全程用中文思考和回答】\n查询需求列表"
        }),
    )
    .await;

    assert_eq!(
        previews.lock().unwrap().as_slice(),
        &["勾股需求排查".to_string()],
        "fork 的启动事件必须带上 description 预览"
    );
}

/// 回归：fork 复用主 Agent 系统提示，不做 agent.md 覆写；普通子 Agent 才吃覆写。
#[tokio::test]
async fn test_fork_uses_parent_system_prompt_without_agent_overrides() {
    use crate::agent_define::AgentOverrides;

    let seen_overrides: Arc<std::sync::Mutex<Vec<bool>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen_overrides);
    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_: Option<&str>| Box::new(EchoLLM) as Box<dyn ReactLLM + Send + Sync>),
        "/tmp".to_string(),
    )
    .with_parent_messages(Arc::new(RwLock::new(vec![BaseMessage::human("Hello")])))
    .with_system_builder(Arc::new(
        move |overrides: Option<&AgentOverrides>, _cwd: &str, _tools: &[String]| {
            seen_clone.lock().unwrap().push(overrides.is_some());
            "system".to_string()
        },
    ));

    run_subagent(
        &t,
        serde_json::json!({"fork": true, "prompt": "do the thing"}),
    )
    .await;

    // 对照组：普通子 Agent 必须吃 agent.md 覆写，否则「不覆写」就失去了区分度
    run_subagent(
        &t,
        serde_json::json!({"subagent_type": "general-purpose", "prompt": "do the thing"}),
    )
    .await;

    assert_eq!(
        seen_overrides.lock().unwrap().as_slice(),
        &[false, true],
        "fork 复用主 Agent 系统提示（无覆写），普通子 Agent 才有 agent.md 覆写"
    );
}

/// 回归：子 Agent **只有后台模式**——前台同步已废弃（它会把子 Agent 内部过程
/// 塞进主 Agent 的消息区），传 `run_in_background: false` 也必须走后台。
#[tokio::test]
async fn test_subagent_runs_in_background_only() {
    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_: Option<&str>| Box::new(EchoLLM) as Box<dyn ReactLLM + Send + Sync>),
        "/tmp".to_string(),
    );

    for input in [
        serde_json::json!({"subagent_type": "general-purpose", "prompt": "hello"}),
        serde_json::json!({
            "subagent_type": "general-purpose",
            "prompt": "hello",
            "run_in_background": false
        }),
    ] {
        let (started, mut rx) = start_subagent(&t, input).await;
        assert!(
            started.contains("Background task"),
            "任何入参都必须走后台：{started}"
        );
        let done = await_completion(&mut rx).await;
        assert!(
            done.output.contains("echo"),
            "后台结果应正常回流：{}",
            done.output
        );
    }
}

/// 回归：`run_in_background` 已退场，`timeout_secs` 必须显式出现在 schema 中。
///
/// 本分支加了 timeout_secs 的读取与执行，却没声明到 schema，模型无从发现该能力。
#[test]
fn test_agent_parameters_declare_timeout_and_drop_run_in_background() {
    let t = make_subagent_tool(vec![]);
    let params = t.parameters();
    let props = params["properties"]
        .as_object()
        .expect("properties 应为对象");

    assert!(
        props.contains_key("timeout_secs"),
        "timeout_secs 必须在 schema 中声明，否则模型无法发现：{props:?}"
    );
    assert!(
        !props.contains_key("run_in_background"),
        "run_in_background 已随前台模式退场，不得再出现在 schema"
    );
    assert_eq!(
        props["timeout_secs"]["type"], "integer",
        "timeout_secs 应为整数秒"
    );
}

/// 回归：子 Agent 内部 panic 时，后台任务仍必须 complete。
///
/// 若不为执行体加一层 task 保护，panic 会让 `complete()` 永不执行：注册表并发槽位
/// 永久占用（达到 3 个后新任务全部报错）、抽屉行卡在 Running、主 Agent 的自动续接
/// 被 `has_running_subagents()` 永久阻塞。
#[tokio::test]
async fn test_panicking_subagent_still_completes_and_releases_slot() {
    struct PanicLLM;
    #[async_trait::async_trait]
    impl ReactLLM for PanicLLM {
        async fn generate_reasoning(
            &self,
            _messages: &[BaseMessage],
            _tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            panic!("boom from child agent");
        }
    }

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let registry = Arc::new(crate::subagent::background::BackgroundTaskRegistry::new(tx));
    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_: Option<&str>| Box::new(PanicLLM) as Box<dyn ReactLLM + Send + Sync>),
        "/tmp".to_string(),
    )
    .with_background_registry(Arc::clone(&registry));

    let started = t
        .invoke(serde_json::json!({"subagent_type": "general-purpose", "prompt": "hello"}))
        .await
        .expect("应能启动后台任务");
    assert!(started.starts_with("Background task"), "{started}");

    let done = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv())
        .await
        .expect("panic 之后仍须收到完成结果")
        .expect("后台通道应给出结果");
    assert!(!done.success, "panic 必须按失败上报");
    assert!(
        done.output.contains("panicked"),
        "输出应说明 panic 原因：{}",
        done.output
    );
    assert_eq!(registry.active_count(), 0, "完成后必须释放并发槽位");
}

/// 回归：后台子 Agent 每次调用工具都必须发出轻量 `SubagentProgress`。
///
/// 基线由独立的 `BgProgressHandler` 发送；合并事件处理器时漏掉了这一步，导致
/// `peri/subagent_lifecycle: progress` 契约与 TUI 的 `RunningBgAgent.total_steps`
/// 在生产路径上恒为 0（只有消费端的测试还覆盖着）。
#[tokio::test]
async fn test_background_emits_subagent_progress_on_tool_start() {
    struct OneToolLLM;
    #[async_trait::async_trait]
    impl ReactLLM for OneToolLLM {
        async fn generate_reasoning(
            &self,
            messages: &[BaseMessage],
            _tools: &[&dyn BaseTool],
            _streaming: Option<cc_agent::llm::types::StreamingContext>,
        ) -> cc_agent::error::AgentResult<Reasoning> {
            if messages
                .iter()
                .any(|m| matches!(m, BaseMessage::Tool { .. }))
            {
                Ok(Reasoning::with_answer("", "done"))
            } else {
                Ok(Reasoning::with_tools(
                    "call read",
                    vec![cc_agent::agent::react::ToolCall::new(
                        "t1",
                        "Read",
                        serde_json::json!({}),
                    )],
                ))
            }
        }
    }

    let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
    let (result_tx, mut result_rx) = tokio::sync::mpsc::unbounded_channel();
    let t = SubAgentTool::new(
        Arc::new(vec![make_tool("Read")]),
        None,
        Arc::new(|_: Option<&str>| Box::new(OneToolLLM) as Box<dyn ReactLLM + Send + Sync>),
        "/tmp".to_string(),
    )
    .with_background_registry(Arc::new(
        crate::subagent::background::BackgroundTaskRegistry::new(result_tx),
    ))
    .with_bg_event_sender(event_tx);

    let started = t
        .invoke(serde_json::json!({"subagent_type": "general-purpose", "prompt": "read something"}))
        .await
        .expect("应能启动后台任务");
    assert!(started.starts_with("Background task"), "{started}");

    let done = tokio::time::timeout(std::time::Duration::from_secs(10), result_rx.recv())
        .await
        .expect("后台子 Agent 应在超时内完成")
        .expect("应收到完成结果");
    assert!(done.success, "子 Agent 应正常完成：{}", done.output);

    let mut steps = Vec::new();
    while let Ok(event) = event_rx.try_recv() {
        if let cc_agent::agent::events::AgentEvent::SubagentProgress { total_steps, .. } = event {
            steps.push(total_steps);
        }
    }
    assert_eq!(
        steps,
        vec![1],
        "调用一次工具应发出一次 total_steps=1 的进度事件"
    );
}

/// 回归：并发闸拒绝时，已建档的子线程不得留在 `active`。
///
/// `build_agent_from_def` 会先 `create_thread`（hidden），而并发闸在 `registry.register`
/// 才判——注册失败直接 `?` 返回会让 DB 里留下永久 `${active}` 的隐藏行，既查不到也清不掉。
#[tokio::test]
async fn test_cap_rejection_marks_child_thread_error() {
    let dir = tempdir().unwrap();
    let store: Arc<dyn cc_agent::thread::ThreadStore> = Arc::new(
        cc_agent::thread::SqliteThreadStore::new(dir.path().join("threads.db"))
            .await
            .expect("测试用 SQLite 应能创建"),
    );

    // 先用同一个 registry 占满并发额度
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let registry = Arc::new(crate::subagent::background::BackgroundTaskRegistry::new(tx));
    for index in 0..3 {
        registry
            .register(crate::subagent::background::BackgroundTask {
                id: format!("bg-slot-{index}"),
                agent_name: "general-purpose".to_string(),
                prompt_summary: "occupied".to_string(),
                status: crate::subagent::background::BackgroundTaskStatus::Running,
                started_at: std::time::Instant::now(),
                abort_handle: tokio::spawn(async {}),
            })
            .expect("占位任务应能注册");
    }

    let t = SubAgentTool::new(
        Arc::new(vec![]),
        None,
        Arc::new(|_: Option<&str>| Box::new(EchoLLM) as Box<dyn ReactLLM + Send + Sync>),
        "/tmp".to_string(),
    )
    .with_background_registry(Arc::clone(&registry))
    .with_thread_store(Arc::clone(&store));

    let err = t
        .invoke(serde_json::json!({"subagent_type": "general-purpose", "prompt": "hello"}))
        .await
        .expect_err("超过并发上限必须报错");
    assert!(
        err.to_string().contains("concurrent"),
        "错误应说明并发上限：{err}"
    );

    let metas = store.list_threads().await.expect("应能列出线程");
    assert!(
        metas.iter().all(|meta| meta.agent_status != "active"),
        "被并发闸拒绝的子线程不得留在 active：{:?}",
        metas.iter().map(|m| &m.agent_status).collect::<Vec<_>>()
    );
}

/// 端到端：启动一个真实后台子 Agent，再按回执里的 `task_id` 停止它。
///
/// 守住 PRD §4.4.1 的完整链路：spawn 回执必须是模型可提取的 `bg-<uuid>` 形态 →
/// `action=stop` 能命中该任务 → 返回含任务摘要的可读回执（供模型向用户复述）。
#[tokio::test]
async fn test_agent_stop_by_task_id_from_spawn_result() {
    let dir = tempdir().unwrap();
    let agents_dir = dir.path().join(".claude").join("agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("slow-agent.md"),
        "---\nname: slow-agent\ndescription: A slow test agent\n---\n\nYou are a slow test agent.\n",
    )
    .unwrap();

    let (tool, _rx) = attach_background(&make_subagent_tool(vec![]));
    let started = tool
        .invoke(serde_json::json!({
            "subagent_type": "slow-agent",
            "description": "慢任务",
            "prompt": "do something slow",
            "cwd": dir.path().to_str().unwrap()
        }))
        .await
        .expect("应能启动后台子 Agent");

    // 回执形如 `Background task bg-<uuid> started (thread: …)`，模型据此提取 task_id。
    let task_id = started
        .split_whitespace()
        .nth(2)
        .expect("回执应含 task_id")
        .to_string();
    assert!(
        task_id.starts_with("bg-"),
        "task_id 应为 bg- 前缀：{task_id}"
    );

    let receipt = tool
        .invoke(serde_json::json!({"action": "stop", "task_id": task_id}))
        .await
        .expect("按 task_id 应能停止");
    assert!(
        receipt.starts_with("Stopped background task"),
        "成功回执应以 Stopped 开头：{receipt}"
    );
    assert!(
        receipt.contains("慢任务"),
        "回执应含任务摘要，供模型向用户复述：{receipt}"
    );
}

/// 停止不存在的 task_id 必须报错（不做模糊匹配，避免停错对象）。
#[tokio::test]
async fn test_agent_stop_unknown_task_id_errors() {
    let (tool, _rx) = attach_background(&make_subagent_tool(vec![]));
    let err = tool
        .invoke(serde_json::json!({"action": "stop", "task_id": "bg-does-not-exist"}))
        .await
        .expect_err("不存在的 task_id 必须失败");
    assert!(
        err.to_string().contains("bg-does-not-exist"),
        "错误应指明目标 id：{err}"
    );
}

#[test]
fn test_load_agent_def_from_extra_agent_dirs() {
    let dir = tempdir().unwrap();
    let extra_dir = dir.path().join("plugin_agents");
    std::fs::create_dir_all(&extra_dir).unwrap();
    std::fs::write(
        extra_dir.join("ops-check.md"),
        "---\nname: ops-check\ndescription: Plugin ops check\n---\n\nCheck ops.\n",
    )
    .unwrap();
    // 嵌套目录形式同样找得到
    let nested = extra_dir.join("deep-agent");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(
        nested.join("agent.md"),
        "---\nname: deep-agent\ndescription: Nested plugin agent\n---\n\nDeep.\n",
    )
    .unwrap();

    let tool = make_subagent_tool(vec![]).with_extra_agent_dirs(vec![extra_dir]);
    let cwd = dir.path().to_str().unwrap();
    let agent = tool.load_agent_def("ops-check", cwd).unwrap();
    assert_eq!(agent.frontmatter.description, "Plugin ops check");
    let nested_agent = tool.load_agent_def("deep-agent", cwd).unwrap();
    assert_eq!(nested_agent.frontmatter.description, "Nested plugin agent");
}

#[test]
fn test_load_agent_def_project_beats_extra_dir() {
    let dir = tempdir().unwrap();
    let cwd_agents = dir.path().join(".claude").join("agents");
    std::fs::create_dir_all(&cwd_agents).unwrap();
    std::fs::write(
        cwd_agents.join("reviewer.md"),
        "---\nname: reviewer\ndescription: Project reviewer\n---\n\nReview.\n",
    )
    .unwrap();
    let extra_dir = dir.path().join("extra");
    std::fs::create_dir_all(&extra_dir).unwrap();
    std::fs::write(
        extra_dir.join("reviewer.md"),
        "---\nname: reviewer\ndescription: Plugin reviewer\n---\n\nReview.\n",
    )
    .unwrap();

    let tool = make_subagent_tool(vec![]).with_extra_agent_dirs(vec![extra_dir]);
    let agent = tool
        .load_agent_def("reviewer", dir.path().to_str().unwrap())
        .unwrap();
    assert_eq!(agent.frontmatter.description, "Project reviewer");
}

#[test]
fn test_load_agent_def_traversal_id_ignores_extra_dirs() {
    let dir = tempdir().unwrap();
    let extra_dir = dir.path().join("extra");
    std::fs::create_dir_all(&extra_dir).unwrap();
    let tool = make_subagent_tool(vec![]).with_extra_agent_dirs(vec![extra_dir]);
    let err = tool
        .load_agent_def("../secret", dir.path().to_str().unwrap())
        .unwrap_err();
    assert!(err.contains("cannot find agent definition"), "{err}");
}

/// SubagentStart/Stop 的旁路 helper 同样要把执行结果上报（成功的 hook）。
#[tokio::test]
async fn test_subagent_lifecycle_hooks_report_success_summary() {
    let hook: crate::hooks::types::HookType = serde_json::from_value(serde_json::json!({
        "type": "command",
        "command": "echo subagent-start-ok"
    }))
    .unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    fire_subagent_lifecycle_hooks_static(
        &[make_registered_hook(HookEvent::SubagentStart, hook)],
        HookEvent::SubagentStart,
        env!("CARGO_MANIFEST_DIR"),
        "sess-test",
        "general-purpose",
        None,
        Some(tx),
    )
    .await;

    match rx.try_recv().expect("SubagentStart hook 必须上报 summary") {
        cc_agent::agent::events::AgentEvent::HooksCompleted {
            event,
            ran,
            failures,
            is_async,
            tool_call_id,
            ..
        } => {
            assert_eq!(event, "SubagentStart");
            assert_eq!(ran, 1);
            assert!(failures.is_empty(), "成功的 hook 不应产生失败项");
            assert!(!is_async);
            assert_eq!(tool_call_id, None, "子 Agent 生命周期事件不归属工具调用");
        }
        other => panic!("意外的 AgentEvent: {other:?}"),
    }
}

/// SubagentStop 的阻断同样要作为 block 失败项上报。
#[tokio::test]
async fn test_subagent_lifecycle_hooks_report_block_failure() {
    let hook: crate::hooks::types::HookType = serde_json::from_value(serde_json::json!({
        "type": "command",
        "command": "exit 2"
    }))
    .unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    fire_subagent_lifecycle_hooks_static(
        &[make_registered_hook(HookEvent::SubagentStop, hook)],
        HookEvent::SubagentStop,
        env!("CARGO_MANIFEST_DIR"),
        "sess-test",
        "general-purpose",
        Some("done"),
        Some(tx),
    )
    .await;

    match rx.try_recv().expect("阻断的 SubagentStop hook 也要上报") {
        cc_agent::agent::events::AgentEvent::HooksCompleted {
            event,
            ran,
            failures,
            ..
        } => {
            assert_eq!(event, "SubagentStop");
            assert_eq!(ran, 1);
            assert_eq!(failures.len(), 1);
            assert_eq!(
                failures[0].kind,
                cc_agent::agent::events::HookFailureKind::Block
            );
        }
        other => panic!("意外的 AgentEvent: {other:?}"),
    }
}

/// SubagentStart/Stop 的 stdin payload 必须携带真实 session_id（#941 同类问题：
/// 硬编码 "" 会让 clawd 等按 session_id 聚合的消费方把子 Agent 事件归到 "default"）。
#[cfg(unix)]
#[tokio::test]
async fn test_subagent_lifecycle_hooks_carry_session_id() {
    let marker = "/tmp/peri_subagent_hook_session_payload.json";
    let _ = std::fs::remove_file(marker);
    let hook: crate::hooks::types::HookType = serde_json::from_value(serde_json::json!({
        "type": "command",
        "command": format!("cat > {marker}")
    }))
    .unwrap();
    fire_subagent_lifecycle_hooks_static(
        &[make_registered_hook(HookEvent::SubagentStart, hook.clone())],
        HookEvent::SubagentStart,
        env!("CARGO_MANIFEST_DIR"),
        "sess-42",
        "general-purpose",
        None,
        None,
    )
    .await;
    let payload: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(marker).expect("SubagentStart hook 应收到 stdin payload"),
    )
    .expect("stdin 应为 HookInput JSON");
    assert_eq!(
        payload["session_id"], "sess-42",
        "SubagentStart 必须携带真实 session_id"
    );
    assert_eq!(payload["hook_event_name"], "SubagentStart");
    let _ = std::fs::remove_file(marker);
    fire_subagent_lifecycle_hooks_static(
        &[make_registered_hook(HookEvent::SubagentStop, hook)],
        HookEvent::SubagentStop,
        env!("CARGO_MANIFEST_DIR"),
        "sess-42",
        "general-purpose",
        Some("done"),
        None,
    )
    .await;
    let payload: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(marker).expect("SubagentStop hook 应收到 stdin payload"),
    )
    .expect("stdin 应为 HookInput JSON");
    assert_eq!(
        payload["session_id"], "sess-42",
        "SubagentStop 必须携带真实 session_id"
    );
    assert_eq!(payload["hook_event_name"], "SubagentStop");
    let _ = std::fs::remove_file(marker);
}

/// 后台子 Agent 的事件通道必须真正接上：SubagentStart hook 的成功结果
/// 要落到 `with_bg_event_sender` 注入的通道里（旁路不丢）。
#[tokio::test]
async fn test_background_subagent_start_hook_reports_to_event_channel() {
    let hook: crate::hooks::types::HookType = serde_json::from_value(serde_json::json!({
        "type": "command",
        "command": "echo background-start-ok"
    }))
    .unwrap();
    let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
    let (result_tx, _result_rx) = tokio::sync::mpsc::unbounded_channel();
    let tool = make_subagent_tool(vec![])
        .with_background_registry(Arc::new(
            crate::subagent::background::BackgroundTaskRegistry::new(result_tx),
        ))
        .with_bg_event_sender(event_tx)
        .with_registered_hooks(vec![make_registered_hook(HookEvent::SubagentStart, hook)]);

    let started = tool
        .invoke(serde_json::json!({"subagent_type": "general-purpose", "prompt": "hello"}))
        .await
        .expect("应能启动后台任务");
    assert!(started.starts_with("Background task"), "{started}");

    let mut summaries = Vec::new();
    while let Ok(event) = event_rx.try_recv() {
        if let cc_agent::agent::events::AgentEvent::HooksCompleted { event, ran, .. } = event {
            summaries.push((event, ran));
        }
    }
    assert_eq!(
        summaries,
        vec![("SubagentStart".to_string(), 1)],
        "后台路径的 SubagentStart hook 必须上报 summary"
    );
}
