# cc-acp

ACP (Agent Client Protocol) 服务层，桥接 TUI/IDE 前端与 Agent 执行引擎。

## 概述

`cc-acp` 实现了 [Agent Client Protocol](https://agentclientprotocol.com/)，提供：

- **Session 管理**：创建、恢复、持久化会话
- **Agent 构建**：组装 ReActAgent + 中间件链 + 工具集
- **Transport 抽象**：MpscTransport（TUI）和 StdioTransport（IDE）
- **事件映射**：ExecutorEvent → AcpNotification 转换
- **HITL/AskUser Broker**：交互式审批和问答
- **Langfuse 集成**：LLM 调用遥测追踪

## 架构

```
┌─────────────┐     ┌─────────────┐
│   TUI App   │     │  IDE (Zed)  │
└──────┬──────┘     └──────┬──────┘
       │ MpscTransport     │ StdioTransport
       └─────────┬─────────┘
                 │
        ┌────────▼────────┐
        │   ACP Server    │
        │  (cc-acp)     │
        └────────┬────────┘
                 │
    ┌────────────┼────────────┐
    │            │            │
┌───▼───┐  ┌────▼────┐  ┌───▼───┐
│Session│  │ Agent   │  │Broker │
│Manager│  │ Builder │  │ HITL  │
└───────┘  └────┬────┘  └───────┘
                │
       ┌────────▼────────┐
       │  cc-agent     │
       │  (ReAct Loop)   │
       └─────────────────┘
```

## 核心模块

| 模块 | 职责 |
|------|------|
| `session/` | 会话生命周期管理、executor 执行管线、AgentPool 缓存 |
| `agent/` | Agent 构建（`build_agent` 组装中间件链） |
| `transport/` | MpscTransport / StdioTransport 实现 |
| `broker/` | HITL 审批、AskUser 问答、Multiplex 路由 |
| `event/` | 事件映射和分发 |
| `dispatch/` | ACP 请求路由和命令分发 |
| `hooks/` | Hook 事件拦截 |
| `langfuse/` | Langfuse 追踪集成 |
| `lsp/` | LSP 客户端桥接 |
| `prompt/` | 系统提示词构建 |
| `provider/` | LLM Provider 管理 |

## 数据流

### TUI 路径

```
TUI 输入
  → AcpTuiClient.new_session() / .prompt()
  → MpscClientTransport.send_request()
  → MpscServerTransport.recv() (tokio::spawn)
  → ExecutorEvent → TransportEventSink.push_event()
  → AcpTuiClient.pump_notifications()
  → AcpNotification::AgentEvent
  → TUI UI 更新
```

### Stdio 路径（IDE）

```
SDK (JSON-RPC)
  → StdioTransport.recv()
  → executor::execute_prompt()
  → StdioEventSink.push_event()
  → stdout JSON-RPC
```

## 关键概念

### T3 Code 子任务

在 T3 Code 的 **Local ACP command** 中将可执行文件设为 `cc-code`，参数填 `acp`。T3 Code 随会话传入的 `t3-code` MCP 提供 `delegate_task` 时，`general-purpose`、`explore`、`plan`、`verification` 及自定义 Peri 代理可以在父对话中创建独立任务卡。点击卡片可查看子线程的工具记录和终态，结果会回到主线程。

专用代理通过 T3 的 **Peri Agent Profile** 会话选项载入原生定义，可使用其中指定的模型、工具、技能和轮次上限。上下文分叉、目录或模型覆盖、显式超时和专用代理的 worktree 任务由 Peri 执行器处理。支持 `clientCapabilities.subagents` 的 ACP 客户端可以查看这些原生子会话的过程与终态，其余客户端会在原 `Agent` 调用中收到最终结果。

### Frozen Data Flow

会话内不可变数据在 `session/new` 时一次性捕获，收敛在单个结构体 `FrozenSessionData`（`session/executor.rs`）中：

- `system_prompt`：系统提示词
- `date`：会话创建日期
- `instructions`：指引文件整段（合并 + 去重 + provenance + 限额；见 spec/global/domains/agent-instructions.md）
- `skill_summary`：Skills 摘要
- `is_git_repo`：创建时 cwd 是否为 git 仓库
- `language`：会话语言偏好
- `jev_rule_loader`：Jev 规则惰性加载器
- `memory_entrypoint` / `memory_dir`：由构建提示词的同一次记忆读取派生的兼容字段；空索引为 `Some("")`。宿主提示词只携带一份精简规则及最多 20 KB（20,000 UTF-8 字节）索引，保留入口 200 行限制，不再将 `memory_entrypoint` 经中间件重复注入。

宿主通过 `build_agent_with_embedded_memory` 装配会话和 print 路径。相关任务遇到空预览、截断或未命中时，用 `Grep` 按关键词搜索完整 `MEMORY.md`；索引缺失或无匹配再搜索记忆目录中的 `*.md`，用 `Read` 读取相关主题或分页详情。保存/更新/删除仅响应用户明确要求，不运行后台提炼或整合模型。公开 `build_agent` 仍为不含记忆的自定义提示词保留 `MemoryMiddleware`，已有配置字段与调用签名兼容。

每轮重新计算的数据：

- 中间件链、AgentState：全新构造
- Provider Snapshot：从 `Arc<RwLock<>>` 克隆

### ACP Slash Commands

符合 agentclientprotocol.com 规范的命令系统：

| 命令 | 类型 | 说明 |
|------|------|------|
| `/compact` | Immediate | 上下文压缩 |
| `/clear` | Immediate | 清空对话 |
| `/rewind` | Immediate | 回滚对话到指定点 |
| `/commit` | Passthrough | Git 提交 |
| `/review` | Passthrough | PR 代码审查 |
| `/init` | Passthrough | 初始化项目配置 |
| `/recap` | Immediate | 生成当前会话的一句话回顾 |

### AgentPool

会话级 LLM 实例缓存，避免每轮重建大对象（主要是 `reqwest::Client` 的连接池和 TLS 会话缓存）：

```rust
use cc_acp::session::agent_pool::AgentPool;

let pool = Arc::new(Mutex::new(AgentPool::new()));

// 检查缓存是否有效
if pool.lock().has_valid_cache(&provider) {
    // 复用缓存的 LLM 实例
    let cached = pool.lock().get_cached_llm().cloned();
} else {
    // 构建新实例并缓存
    let instances = CachedLlmInstances { ... };
    pool.lock().store_llm(instances);
}

// 缓存内容：compact_model 与 auto_classifier_model 两个 LLM 实例
// 及构建时的 provider 指纹（CachedLlmInstances.fingerprint）

// Provider 变化（如 session/set_model 切换模型）后失效缓存
pool.lock().invalidate();
```

## 使用示例

### Transport 使用

```rust
use cc_acp::transport::mpsc::mpsc_transport_pair;
use cc_acp::transport::AcpTransport;

// 创建 transport（返回 client/server 通道对）
let (client, server) = mpsc_transport_pair();

// 发送请求
let response = client.send_request("session/new", params).await?;

// 发送通知（fire-and-forget）
client.send_notification("session/cancel", params).await?;

// 接收消息
if let Some(msg) = client.recv().await {
    // 处理 IncomingMessage
}
```

### 执行 Prompt

```rust
use cc_acp::session::executor::{execute_prompt, FrozenSessionData};

// 构建冻结数据
let frozen = FrozenSessionData {
    system_prompt: "...".to_string(),
    instructions: Some("...".to_string()),   // 合并去重后的指引整段
    jev_rule_loader: None,
    skill_summary: None,
    date: "2026-07-01".to_string(),
    is_git_repo: true,
    language: Some("zh-CN".to_string()),
    memory_entrypoint: None,
    memory_dir: None,
};

// 执行 prompt（完整参数见 session/executor.rs 的 execute_prompt 签名）
let result = execute_prompt(
    &provider,
    peri_config,
    &cwd,
    content,
    Some(frozen),
    history,
    vec![],              // incoming_recalls
    false,               // is_empty_history
    permission_mode,
    approval_memory,
    event_sink,
    cancel_token,
    broker,
    None,                // shell_executor
    vec![],              // plugin_skill_dirs
    vec![],              // plugin_agent_dirs
    vec![],              // hook_groups
    None,                // cron_scheduler
    session_id,
    None,                // mcp_pool
    None,                // channel_state
    tool_search_index,
    shared_tools,
    vec![],              // lsp_servers
    None,                // langfuse_session
    pool,
    None,                // thread_store
    None,                // thread_id
    None,                // session_manager
    vec![],              // bg_results
    None,                // steering
    None,                // background_registry
).await;
```

## 依赖关系

```
cc-acp
  ├── cc-agent        # 核心 Agent 框架
  ├── cc-middlewares   # 中间件实现
  ├── cc-lsp          # LSP 客户端
  ├── langfuse-client   # 遥测客户端
  └── agent-client-protocol  # ACP 协议定义
```

## 相关文档

- [Agent 架构](../spec/global/domains/agent.md)
- [ACP 协议规范](https://agentclientprotocol.com/)
- [TUI 集成](../cc-tui/README.md)
