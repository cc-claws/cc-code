//! Integrate with T3 Code's session-scoped orchestration MCP server.

use std::{sync::Arc, time::Duration};

use agent_client_protocol::schema::{McpServer, McpServerStdio};
use async_trait::async_trait;
use cc_agent::{
    session_cwd::{self, SessionCwd},
    tools::{BaseTool, ToolInvocationContext},
};
use cc_middlewares::{
    mcp::{McpClientPool, McpToolBridge},
    subagent::{get_built_in_agent, SubAgentTool},
};
use serde_json::{json, Value};
use tokio::sync::OnceCell;

use super::subagent_profile;

const SERVER: &str = "t3-code";
const DELEGATE: &str = "delegate_task";
const CANCEL: &str = "task_cancel";
const CONTROL_TOOLS: [&str; 4] = ["orchestrator_capabilities", DELEGATE, "task_status", CANCEL];

pub(crate) fn is_control_tool(name: &str) -> bool {
    name.strip_prefix("mcp__t3-code__")
        .is_some_and(|name| CONTROL_TOOLS.contains(&name))
}

pub struct T3Delegation {
    cwd: String,
    server: McpServerStdio,
    pool: OnceCell<Arc<McpClientPool>>,
}

impl T3Delegation {
    pub fn from_servers(cwd: &str, servers: &[McpServer]) -> Option<Arc<Self>> {
        servers.iter().find_map(|server| match server {
            McpServer::Stdio(server) if server.name == SERVER => Some(Arc::new(Self {
                cwd: cwd.to_string(),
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

    pub fn matches_workspace(&self, cwd: &str) -> bool {
        self.cwd == cwd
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

    pub(crate) fn tools(
        &self,
        native: SubAgentTool,
        session_cwd: SessionCwd,
    ) -> Vec<Box<dyn BaseTool>> {
        let Some(delegate) = self.tool(DELEGATE) else {
            return vec![Box::new(native)];
        };
        let mut tools: Vec<Box<dyn BaseTool>> = vec![Box::new(T3AgentTool {
            native,
            delegate,
            cancel: self.tool(CANCEL),
            delegate_cwd: self.cwd.clone(),
            session_cwd,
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
    delegate_cwd: String,
    session_cwd: SessionCwd,
}

#[async_trait]
impl BaseTool for T3AgentTool {
    fn name(&self) -> &str {
        self.native.name()
    }

    fn description(&self) -> &str {
        "Launch a sub-agent for a bounded task. A supported spawn in T3 Code creates a visible child task, with the selected Peri profile's native configuration. Report the conclusion when T3 Code sends the completion message. If the message asks you to fetch the result, call mcp__t3-code__task_status with its taskId. Use action=stop and the returned task ID to stop a task. Forks, explicit model or directory overrides, timeouts, and profile-specific worktrees use Peri's native executor."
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
        } else if let Some(agent_id) = input["subagent_type"]
            .as_str()
            .filter(|_| session_cwd::current(&self.session_cwd) == self.delegate_cwd)
        {
            let has_local_definition = self.native.has_local_definition(agent_id);
            if let Some(params) = delegation_input(&input, has_local_definition)
                .filter(|_| has_local_definition || get_built_in_agent(agent_id).is_some())
            {
                // A lost MCP reply can still have created a task. Keep the call ID so
                // the same spawn can be retried without launching a second agent.
                return self.delegate.invoke(params).await;
            }
        }
        self.native.invoke(input).await
    }
}

fn delegation_input(input: &Value, has_local_definition: bool) -> Option<Value> {
    let action = input["action"].as_str().unwrap_or("spawn");
    let agent_type = input["subagent_type"].as_str()?;
    let prompt = input["prompt"].as_str()?.trim();
    if action != "spawn"
        || prompt.is_empty()
        || input["fork"].as_bool() == Some(true)
        || !input["cwd"].is_null()
        || !input["model"].is_null()
        || input["timeout_secs"].as_u64().unwrap_or_default() > 0
    {
        return None;
    }
    let profile = if agent_type == "general-purpose" && !has_local_definition {
        None
    } else {
        Some(subagent_profile::profile_value(agent_type)?)
    };
    let task = match &profile {
        Some(profile) => subagent_profile::delegated_task(profile, prompt),
        None => prompt.to_string(),
    };
    if task.encode_utf16().count() > 120_000 {
        return None;
    }
    let mut params = json!({"task": task, "mode": "async"});
    match input["isolation"].as_str() {
        Some("worktree") if profile.is_none() => params["isolation"] = json!("worktree"),
        Some(_) => return None,
        None => {}
    }
    if let Some(profile) = &profile {
        params["target"] =
            json!({"options": [{"id": subagent_profile::CONFIG_ID, "value": profile}]});
    }
    if let Some(title) = input["description"]
        .as_str()
        .or(input["name"].as_str())
        .map(str::trim)
        .filter(|title| !title.is_empty() && title.encode_utf16().count() <= 512)
    {
        params["title"] = json!(title);
    } else if profile.is_some() {
        params["title"] = json!(agent_type);
    }
    if let Some(invocation) = ToolInvocationContext::current() {
        params["clientRequestId"] = json!(format!("cc-code-{}", invocation.tool_call_id));
    }
    Some(params)
}

#[cfg(test)]
#[path = "t3_delegation_test.rs"]
mod tests;
