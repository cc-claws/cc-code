//! Integrate with T3 Code's session-scoped orchestration MCP server.

use std::{sync::Arc, time::Duration};

use agent_client_protocol::schema::{McpServer, McpServerStdio};
use async_trait::async_trait;
use cc_agent::tools::{BaseTool, ToolInvocationContext};
use cc_middlewares::{
    mcp::{McpClientPool, McpToolBridge},
    subagent::SubAgentTool,
};
use serde_json::{json, Value};
use tokio::sync::OnceCell;

const SERVER: &str = "t3-code";
const DELEGATE: &str = "delegate_task";
const CANCEL: &str = "task_cancel";
const CONTROL_TOOLS: [&str; 4] = ["orchestrator_capabilities", DELEGATE, "task_status", CANCEL];

pub(crate) fn is_control_tool(name: &str) -> bool {
    name.strip_prefix("mcp__t3-code__")
        .is_some_and(|name| CONTROL_TOOLS.contains(&name))
}

pub struct T3Delegation {
    server: McpServerStdio,
    pool: OnceCell<Arc<McpClientPool>>,
}

impl T3Delegation {
    pub fn from_servers(servers: &[McpServer]) -> Option<Arc<Self>> {
        servers.iter().find_map(|server| match server {
            McpServer::Stdio(server) if server.name == SERVER => Some(Arc::new(Self {
                server: server.clone(),
                pool: OnceCell::new(),
            })),
            _ => None,
        })
    }

    pub fn server(&self) -> &McpServerStdio {
        &self.server
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.pool.initialized()
    }

    pub async fn prepare(&self) {
        let result = self
            .pool
            .get_or_try_init(|| async {
                let pool = tokio::time::timeout(
                    Duration::from_secs(15),
                    McpClientPool::connect_session_stdio(
                        SERVER,
                        self.server.command.to_string_lossy().into_owned(),
                        self.server.args.clone(),
                        self.server
                            .env
                            .iter()
                            .map(|var| (var.name.clone(), var.value.clone()))
                            .collect(),
                    ),
                )
                .await??;
                if !pool
                    .get_tools(SERVER)
                    .iter()
                    .any(|tool| tool.name == DELEGATE)
                {
                    anyhow::bail!("T3 Code did not offer delegate_task for this session");
                }
                Ok::<_, anyhow::Error>(pool)
            })
            .await;
        if result.is_err() {
            // Connection errors may contain details from the authenticated bridge.
            tracing::warn!("T3 Code delegation unavailable for this ACP session");
        }
    }

    fn tool(&self, name: &str) -> Option<McpToolBridge> {
        let client = self.pool.get()?.get_client(SERVER)?;
        let tool = client.tools.iter().find(|tool| tool.name == name)?;
        Some(McpToolBridge::new(SERVER, tool, Arc::clone(&client)))
    }

    pub(crate) fn tools(&self, native: SubAgentTool) -> Vec<Box<dyn BaseTool>> {
        let Some(delegate) = self.tool(DELEGATE) else {
            return vec![Box::new(native)];
        };
        let mut tools: Vec<Box<dyn BaseTool>> = vec![Box::new(T3AgentTool {
            native,
            delegate,
            cancel: self.tool(CANCEL),
        })];
        tools.extend(CONTROL_TOOLS.into_iter().filter_map(|name| {
            self.tool(name)
                .map(|tool| Box::new(tool) as Box<dyn BaseTool>)
        }));
        tools
    }
}

struct T3AgentTool {
    native: SubAgentTool,
    delegate: McpToolBridge,
    cancel: Option<McpToolBridge>,
}

#[async_trait]
impl BaseTool for T3AgentTool {
    fn name(&self) -> &str {
        self.native.name()
    }

    fn description(&self) -> &str {
        "Launch a sub-agent for a bounded task. A general-purpose spawn in T3 Code creates a visible child task. Report the conclusion when T3 Code sends the completion message. If the message asks you to fetch the result, call mcp__t3-code__task_status with its taskId. Use action=stop and the returned task ID to stop a task. Peri agent profiles, forks, custom directories and timeouts use Peri's native executor."
    }

    fn parameters(&self) -> Value {
        let mut schema = self.native.parameters();
        schema["properties"]["task_id"]["description"] =
            json!("Required for stop. Use the exact task ID returned by spawn.");
        schema
    }

    async fn invoke(
        &self,
        input: Value,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let action = input["action"].as_str().unwrap_or("spawn");
        if action == "stop" {
            if let (Some(cancel), Some(id)) = (&self.cancel, input["task_id"].as_str()) {
                let id = id.trim();
                if !id.is_empty() && !id.starts_with("bg-") {
                    return cancel.invoke(json!({"taskId": id})).await;
                }
            }
        } else if let Some(params) = delegation_input(&input)
            .filter(|_| !self.native.has_local_definition("general-purpose"))
        {
            // A failed or lost MCP reply can still have created the task. Keep the call ID for
            // idempotent delivery and let the caller see the error rather than spawning twice.
            return self.delegate.invoke(params).await;
        }
        self.native.invoke(input).await
    }
}

fn delegation_input(input: &Value) -> Option<Value> {
    let action = input["action"].as_str().unwrap_or("spawn");
    let agent_type = input["subagent_type"].as_str()?;
    let prompt = input["prompt"].as_str()?.trim();
    if action != "spawn"
        || agent_type != "general-purpose"
        || prompt.is_empty()
        || prompt.encode_utf16().count() > 120_000
        || input["fork"].as_bool() == Some(true)
        || !input["cwd"].is_null()
        || !input["model"].is_null()
        || input["timeout_secs"].as_u64().unwrap_or_default() > 0
    {
        return None;
    }
    let mut params = json!({"task": prompt, "mode": "async"});
    match input["isolation"].as_str() {
        Some("worktree") => params["isolation"] = json!("worktree"),
        Some(_) => return None,
        None => {}
    }
    if let Some(title) = input["description"]
        .as_str()
        .or(input["name"].as_str())
        .map(str::trim)
        .filter(|title| !title.is_empty() && title.encode_utf16().count() <= 512)
    {
        params["title"] = json!(title);
    }
    if let Some(invocation) = ToolInvocationContext::current() {
        params["clientRequestId"] = json!(format!("cc-code-{}", invocation.tool_call_id));
    }
    Some(params)
}

#[cfg(test)]
#[path = "t3_delegation_test.rs"]
mod tests;
