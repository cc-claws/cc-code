use super::*;

#[tokio::test]
async fn ordinary_spawn_uses_t3_async_with_the_original_tool_call_id() {
    let input = json!({
        "subagent_type": "general-purpose",
        "prompt": "Check the weather",
        "description": " Check weather ",
        "isolation": "worktree"
    });
    let invocation = ToolInvocationContext {
        tool_call_id: "call-123".into(),
        source_agent_id: None,
    };
    let request = invocation
        .scope(async { delegation_input(&input, false) })
        .await
        .unwrap();
    assert_eq!(
        request,
        json!({
            "task": "Check the weather",
            "title": "Check weather",
            "isolation": "worktree",
            "mode": "async",
            "clientRequestId": "cc-code-call-123"
        })
    );
}

#[test]
fn peri_specific_inputs_keep_their_native_execution() {
    for (property, value) in [
        ("fork", json!(true)),
        ("cwd", json!("other")),
        ("model", json!("configured")),
        ("timeout_secs", json!(60)),
        ("isolation", json!("unknown")),
        ("action", json!("stop")),
    ] {
        let mut input = json!({"subagent_type": "general-purpose", "prompt": "Check"});
        input[property] = value;
        assert_eq!(delegation_input(&input, false), None, "{property}");
    }
    let input = json!({"subagent_type": "plan", "prompt": "Check", "isolation": "worktree"});
    assert_eq!(delegation_input(&input, false), None);
}

#[test]
fn specialized_spawn_passes_the_profile_as_a_t3_model_option() {
    for (id, local_override) in [
        ("explore", false),
        ("plan", false),
        ("reviewer", true),
        ("general-purpose", true),
    ] {
        let input = json!({"subagent_type": id, "prompt": "Complete the check"});
        let params = delegation_input(&input, local_override).unwrap();
        let profile = format!("agent:{id}");
        assert_eq!(params["title"], id);
        assert_eq!(
            params["target"]["options"],
            json!([{"id": subagent_profile::CONFIG_ID, "value": profile}])
        );
        assert_eq!(
            params["task"],
            subagent_profile::delegated_task(&profile, "Complete the check")
        );
    }
}

#[test]
fn the_t3_bridge_is_taken_from_the_session_mcp_servers() {
    let servers: Vec<McpServer> = serde_json::from_value(json!([
        {"name":"other", "command":"other", "args":[], "env":[]},
        {"name":"t3-code", "command":"/some path/t3", "args":["acp-mcp-bridge"], "env":[]}
    ]))
    .unwrap();
    assert!(T3Delegation::from_servers("project", &servers[..1]).is_none());
    let delegation = T3Delegation::from_servers("project", &servers).unwrap();
    assert!(delegation.matches_workspace("project"));
    assert!(!delegation.matches_workspace("another-worktree"));
    assert_eq!(delegation.server().command.to_str(), Some("/some path/t3"));
    assert_eq!(delegation.server().args, ["acp-mcp-bridge"]);
}

#[cfg(windows)]
#[tokio::test]
async fn session_bridge_passes_literal_args_and_calls_mcp() {
    let temp = tempfile::tempdir().unwrap();
    let script = temp.path().join("bridge fixture.ps1");
    std::fs::write(
        &script,
        r#"
while ($line = [Console]::ReadLine()) {
    $request = ConvertFrom-Json -InputObject $line
    if ($null -eq $request.id) { continue }
    switch ($request.method) {
        'initialize' {
            $result = @{ protocolVersion = $request.params.protocolVersion
                capabilities = @{ tools = @{} }; serverInfo = @{ name = 'bridge'; version = '1' } }
        }
        'tools/list' {
            $result = @{ tools = @(@{ name = 'delegate_task'; inputSchema = @{ type = 'object' } }) }
        }
        'resources/list' { $result = @{ resources = @() } }
        'tools/call' {
            $valid = $request.params.name -eq 'delegate_task' -and
                $request.params.arguments.task -eq 'fixture child' -and
                $request.params.arguments.mode -eq 'async' -and
                $env:PERI_MCP_FIXTURE_MARKER -eq 'session scope'
            $result = @{ isError = !$valid; content = @(@{ type = 'text'; text = 'task:fixture' }) }
        }
    }
    $reply = @{ jsonrpc = '2.0'; id = $request.id; result = $result }
    [Console]::WriteLine((ConvertTo-Json -InputObject $reply -Depth 10 -Compress))
}
"#,
    )
    .unwrap();
    let powershell = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let servers: Vec<McpServer> = serde_json::from_value(json!([{
        "name": "t3-code",
        "command": powershell,
        "args": ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", script],
        "env": [{"name":"PERI_MCP_FIXTURE_MARKER", "value":"session scope"}]
    }]))
    .unwrap();
    let delegation = T3Delegation::from_servers("project", &servers).unwrap();
    delegation.prepare().await;
    let tool = delegation.tool(DELEGATE).expect("bridge offered the tool");
    let request = delegation_input(
        &json!({
            "subagent_type": "general-purpose",
            "prompt": "fixture child"
        }),
        false,
    )
    .unwrap();
    assert_eq!(tool.invoke(request).await.unwrap(), "task:fixture");
}
