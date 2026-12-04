# Changelog

Perihelion Agent 版本变更记录。

---

## v0.6.313 — 2026-12-04

### Fixes

- **修复 T3 Code 通过 ACP stdio 使用 `AskUserQuestion` 时无法选择选项（#1142）**。`cc-code acp` 现在读取客户端声明的表单能力，复用 ACP 提问表单和答案映射，经 `elicitation/create` 等待选择或自定义答案。未声明表单能力的客户端沿用空答案回退。模拟客户端回归用例覆盖单选答复和回退，Linux、macOS、Windows CI 均通过。

---

## v0.6.312 — 2026-12-03

### Features

- **Peri 专用子代理在 T3 Code 显示为独立任务卡（#1136）**：T3 Code 的通用 ACP 客户端可经 `model_config` 把代理选择传给委派线程，此前该选择无处落地，专用代理与普通子代理在客户端看来毫无区别。现 `cc-acp/src/session/subagent_profile.rs` 新增 ACP 会话配置项 `cc_code_subagent_profile`，选中代理时以 `agent:<id>` 形式下发；`profile_value` 对 id 做三重校验（`is_safe_agent_id`、首段必须为 `Component::Normal`、禁止控制字符）以防路径穿越。委派请求携带所选 profile，并在任务正文写入 `[cc-code subagent profile]` 头，服务端据此校验 T3 转发的正文与已选代理一致，防止串档。`cc-tui/src/acp_stdio.rs` 通过握手与会话选项管理代理配置，将选择限定在目标会话，不串到其他会话。`cc-middlewares/src/subagent/tool/{build_agent,define}.rs` 抽出共享的代理定义解析与执行器构建，原生权限判定与生命周期 hook 保持不变。**未覆盖**：该分支尚未做人工审计，行为语义与边界条件仍待复核。

---

## v0.6.311 — 2026-12-03

### Fixes

- **接入 T3 Code 子 agent 委派与结果回传（#1135）**：T3 Code 的通用 ACP 接入会遗漏 Peri 子 agent 的任务过程，父回合结束后也可能收不到结论。现 `cc-acp` 与 `cc-tui` 在 ACP 握手及会话生命周期中接入 T3 的会话级 MCP，常规子 agent 通过 `delegate_task` 创建可展开子任务；`child_session.rs`、`event_sink.rs` 按客户端能力发送子会话正文、工具关联与结束状态，补齐成功、失败、取消三种协议回传。`cc-middlewares` 以原样的可执行文件路径与参数启动 MCP，并为无子会话能力的客户端在原工具调用中回传最终结果。效果是 T3 Code 原生子任务独立展示工具过程与完成状态，并在完成时唤醒主线程；Peri 专用角色与执行选项仍由原执行器处理。验证：本地 ACP 库测试 315 项通过，同轮回传回归与 Windows 构建通过，并用原版 T3 隔离联调验证了任务投影与完成唤醒。

---

## v0.6.310 — 2026-12-03

### Fixes

- **stdio 会话接线 cwd 句柄，失败回合不再被记成成功（#1134）**：T3 Code 经 `acp` 子命令（stdio）接入时有两个协议层缺口。其一，`EnterWorktree` 切换的会话目录没有共享给 `AgentPool`，下一轮构建 agent 时会退回 `session/new` 时的初始目录；现 `cc-tui/src/acp_stdio.rs` 的 `SessionInfo` 增加 `session_cwd` 句柄，`acp_stdio_subagent.rs` 每轮从句柄取当前 cwd 写入 `AgentPool`。其二，agent 内部失败（LLM / 工具链异常）仍以 `end_turn` 返回，客户端只能把这一轮显示成「完成」；现抽出 `turn_completion`，失败返回 `TurnCompletion::Failed`，`PromptResult` 增加 `failure` 字段携带原因，prompt 响应对 Failed 回 JSON-RPC `internal_error`（-32603）。仅影响 stdio ACP 会话，TUI 内嵌路径（`acp_server`）行为不变；取消与迭代上限仍走各自的 `StopReason`。另补齐 `acp_stdio_resume_test.rs` 测试构造点的 `session_cwd` 字段——上一提交后 `cargo check` 不编译 test target，CI 编译测试时才暴露 `missing field`。

---

## v0.6.309 — 2026-12-03

### Features

- **后台 bash 在客户端显示为可读摘要并标记 monitor（#1132）**：`run_in_background` 返回的是写给模型看的协议文本 `<background-task-started><task-id>..</task-id><command>..</command><output>..</output></background-task-started>`，ACP 客户端照原样渲染，用户在界面上看到的是一长串标签，且这条命令被当成「已结束的命令」而非「仍在运行的后台任务」。T3 的后台面板由 flavor 钩子驱动，生产代码里没有任何 flavor 实现，属预留接口、agent 侧无法注册；但面板 kind 的判定依赖 agent 可控字段——`case "command_execution": kind: item.monitor === true ? "monitor" : "command"`，而 `monitor` 来自 `rawInput.variant`，这条路径可用。现后台 bash 的 `rawInput` 注入 `variant="monitor"`，启动 XML 摘要成可读文本（命令 / 任务 id / 输出路径）并**保持字符串形态**——任务只是刚启动，不能谎报 `exitCode`；前台 bash 仍转成 `{type:"bash", output, exitCode}`。改动仅在 stdio 出站（`normalize_tool_payload`），TUI 走 `session_update_payload` 不经归一，且 TUI 自身要解析这段 XML 渲染后台任务卡片，故清理只发生在客户端路径，并以 `test_tui_path_keeps_raw_background_xml` 锁死 TUI 拿到未清理原文。验证：`cargo test -p cc-acp --lib subagent_protocol` 21 项通过（新增 5 项）。

---

## v0.6.308 — 2026-12-02

### Fixes

- **审批失败时保留客户端错误载荷，便于定位（#1131）**：客户端把真实成因放在 ACP error 的 `data` 字段里（T3 的 handler 内部抛错会被包成 `internalError`，cause/detail 都在 `data`），而 `AcpError` 的 `Display` 只输出 code 和 message，broker 又只打印 `Display`，于是「ACP request handler failed」之后最关键的那条线索被静默丢弃，排障只能靠猜。现新增 `describe_acp_error`，把 code + message + data（截断）拼成一行；transport 错误分支同时带上 `session_id` / `tool_call_id` / `tool_name`，便于把失败请求与具体工具调用对上；响应解析失败时一并打印原始响应；拒绝理由也使用同一份描述，让模型能看到失败原因而不只是「失败」。顺带修掉 `truncate_for_log` 按字符边界截断——`&s[..n]` 对 CJK 会 panic。补 3 个单测：data 载荷保留、无 data 时不产生空尾巴、CJK 截断安全。验证：`cargo test -p cc-acp --lib broker` 8 项通过。

---

## v0.6.307 — 2026-12-02

### Fixes

- **工具调用补发程序名 `name`，修复 T3 无法识别子 agent（#1130）**：对照 T3 源码细查所有工具后发现的致命缺口——#1129 的子会话方案在 T3 里实际不生效。T3 判定子 agent 用的是 `tool.data.name`（`extractClaudeSubagentUpdate` 中 `if (tool.data.name !== "Agent" && tool.data.name !== "Task") return`），而非 title；`name` 是 ACP spec 的 UNSTABLE 可选字段，依赖的 `agent-client-protocol-schema` 0.12 结构里没有它，序列化时根本不会出现（实测抓包只有 kind/rawInput/sessionUpdate/status/title/toolCallId 六个字段）。后果是 `extractSubagentUpdate` 恒返回 `undefined`，Agent 退化成普通工具卡片，#1129 新增的 `subagent_update` 也就没有归属对象。现 `session_update_payload` 对 `tool_call` / `tool_call_update` 补发 `name`（取 title），已带 name 时不覆盖；`Agent`/`Task` 的 kind 由 `Execute` 改为默认（序列化省略）——T3 靠 name 识别子会话不看 kind，而 `Execute` 会让不认识 name 的客户端把 Agent 渲染成 input 为空的命令卡片，审批判定不受影响（Other 同样不属于 `isAcpReadKind`）。

- **修正 Grep / Bash / WebSearch 的 ACP 出站形状（#1130）**：细查后剩余的三类不兼容，全部只改 ACP 出站报文，不影响 TUI 与工具本身。Grep：上下文行 `path:12-: text` / `path:12+: text` 不匹配客户端任何行格式，会让 `parseGrepOutput` 整段 `return undefined`、结果退化成纯文本，出站前抹掉分隔符归一成 `path:12: text`。Bash：`rawOutput` 是纯文本，客户端 `commandExitCode` 取不到值、失败命令没有退出码徽标，出站前转成 `{type:"bash", output, exitCode}`，退出码从 `[Exit code: N]` / `[Command completed with exit code N]` 解析。WebSearch：kind 原为 `fetch`，客户端 `case "fetch"` 会把 query 当成结果 URL 画出指向搜索词的伪链接，改为 `kind=search` 并补 `rawInput.variant="web_search"`。Glob 曾一并改为 Other，但因撞上 `test_tool_start_infer_tool_kind_variants` 自 #333 起锁定的 `Glob => Search` 约定而回退——该变更影响面超出必要范围，T3 对文件清单虽降级为单条 preview 但内容仍可读。另将形状归一化拆到 `client_session_update_payload`，仅由 `StdioEventSink` 调用，避免 Bash 的 `rawOutput` 在 TUI 路径上从字符串变成结构化对象。验证：`cargo test -p cc-acp --lib` 302 项全过。

---

## v0.6.306 — 2026-12-02

### Features

- **子 agent 暴露为标准 ACP 子会话，Agent 工具补 kind（#1129）**：T3 / Zed 只有收到 `subagent_update` 通知并拿到 `childSessionId` 才会为子 agent 建立独立会话（可展开完整对话），此前子 agent 内容只走 `peri/*` 私有通道，标准客户端无从归属。现新增 `ChildSessionRegistry`：`instance_id` 到子会话 id 的稳定映射，id 由父会话派生（`<parent>-sub-<instance>`），终态释放，重复宣告折叠为一次；生命周期 `started`/`stopped` 翻译为 `subagent_update` 通知（running/completed/failed），客户端按未知 `sessionUpdate` 兜底解码，无需能力协商。`TransportEventSink`（TUI）与 `StdioEventSink`（cc-code acp / T3）两条路径都接入，子 agent 的 `agent_message_chunk` 实时以子会话 `sessionId` 下发；`StdioEventSink` 的 `ChildStreamBuffer` 聚合缓冲随之删除——原来收尾一次性发正文是因为客户端无法归属来源，按子会话路由后实时下发即可。`_peri.sourceAgentId` 元数据保留，本地 TUI 路由不受影响。另 `infer_tool_kind` 给 `Agent`/`Task` 映射 `Execute`——子 agent 会执行任务并可能改文件，缺失 kind 时客户端回落 `other`，审批策略无法区分只读与执行。验证：`cargo test -p cc-acp --lib` 292 项全过（新增 child_session 7 项），并用 `cc-code acp` 真实进程驱动子 agent 端到端确认 `subagent_update` 发出。

---

## v0.6.304 — 2026-12-02

### Fixes

- **ACP 工具结果改用标准 diff 内容，T3 Code 等客户端恢复渲染真实代码差异（#1126）**：用 T3 Code 经 ACP 打开文件改动的差异时，只显示「不支持的差异格式，正在显示原始补丁」加一行 `Added 1 line to ...` 摘要文本。根因是客户端渲染代码差异依赖两处标准协议字段，而此前都未下发：`ToolCall.locations`（客户端据此把调用归属到文件）与 `ToolCallUpdate.content: [{type:"diff", path, oldText, newText}]`（改动本体）。缺字段时客户端只能从 `rawOutput` 摘要里解析补丁，解析失败即退回原始文本。现 `cc-acp/src/event/mapper.rs` 在 `ToolStart` 对 `Write/Edit/MultiEdit` 下发 `locations` 并按 `toolCallId` 记录执行前快照与入参（事件泵顺序处理，Start 必先于 End），`ToolEnd` 据此组装 `ToolContent::Diff`：`oldText` 只取快照（未知不猜），`newText` 优先入参 `content`、其次读落盘结果，新旧一致时不下发以避免空补丁。既有 `_meta.peri.fileSnapshot` 保持不变，TUI 行为不受影响。

- **权限请求补 `kind`/`locations`，提问 id 规范化，修正审批误判与整表失败（#1126）**：审批侧，`session/request_permission` 的 `toolCall` 此前只带 title/status/rawInput，缺 `kind` 会让客户端回落成 `other`——T3 的 `acpOperationDisposition` 首行即取 `kind ?? "other"`，导致 `auto-accept-edits` 下本可自动放行的编辑变成弹窗打扰，沙箱 `workspaceWrite` 也失去越界判定依据。现补 `kind`（复用 `infer_tool_kind`）并对写类工具下发 `locations`。提问侧，客户端按原样比较 id 与 trim 后的值，带首尾空格的 id 会让**整张** elicitation 表单解析失败并直接 decline；现下发前统一 trim，空 id 与重复 id 退化为序号 id（重复 id 会让表单属性互相覆盖而丢题），回填答案仍映射回上游原始 id，选项描述注入改用同一套 wire id。验证：`cargo test -p cc-acp --lib` 289 项全过（含新增 10 项：diff content/locations/非写类工具不伪造 diff、权限 kind 与选项枚举、id trim/回溯/去重），`rustfmt --check` 通过，PR 的 Rustfmt 与三平台 Build CI 全绿。**未覆盖**：`QuestionItem` 无 `required` 概念，问题必答语义本次未引入；Bash 的 `rawOutput` 非 `{type:"bash",...,exitCode}` 结构，T3 仍会将其降级为 `dynamic_tool` 而非命令卡片，待后续单独处理。

---

## v0.6.303 — 2026-12-01

### Fixes

- **stdio 路径聚合子 Agent 流式输出，界面不再断断续续（#1123, #1124）**：通过 ACP stdio 客户端（非 TUI）使用时，子 Agent 的流式正文与主 Agent 的消息互相穿插——同一段话被切成碎片、顺序错乱；子 Agent 跨 turn 继续输出时，客户端还会反复发起新的续接轮次，表现为「一段、停顿、又一段」。根因是 `StdioEventSink` 把子 Agent 的每个 `agent_message_chunk` 直接下发，来源身份放在 `_peri.sourceAgentId` 私有字段：TUI 认识该字段并路由到独立子视口，stdio 客户端不认识，所有流汇入同一条消息流。现 `cc-acp/src/session/event_sink.rs` 新增 `ChildStreamBuffer`，按 `sourceAgentId` 聚合子 Agent 的 `AgentMessageChunk` 正文；`push_event` 拦截所有带 `source_agent_id` 的映射事件不再逐条下发，子 Agent 的思考与工具调用一并丢弃以免污染主消息流；收到 lifecycle `stopped` 时按 `instanceId` 把该子 Agent 的正文作为一条消息发出，`push_done` 兜底清空取消/异常路径的残留缓冲。仅影响 stdio 路径，TUI 走 `TransportEventSink` 行为不变；子 Agent 的过程文本不再实时可见，改为收尾时的单条消息。验证：`cargo test -p cc-acp --lib event_sink` 13 项全过（含新增聚合、清空、空白过滤、多实例排序与 `source_agent_id` 传递 5 项），`cargo clippy -p cc-acp --all-targets -- -D warnings` 无告警，`rustfmt --check` 通过，PR 的三平台 Build 与 Rustfmt CI 全绿。**未覆盖**：客户端时间线的实际显示效果与跨 turn 续接行为待真实环境验收。

---

## v0.6.302 — 2026-11-30

### Fixes

- **Windows ACP 创建会话不再卡在 Git Bash / Python 探测**：`session/new` 构建系统提示词时会运行 `bash --version` 和 Python 版本探测。原探测只隔离 stdout/stderr，stdin 默认继承；ACP 后台读取输入管道时，继承同一输入句柄的探测进程会阻塞，而且同步等待没有超时。现所有会话构建探测统一使用空 stdin，在 Windows 隐藏检测窗口，并以 2 秒为单次探测上限；超时或等待失败后终止整个探测进程树并返回不可用。Python 版本同时兼容写入 stdout 或 stderr。正常探测仍按退出码判定，不改变用户 Bash 命令的输入方式或权限。新增空输入、超时、失败/缺失程序、Python 输出及 Windows ACP 待读管道回归测试；真实 ACP 冒烟脚本会输出完整调试日志。编译和测试由 GitHub Actions 执行，本机不编译。

---

## v0.6.301 — 2026-11-25

### Fixes

- **`tools` 白名单支持前缀通配，统一三处可见性与权限判定（#1117, #1118）**：`agent.md` 的 `tools` 只认整表 `*` 和精确名，`mcp__nt-query-mcp__*` 被当作字面量做精确比较，与 `mcp__nt-query-mcp__nt-order-query` 永不相等，该 server 下全部 MCP 工具被 `filter_tools` 剔除。子 agent 因此拿不到 MCP 工具，实际退回用 `Bash` + `curl` 手工走 `initialize` / `tools/list` / `tools/call`，白名单本应是最小权限边界，结果既没生效也没被察觉。同一套「空 / 唯一 `*` / 精确匹配」判定散落在 `subagent/fork.rs` 的 `filter_tools`、`subagent/tool/mod.rs` 的 `tool_is_visible`、`subagent/tool/permission.rs` 的 `resolve_call` 三处，只改其一会造成「filter 放行、permission 拒绝」的错位，故抽出 `pattern_matches` / `allowed_matches` / `disallowed_matches` 统一复用并 accept 尾部 `*` 的前缀通配。语义上：前缀通配去掉尾部 `*` 后按前缀比较，`mcp__srv__*` 不会命中裸名 `mcp__srv`；`disallowedTools` 优先级不变，仍可精确禁用前缀通配放行的工具；精确名与整表 `*` 语义及大小写不敏感行为均保持。顺带修掉一个相邻缺陷：`filter_tools` 用原始名 `name == "Agent"` 排除递归，而 `tool_is_visible` 用规范名忽略大小写比较，实测写小写 `agent` 时排除失效（`FILTERED: ["Read", "agent"]`），子 agent 仍可拿到 Agent 工具继续派生，现统一为 `eq_ignore_ascii_case`。改动文件：`cc-middlewares/src/subagent/{fork,fork_test}.rs`、`cc-middlewares/src/subagent/tool/{mod,permission,permission_test}.rs`（新增 8 个测试用例）。验证：`cargo test -p cc-middlewares --lib` 1155 项全过、`cargo clippy -p cc-middlewares --all-targets -- -D warnings` 无告警、`rustfmt --check` 通过，PR 的 Rustfmt 与三平台 Build CI 全绿。**未覆盖**：issue 评论提到的「被授予 `Bash` 的子 agent 可从 `.mcp.json` 读取 Bearer 令牌、用 curl 绕过 MCP 工具级权限」这条路径本次未处理。

---

## v0.6.300 — 2026-11-23

### Features

- **支持 OpenCode Go 网关的会话头与鉴权（#1110, #1111）**：把 provider 的 base URL 配置为 OpenCode Go（`opencode.ai`）推理端点后，请求会被网关以 400 拒绝（`Request is missing x-opencode-session and cannot be routed efficiently`）——该网关按会话路由并聚合 prompt cache，缺少稳定的会话头就无法受理，端点实际不可用；Anthropic 端点还要求 Bearer token 鉴权。`cc-agent/src/llm/mod.rs` 新增 `apply_opencode_session_header()`：按会话 ID 注入 `x-opencode-session`（ACP 会话 ID 透传，跨轮次稳定）；**该头不按 host 过滤**——base URL 可能经自建中转指向 OpenCode，过滤会漏发，对不识别该头的 provider 它只是被忽略的额外请求头，与既有 `x-session-id`、`metadata.session_id` 的无过滤透传策略一致。`cc-agent/src/llm/url_util.rs` 新增 `is_opencode_endpoint()` 按 host 判定 `opencode.ai` / `*.opencode.ai`（覆盖 `opencode.ai.evil.com` 伪造反例）；`anthropic/invoke.rs` 对 OpenCode 端点改用 `bearer_auth` 同时保留 `x-api-key`；OpenAI 非流式（`openai/invoke.rs`）与流式（`openai/stream.rs`）路径均注入会话头。`build_reqwest_client()` 同时显式声明 `User-Agent: cc-code/<版本>`，避免被网关判定为通用 SDK 流量。改动文件：`cc-agent/src/llm/{mod,url_util,url_util_test}.rs`、`cc-agent/src/llm/anthropic/invoke.rs`、`cc-agent/src/llm/openai/{invoke,stream}.rs`（新增 5 个测试用例）。验证：原 PR 的 `cargo test -p cc-agent --lib` 708 项全过、三平台 Build CI 全绿。贡献者：ywsy。

---

## v0.6.299 — 2026-11-23

### Fixes

- **折叠态独立动作行的计数数字补加粗，与 Thought 摘要行字重对齐（#1112, #1113）**：同一屏内两类折叠摘要行承载的是同一份动作计数数据（均出自 `readonly_action_summary_ext`），但渲染走了两条路径——带前置思考的摘要行（`AssistantBubble` 的 `Reasoning` 分支、`ToolCallGroup` 的 `thinking` 分支）经 `digit_accent_spans` 把数字拆成独立 span 加粗，而前面无思考的独立只读组折叠行（`ToolCallGroup.standalone_action`）是整行单个 `Span::styled` 常规字重，导致 `Thought for 7s, read 2 files` 的数字加粗、独立的 `Read 2 files` / `Searched for 1 pattern` 数字不加粗，扫读时重点值忽强忽弱。现折叠态 `standalone_action` 分支的整串文案（首字母大写 + `(ctrl+o to expand)` 提示）改走同一套 `digit_accent_spans`：数字加粗、其余文字（含提示串）保持常规字重，颜色仍为 `inactive`（MUTED），文案、缩进、首字母大写行为均不变。改动文件：`cc-tui/src/ui/message_render/mod.rs`、`message_render_test.rs`（新增回归测试 `test_standalone_action_summary_bolds_count_digits`）。验证：PR 的 Rustfmt 与三平台 Build CI 全绿（本机因内存限制未编译，验证全部由 CI 完成）。
- **组内 Glob 结果折角前缀还原 `inactive`，与 Grep 口径一致（#1114, #1115）**：同一屏两种 Search 结果的 `⎿` 折角前缀一白一灰——#1105 把 Glob 结果正文改 `text_soft` 时把前缀折角也一起改了，而 Grep 通用分支折角仍是 `inactive`；#1107 修通用分支时只动正文，未回补 Glob 分支的前缀。现 `cc-tui/src/ui/message_render/mod.rs` 组内 Glob 分支的内容行折角前缀 `text_soft` → `inactive`，与 Grep 成功态一致；摘要行 `Found N files` 与内容行正文维持 `text_soft` 不变，仅折角前缀颜色变化，文案/缩进不动。改动文件：`cc-tui/src/ui/message_render/{mod,bash_file_inspect_test}.rs`（新增测试 `test_glob_group_branch_uses_inactive_prefix_like_grep`）。验证：PR 的三平台 Build CI 全绿。

---

## v0.6.298 — 2026-11-19

### Fixes

- **屏幕选区随消息区位移，弹窗撑开时不再盖进弹窗（#1108）**：拖选一段内容后不动鼠标，agent 此时弹出提问/审批弹窗，底部面板被撑高、消息区整体上移若干行，而 `ScreenSelection` 存的是绝对屏幕坐标且只在鼠标事件时重算，于是高亮仍画在旧行号上——压在弹窗之上，复制出来的也还是旧行号所在的内容（即弹窗底下的文字）。现新增 `ScreenSelection::shift_rows(rows, remap)`：在 `cc-tui/src/ui/main_ui/mod.rs` 每帧 `Layout::split` 之后、任何绘制之前，用消息区上下边 `y` 的差值把选区两端行号一起平移；`remap` 返回 `None` 表示该行已被遮挡/裁掉，此时整段选区作废（`clear`）——只留半截高亮会让「复制内容」与高亮对不上。消息行内的 `TextSelection` 走内容锚点（`anchor_start`/`anchor_end`）逐帧重算，不受影响。改动文件：`cc-tui/src/app/text_selection.rs`、`cc-tui/src/ui/main_ui/mod.rs`、`cc-tui/src/app/screen_selection_shift_test.rs`（新增 7 项测试）。验证：PR 的 Rustfmt、ubuntu 与 macOS Build CI 全绿（ubuntu 1658 项测试全过），Windows 平台未等待完成即合并发版。
- **补齐剩余结果正文的 `text_soft` 配色，并重写后台 sleep 拦截提示（#1107）**：接续上一条同屏两档灰的修复，`render_group_bash_body` 的 `(No output)` 兜底、`ToolBlock` 详细/折叠态的 `(No output)` / `Done`、以及 `ToolCallGroup` 详细模式下 Search 命中这类通用结果正文，此前仍是 `inactive`，现一并改为 `text_soft`。**`⎿` 折角配色与判定条件完全保持原样**（仍按 `entry.is_error` 取 `error`/`inactive`），只有正文改色。另把 `cc-tools/src/bash/mod.rs` 的 `blocked_sleep_message` 重写为完整说明：明确这是 `return Err` 拒绝执行而非警告，并说清原因（前台 `sleep` 期间整个 shell 被占住且无法响应中断），不再引导 until-loop / `run_in_background` / 拆短 sleep 这类会被别处拦掉或并不由提示决定的做法；该文案面向模型，按工具错误文案惯例固定英文（`cc-tools` 为叶子 crate，取不到 `cc-tui-core::i18n`）。改动文件：`cc-tui/src/ui/message_render/{mod,bash_status_test,bash_file_inspect_test}.rs`、`cc-tools/src/bash/{mod,sleep_guard_test}.rs`。验证：`cargo test -p cc-tools --lib sleep_guard` 12 项全过，PR 的 Rustfmt 与三平台 Build CI 全绿。

---

## v0.6.297 — 2026-11-19

### Fixes

- **工具摘要行统一改用 `text_soft`，消除同屏两种灰（#1105）**：Read 工具的折叠摘要 `⎿ Read 32 lines` 与 Glob 摘要此前取 `inactive`（默认主题 `#999999`），而同屏相邻的 Bash 输出正文取 `text_soft`（`#D0D0D0`），一屏之内出现两档不同的灰，被误认为渲染不一致。现 `cc-tui/src/ui/message_render/mod.rs` 三处摘要行统一改为 `text_soft`：`AssistantBubble` 折叠态的 Read 摘要、`ToolCallGroup` 组内的 Read 摘要、组内 Glob 摘要与其内容行。**`⎿` 折角前缀仍为 `inactive`**，「前缀暗、内容亮」的层级关系不变；展开后的正文与 Bash 输出颜色均未改动，主题调色板也未调整，其他使用 `inactive` 的位置（状态栏、占位符、分隔线、折叠提示）不受影响。改动文件：`cc-tui/src/ui/message_render/mod.rs`。验证：改动仅替换颜色取值，无逻辑变更，本地 `cargo test -p cc-tui --lib` 因构建机磁盘空间不足未完成，依赖 CI 验证。

---

## v0.6.296 — 2026-11-18

### Fixes

- **重新发布 0.6.295 的内容，修复 linux-arm64 平台包无法落库**：0.6.295 发布时 `@cc-claw/code-linux-arm64@0.6.295` 在 npm 侧停在了半提交状态——首次 `npm publish` 返回成功并提示 "being processed"，但版本最终没有出现在 packument 里；此后重试一律返回 `409 Conflict - Cannot publish over previously staged version "0.6.295"`，而 `npm stage list` 又报告该包没有任何 staged 版本，`/-/package/@cc-claw%2fcode-linux-arm64/staged` 返回 404，即这个版本既不可覆盖也不可清理。`Verify platform packages are resolvable` 在轮询 15 分钟后因它超时失败，主包因此停在 0.6.294。按 npm 官方 workaround，bump 到 0.6.296 重新发布，包内容与 0.6.295 完全一致（思考摘要标题行改用 MUTED 色，见上一条），无任何代码改动。改动文件：`npm/package.json`（`version` 与 5 个 `optionalDependencies` 同步为 0.6.296）、`CHANGELOG.md`。

---

## v0.6.295 — 2026-11-18

### Fixes

- **思考摘要标题行改用 MUTED 色，与状态栏提示行对齐（#1101, #1102）**：消息区的 `Thought for 15s, read 2 files, ran 4 shell commands (ctrl+o to expand)` 标题行此前取 `theme::thinking_body()`（`inactive` 向 `subtle` 插值 0.7，默认主题得 `#666666`），而状态栏底部语义相同的提示行取 `MUTED`（`#999999`）——两处同属一个提示层级，却差一档明暗，标题行显得比状态栏更沉。现 `cc-tui/src/ui/message_render/mod.rs` 中两处摘要行（`AssistantBubble` 的 `ContentBlockView::Reasoning` 分支、`ToolCallGroup` 的 `thinking` 分支）的 `dim` 由 `theme::thinking_body()` 改为 `theme::cur().inactive`：默认主题精确落在 `#999999`，与状态栏 `MUTED` 同色；非默认主题跟随各自调色板的 `inactive`。**思考展开后的正文 body 一律不动**，仍是更暗的 `theme::thinking_body()`，标题与正文保持一档明暗差，`dim_markdown_lines` 与 `push_thinking_body` 的着色点也未改。另新增两条测试 `test_thinking_summary_row_uses_muted_title_color` 与 `test_tool_group_thinking_summary_row_uses_muted_title_color`，断言标题 span 前景色为 `theme::cur().inactive` 且不再是 `theme::thinking_body()`。改动文件：`cc-tui/src/ui/message_render/{mod,message_render_test}.rs`、`TUI-STYLE.md`。验证：`cargo test -p cc-tui --lib muted_title_color` 2 项、`thinking` 27 项、`message_render` 250 项全过，`cargo clippy -p cc-tui --all-targets` 无 issue，PR 的 Rustfmt 与三平台 Build CI 全绿。

---

## v0.6.294 — 2026-11-18

### Performance

- **详细模式滚动长日志时不再构造整条消息的渲染成品（#1098, #1099）**：虚拟渲染此前把「测量」和「发布」耦在一起——滚动到长消息中部时先按整条消息构造一份渲染行、换行映射与链接再丢弃，最终视口发布时又整条复制一次；跨多条消息快速翻页还会把已装载的分段一路累积，直到发布阶段才开始淘汰，进程工作集随之短时抬升。现把两者解耦：`render_layout` 新增 `measure_viewport` 只做相对滚动定位与高度测量，不复制渲染行；`render` 才按视口范围发布成品，且每个分段只发布可见行加两侧各一屏的已测量缓冲——40 行视口滚进 10,001 行日志中部时只发布 120 行，与整条渲染逐行等价（`layout_test` 比对参考渲染的同一区段），滚动锚点与链接命中保持精确。分段驻留改用 `lru` crate 的 `LruCache`（工作区依赖），每次装载分段即执行字节淘汰，普通分段共享 16 MiB 估算预算，超预算的单个分段可独占缓存；原先的 `evict` 只在发布末尾跑，且用 `used_at` 时间戳自选受害者。`/gc` 的渲染内存合计把虚拟驻留分段计入，已发布窗口仍单独估算，避免重复计数。`RenderWorker` 缓存 `has_live_sources`，不再每轮扫描全部源消息判断是否有活跃工具。改动文件：`cc-tui/src/ui/render_layout/{mod,scroll}.rs`、`cc-tui/src/ui/render_thread/worker.rs`、`cc-tui/src/command/core/gc.rs`、`cc-tui/Cargo.toml`（新增 `lru` 依赖）及对应测试。验证：本地通过 24 项渲染布局测试与 67 项滚动相关测试，PR 的 Rustfmt 与三平台 Build CI 全绿。

---

## v0.6.293 — 2026-11-18

### Fixes

- **会话启动 Hook 提示紧贴发起它的用户消息（#1096）**。`SessionStart` 的汇总与失败行连续显示。异步启动 Hook 晚到的失败也会回到原用户消息下方。普通模式、详细模式和 Hook 显示开关继续按原有规则控制结果行。

---

## v0.6.291 — 2026-11-18

### Features

- **详细模式思考改为 `∴` 单行渲染，并新增「思考展示」开关（#1091, #1092）**：Ctrl+O 详细模式下，思考此前渲染成两行——一行 `Thought for Ns` 摘要、一行折角 `⎿` 正文。同一段思考在组内活跃态却是 `∴ Thinking for N chars`，冻结展开后换成另一套形态，观感割裂；展开状态下耗时摘要与正文并列也属重复信息。现详细模式把思考压成以 `∴ ` 起头的连续正文：首行 `THINKING_PREFIX`（`"∴ "`）、续行 `THINKING_HANG`（`"  "`）悬挂缩进 2 格、宽度按 `thinking_content_width(width)` 计算，配色沿用 `theme::thinking_body()`，与摘要行同色；`AssistantBubble` 的 `ContentBlockView::Reasoning` 分支与 `MessageViewModel::ToolCallGroup` 的 `thinking` 分支在详细模式下直接渲染正文并 `continue`，**摘要行整行去掉**。同时新增 `AppConfig.thinking_ui: Option<bool>`（`thinking_ui_enabled()` 缺省 `true`，`merge_overrides` 支持 workspace 覆盖），命名与语义对齐已有的 `hooks_ui`——不复用 `ThinkingConfig`，那是传给 LLM 的推理参数。`/config` 新增「思考展示 / Thinking Display」行（`ROW_THINKING_DISPLAY`，插在「Hook 显示」之后，其后各行号顺延），渲染链路新增 `RenderTask.show_thinking` + `RenderEvent::ToggleThinking(bool)` + `thinking_sensitive()` 混入 `render_key`，保存配置后即时生效，与 `ToggleHookRows` 同款。行为：开关**开**（默认）时详细模式显示 `∴` 正文、无摘要行，普通模式照旧 `Thought for Ns (ctrl+o to expand)`；开关**关**时详细模式整块思考不渲染，普通模式保留摘要行但去掉 `(ctrl+o to expand)` 尾巴——展开后本就是空的，留着提示自相矛盾。只影响渲染，思考数据始终保留在 VM 中，开关切回来历史内容可恢复。改动文件：`cc-acp/src/provider/config.rs`、`cc-tui/src/ui/branch_prefix.rs`、`cc-tui/src/ui/message_render/{mod,message_render_test,bash_file_inspect_test}.rs`、`cc-tui/src/ui/render_thread.rs`、`cc-tui-core/src/ui_state.rs`、`cc-tui/src/app/{ui_state,chat_session,mod,config_panel}.rs`、`cc-tui/src/ui/main_ui/panels/config.rs`、`cc-tui-core/locales/{zh-CN,en}/main.ftl`。验证：`cargo check -p cc-tui --all-targets` 0 error，`cargo test -p cc-tui --lib message_render` 248 项全过，`rustfmt --check` 无差异。

---

## v0.6.290 — 2026-11-18

### Refactors

- **移除 Monitor / Sleep 工具，保留阻塞 `sleep` 拦截（#1089, #1090）**：v0.6.285 为「别用 `sleep N` 占住 shell」这个目标新增了 `MonitorTool` 与 `SleepTool` 两个独立工具，并给 `Bash` 加了前台阻塞拦截。实际用下来两个工具的存在感远大于收益——等待条件本就是 `run_in_background` 的职责，多两个工具只是让工具列表更长、模型更容易选错。现整体删除 `cc-tools/src/tools/{monitor,monitor_test,sleep,sleep_test}.rs` 四个文件，`TerminalMiddleware::build_tools` 回到只返回 `Bash`，`tool_names()` 回到 `vec!["Bash"]`，`cc-tools/src/lib.rs` 移除对应导出。**拦截逻辑与替代路径全部保留**：`BLOCKED_SLEEP_MIN_SECONDS = 2`、`split_shell_subcommands`、`parse_sleep_seconds`、`detect_blocked_sleep_pattern` 与 invoke 中的拦截调用均未动，只是 `blocked_sleep_message()` 删掉了「改用 Sleep tool」那句话，保留「条件等待用 `run_in_background: true` 后台起任务并等完成通知」与 until-loop 两条替代路径。改动文件：`cc-tools/src/{lib,bash/mod,bash/sleep_guard_test}.rs`（删除 4 个源文件 + 调整 3 个）。验证：`cargo test -p cc-tools --lib sleep_guard` 12 项全过，PR 的 Rustfmt 与三平台 Build CI 全绿。

### Fixes

- **Write 新建文件的折叠提示配色对齐 `⎿` 前缀（#1090）**：v0.6.285 曾把 `… +N lines (ctrl+o to expand)` 统一改用 `inactive` 色，但对 Write **新建文件**不生效——该场景的提示行不由 `push_visual_capped_output` 产生，而走 `cc-widgets/src/diff/renderer.rs` 的 `render_new_file_code`，其提示行硬编码 `Style::default().fg(theme.dim())`（`theme.dim` 取 `subtle` = #505050），比同为提示行的 `⎿ (timeout 5m)`（`inactive` 色）明显更暗。现 `render_new_file_code` 新增第 6 个参数 `hint_color: Option<ratatui::style::Color>`，提示行改为 `hint_color.unwrap_or_else(|| theme.dim())`；`cc-tui` 工具块调用点传 `Some(theme::cur().inactive)`，`hitl_content.rs` 与 `diff_highlight_probe` 示例传 `None`（前者 `max_lines = usize::MAX`，提示行不会出现）。改动文件：`cc-widgets/src/diff/renderer.rs`、`cc-tui/src/ui/message_render/mod.rs`、`cc-tui/src/ui/main_ui/popups/hitl_content.rs`、`cc-widgets/examples/diff_highlight_probe.rs` 及对应测试。验证：`cargo test -p cc-widgets --features markdown-highlight --lib diff` 64 项全过，PR 的 Rustfmt 与三平台 Build CI 全绿。

- **工具名降至 `#F2F2F2`、思考正文降至 `#666666`（#1088）**：v0.6.287 把工具名提到纯白 `#FFFFFF`、思考正文交给 `inactive`（`#999999`），实际观感前者白得扎眼、后者在深色底上仍偏亮，两者都抢了正文的注意力。现新增两个派生色函数（沿用「派生而非新增调色板字段」的做法，绕开 `palettes_parity_test` 的字段锁定、八套主题自动跟随）：`theme::tool_name()` 对 `cur().text` 逐通道 `saturating_sub(TOOL_NAME_DIM = 13)`，默认主题下精确得 `#F2F2F2`，命名色原样返回；`theme::thinking_body()` 取 `blend_color(inactive, subtle, 0.7)`，默认主题下 `153×0.3 + 80×0.7 ≈ 102`，三通道同值得 `#666666`（取 0.7 而非 0.5 是因为思考块成段出现，只降半档仍偏亮，0.7 才与 hook 行、排队预览等 `inactive` 元素拉开层次）。着色点：`push_group_entry_header` 工具名 span、`ToolCallGroup` 的 `ToolCallState::new(display_name, ...)` 与 `name_style` 改走 `tool_name()`；`dim_markdown_lines` 无前景色 span、`push_thinking_body` 的 `prefix_style`、`AssistantBubble` 思考摘要行、`ToolCallGroup` 组内思考摘要行四处的 `= theme::cur().inactive` 改走 `thinking_body()`。`inactive` 本身未动——它还被 hook 汇总行、排队预览、Bash `⎿` 前缀等 60 余处共用。改动文件：`cc-tui-core/src/theme/mod.rs`、`cc-tui/src/ui/message_render/{mod,message_render_test}.rs`。验证：`cargo check -p cc-tui --all-targets` 通过，`cargo test -p cc-tui --lib message_render` 246 项全过，PR 的 Rustfmt 与三平台 Build CI 全绿。

---

## v0.6.289 — 2026-11-17

### Fixes

- **思考正文配色回退到 INACTIVE，用户气泡翻白改由 agent 真正接活触发（#1082）**：修 #1074 / #1075 引入的两处观感偏差。**思考正文色**：`theme::thinking_body()` 取 `inactive`（#999999）向 `thinking`（#A2A9E4）插值 25% 得到 `#9B9DAC`，灰里透蓝紫；同屏的 hook 汇总行走纯 `inactive`，两行色相不一致显得突兀。整段删除该派生函数，三处着色点（思考正文 / `Thought for Ns` 摘要行 / `ToolCallGroup` 组内思考行）统一改用 `theme::cur().inactive`，同屏不再有色相跳变，八套主题各自跟随自身调色板。**用户气泡翻白时机**：原先按下回车、消息交出瞬间就翻白，但那只是「消息进了队列」，agent 真正开始干活是稍后的事，事件中途失败时会出现「白字却什么都没发生」。改为 `App::mark_turn_user_dispatched()`，由 agent 首次产出正式内容（`AssistantChunk` 正文文本或 `ToolStart` 工具调用）触发，从尾部找到未送出的气泡翻白并重建一次；纯思考（`AiReasoning`）不算正式内容，排队中的消息不在 `view_messages` 内不受影响；提交路径与后台结果续接路径均不再在 `apply_pipeline_action` 前调用 `mark_dispatched()`。历史消息快照仍恒为 `dispatched: true`，打开旧会话观感不变。改动文件：`cc-tui-core/src/theme/mod.rs`、`cc-tui/src/app/{agent_ops/mod,agent_render,agent_submit}.rs`、`cc-tui/src/ui/message_render/{mod,message_render_test}.rs`，文档同步 `TUI-STYLE.md`（4 处 dim 断言同步改为 `theme::cur().inactive`）。验证：`cargo check -p cc-tui-core -p cc-tui --lib` 通过，PR 的 Rustfmt 与三平台 Build CI 全绿。
- **补齐同一 assistant 消息内 text → reasoning 的块边界空行（#1084, #1083）**：上下文压缩代理把 `📦 [ACP] Compressed …` 通知作为 text block 注入 assistant 消息，与紧随的 `Thought for Ns, ran N shell commands (ctrl+o to expand)` 摘要行紧贴，缺空行分隔，连续多条时整段糊成一片。根因在同一 `AssistantBubble` 的 `for block in blocks` 循环内：`ContentBlockView::Text` 分支渲染完直接结束、不补空行，而 `ContentBlockView::Reasoning` 分支只在**尾部**补空行（`DetailMode` 关闭时），于是消息**内部**的 text → reasoning 边界没有分隔；消息**之间**由 `render_thread.rs` 末尾补空行 + 全局空行 dedup 保证，所以问题只在同一条 assistant 消息内暴露。现于 `ContentBlockView::Reasoning` 分支入口补块边界空行，仅当 `lines` 非空且最后一行含非空白内容时才 push，思考作为首个 block 的常规路径（后台 continuation、AskUser 气泡等）`lines` 为空不触发、渲染结果不变。改动文件：`cc-tui/src/ui/message_render/mod.rs`。验证：`cargo test -p cc-tui --lib message_render` 246 项全过，`cargo fmt -p cc-tui` 已执行，PR 的 Rustfmt 与三平台 Build CI 全绿。

---

## v0.6.288 — 2026-11-17

### Fixes

- **PermissionRequest hook 的裁决终于能被读到，HTTP hook 熔断不再静默（#1078, #1079）**：桌面宠物组件 clawd 这类外部审批方通过 HTTP hook 参与权限裁决时，peri 收到响应却当没看见——界面上只有一行 `1 PermissionRequest hook ran · 0ms`，既看不到裁决内容，也看不到任何失败原因。根因有两处。**其一，响应字段没接上**：`SyncHookResponse` 的 `hook_specific_output` 字段缺少 camelCase 重命名，serde 按 snake_case 找不到真实 JSON 里的 `hookSpecificOutput`，于是整个字段被静默丢弃——不只是 `PermissionRequest`，`PreToolUse` 的 `updatedInput` / `permissionDecision` 同样一直解析不出来（既有测试都是直接构造 Rust 结构体而非真实 JSON，把这个缺口盖住了）。现补 `#[serde(default, rename = "hookSpecificOutput", alias = "hook_specific_output")]`，并新增 `HookSpecificOutput::PermissionRequest` 变体与 `PermissionRequestDecision` 类型（`behavior` 为 `allow` / `deny`，allow 可带 `updatedInput`），解析后 allow 转成 `PermissionOverride{decision: Allow}` 跳过审批弹框、deny 转成 `PermissionOverride{decision: Deny}` 当场拒绝并带上原因——与参考实现的 `PermissionRequestHookSpecificOutputSchema` 口径一致。**其二，熔断期被当成「正常跑完」**：HTTP hook 连接失败会把端点熔断 300 秒，熔断期内 peri 直接短路返回 `Allow` 且一个包都不发，但这条短路只写了 debug 级日志，默认 `RUST_LOG=info` 下没有任何提示——上报时却按「ran=1、耗时 0ms」记账，于是凭空多出一条「PermissionRequest hook ran · 0ms」的假成功记录。实测日志里同一端点连续 37 次 `HTTP hook request failed, tripping circuit breaker for 300s`，之后每次触发都显示 0ms。现短路改回 `HookAction::Error`，理由写明「endpoint circuit breaker open (cooling down 300s)」，与参考实现「hook 失败产出一条可见的 non_blocking_error 记录、不阻断调用」的处理对齐。改动文件：`cc-middlewares/src/hooks/types.rs`、`cc-middlewares/src/hooks/output_parser.rs`、`cc-middlewares/src/hooks/executor.rs` 及对应测试（新增 4 项输出解析测试、2 项类型反序列化测试，并更新 2 处熔断断言）。影响：hook 失败不再伪装成成功；权限裁决被 hook 明确 allow/deny 时，行为与参考实现一致；`HookAction::Error` 依旧不阻断工具调用，审批回落到 peri 自身的 HITL 弹框。验证：`cargo test -p cc-middlewares -j 1 --lib -- hooks::` 196 项全过，`cargo clippy -p cc-middlewares --all-targets` 无告警，PR 的 Rustfmt 与三平台 Build CI 全绿。

---

## v0.6.287 — 2026-11-17

### Fixes

- **消息流三处配色调整：工具名亮白、思考正文提亮、用户消息按投递状态翻白（#1074, #1075）**：三处都是「让固定字段更易扫读」方向，不改布局与交互。**工具名**：此前是 `TEXT_SOFT`（#D0D0D0），与同行参数摘要同色，一行内两个字段争抢注意力；改为 `TEXT`（#FFFFFF）后工具名成为行内唯一被强调的固定字段，状态语义仍由 `●` 指示器承载（PR #914 曾反向改回 `TEXT_SOFT`，本次按最新偏好调回），单条 `ToolBlock` 与 `ToolCallGroup` 组内条目两条路径同步。**思考正文**：原来用 `subtle`（#505050），深色底上几乎不可读；新增派生函数 `theme::thinking_body()`，取 `inactive`（#999999）向 `thinking`（#A2A9E4）插值 25%，保留紫调且明显暗于正文——派生而非新增调色板字段，八套主题自动跟随各自的 `inactive`/`thinking`，不触发 `palettes_parity_test` 的字段锁定；思考摘要行（`Thought for Ns`）同款提亮，并保留「活跃与冻结同色」不变性，冻结瞬间无亮度跳变。**用户消息**：正文原本无前景色（终端默认），无法表达「是否已被 agent 接收」；`UserBubble` 新增 `dispatched` 字段，未送出渲染 `MUTED`（与排队区预览一致）、已送出渲染 `TEXT`，提交路径在 `apply_pipeline_action` 前调用 `mark_dispatched()`，历史消息快照一律 `true`，子会话「投递确认前的用户消息」保持 `false`；`dispatched` 参与 `Hash`，否则渲染线程会命中缓存行停在灰字。提交瞬间「灰 → 白」形成转正反馈。改动文件：`cc-tui/src/ui/message_render/mod.rs`、`cc-tui-core/src/theme/mod.rs`、`cc-tui-core/src/message_view/mod.rs`、`cc-tui/src/app/agent_submit.rs`，文档同步 `TUI-STYLE.md`。验证：新增 `test_user_bubble_body_color_follows_dispatched_state` 覆盖三种情形，`cargo test -p cc-tui --lib message_render` 246 项全过、`-p cc-tui-core --lib` 247 项全过，PR 的 Rustfmt 与三平台 Build CI 全绿。

---

## v0.6.286 — 2026-11-17

### Chores

- **版本号 bump 至 0.6.286**：由 `auto-release-npm.yml` 自动发布流程产出，仅更新 `npm/package.json` 的 `version` 与 5 个平台包（`win32-x64` / `darwin-x64` / `darwin-arm64` / `linux-x64` / `linux-arm64`）在 `optionalDependencies` 中的版本钉，无代码或行为变更。

---

## v0.6.285 — 2026-11-17

### Fixes

- **不再把 `<system-reminder>` 原文漏给 hook / 界面（#1071）**：桌面宠物组件 clawd 会把 hook 收到的用户提示词原样展示，而 `cc-tui` 在提交时把滞留的后台任务通知拼成 `{用户输入}\n\n<system-reminder>\n{通知}\n</system-reminder>` 一起入库，`cc-middlewares` 的 `before_agent` 又直接取整条 Human 消息作为 `UserPromptSubmit` hook 的 `prompt`，于是 XML 标签连同内部 `<task-id>`、`<output>` 路径一起显示在 clawd 上；界面侧本应剥离标签，但清洗用的是首尾各 `replacen` 一次，标签位于中间时剥不掉，只在消息视图层被判为「含提醒」后整条替换成摘要，中间文本仍会漏出。现两侧都改为按区间切除：`cc-middlewares` 新增 `strip_system_reminder`，只要出现开标签就切掉整段（含未闭合标签之后的全部内容），保证发给外部 hook 的 `prompt` 不含任何内部标记；`cc-tui-core` 的 `strip_system_reminder` 按「开标签前有无用户正文」区分形态——**拼接形态**（前面有用户输入）连同提醒正文一并切除，通知已由 `SystemNote` 单独呈现；**包裹形态**（如整条被标签包住的 compact 摘要）只剥标记、保留正文，用户仍能看到摘要。同时把后台通知的判定挪到剥离之后，避免拼接形态被提前截成纯 `SystemNote` 而丢掉用户输入气泡。改动文件：`cc-middlewares/src/hooks/middleware.rs`、`cc-tui-core/src/message_view/{utils.rs,mod.rs}` 及各自测试（新增包裹形态保留正文、未闭合包裹保留正文等回归）。验证：PR #1071 的 Rustfmt、ubuntu、macos、windows 四道 CI 全绿。

- **Bash 前台阻塞 `sleep` 改为提示改用 Monitor / Sleep（#1070）**：模型常写 `sleep 30` 或 `sleep 5 && check` 来等待条件，这会占住整个 shell 进程，期间无法响应中断、也看不到任何输出，用户只能干等。现在前台 `Bash` 调用以 `sleep N`（N 取自首个以 sleep 开头且无后续管道的命令）开头且 `N >= 2` 时直接拒绝执行，返回提示引导模型改走：条件等待用 `Monitor`（后台起任务并返回 `taskId` + 输出文件）、单纯等待用 `Sleep`（`duration_seconds`，不占 shell 进程，可被 Ctrl+C 打断）。`sleep` 不足 2 秒属于限流写法，照常放行；`run_in_background` 与 `Monitor` 场景不受限。改动文件：新增 `MonitorTool`、`SleepTool`，`BashTool` / `PowerShellTool` 增加入参校验与配套提示词。影响：既有测试中依赖裸 `sleep N` 真实等待的用例改用循环等待命令。

### Chores

- **Write 工具折叠提示配色对齐 `⎿` 前缀（#1070）**：`… +N lines (ctrl+o to expand)` 此前用 `subtle` 色，比同为提示行的 `⎿ (timeout 5m)`（`inactive` 色）更暗，视觉上不统一。现统一改用 `inactive`。

---

## v0.6.284 — 2026-11-16

### Chores

- **全仓 rustfmt 格式化并新增 CI 格式门禁（#1067, #1068）**：仓库既无 `rustfmt.toml` 也无格式化基线，`cargo fmt --all -- --check` 在 45 个文件上报差异（累计 +713 / −340），而 CI 只有 build / test / clippy 三个 job，格式把关完全依赖本地 `lefthook.yml` 的 pre-commit——未执行 `lefthook install`、或提交时用 `--no-verify` 的未格式化代码可以一路合进 `main`。现按 rustfmt 默认风格（edition 取自各 crate 的 `Cargo.toml`，workspace 为 2021）重排这 45 个 `.rs` 文件，全部为超长调用折行、缩进与空行规范化，无任何逻辑变更；并在 `.github/workflows/ci.yml` 新增独立 `fmt` job（`ubuntu-latest`，置于 `build` 之前）执行 `cargo fmt --all -- --check`，与本地 hook 同一判定规则，未格式化代码在 PR 阶段直接变红（格式判定与平台无关，故不参与三平台构建矩阵）。验证：`cargo fmt --all -- --check` 退出码 0、`cargo check --workspace --all-targets` 0 error / 0 warning、`cargo test --workspace` 2177 passed（唯一失败为本机未安装 PowerShell 7 的 `pwsh` 用例，`#[cfg(windows)]` 且要求原生 `pwsh`，与格式化无关，CI 的 windows runner 自带 pwsh）、PR #1068 新增的 `Rustfmt` 门禁 18 秒通过。

---

## v0.6.283 — 2026-11-16

### Fixes

- **声明 MSRV 并修正平台相关依赖（#1066）**：rustc 1.93 上首次 `cargo build` 直接失败——`sysinfo 0.39` 要求 rustc >= 1.95，而项目未声明最低版本，用户只能看到来自依赖内部的报错。现新增 `rust-toolchain.toml`（`channel = "stable"` + rustfmt/clippy 组件），并在根 `Cargo.toml` 声明 `workspace.package.rust-version = "1.97"`（`u64::isolate_lowest_one` 稳定版本与 sysinfo 要求取高者），11 个成员继承；同时修正三处依赖声明位置与代码实际使用平台不符的问题：`cc-agent` 的 `encoding_rs` 移入 `cfg(windows)`，`cc-tools` / `cc-terminal` 的 `tempfile` 移入 `dev-dependencies`，`cc-tui` 从 `cfg(not(windows))` 移除 `mimalloc` / `libmimalloc-sys`，`cc-acp` 删除未引用的 `agent-client-protocol-tokio`；并修复一条在 root 与 Windows 环境下必失败的测试（`cc-tools/src/tools/filesystem/write_test.rs` 特权 Unix 与 Windows 改用 ENOTDIR 分支）。验证：`cargo build --workspace` 零告警，`cargo test --workspace` 5017 passed / 0 failed / 30 ignored；非 Windows 构建少编译 mimalloc 与 `libmimalloc-sys`（后者含 C 源码），测试行为不变。

---

## v0.6.282 — 2026-11-16

### Fixes

- **修复首轮会话标题被思考残片污染（#1064, #1065）**：新开会话发出首轮消息后，标题栏显示的不是会话主题而是模型的思考过程（形如「我们需要回答用户？但注意系统说你是会话主题生成工具…」），并写入会话库 `threads.title` 持久化。原因是标题提炼请求在 `cc-tui/src/terminal_title.rs` 硬编码了 `max_tokens: 30` 且经 `provider.into_model()` 继承会话的 thinking 配置——推理模型的思考与正文共享同一份输出预算，30 个 token 被思考全部吃光后 API 以 `stop_reason = max_tokens` 返回截断结果，响应 `content` 是思考残片而非标题，被原样渲染成标题并落库（实测同配置 `max_tokens=1024` 时 `stop_reason=end_turn`、标题正常）。现移除硬编码的 `max_tokens`（它是上限而非预留，放宽不额外计费），拆出 `build_title_request` / `extract_title_from_response` 两个纯函数，并新增截断守卫：`stop_reason == MaxTokens` 一律丢弃、回退本地确定性标题；同一教训与规则提炼路径（`cc-middlewares/src/hitl/jev/rules.rs`）的既有结论对齐。改动文件：`cc-tui/src/terminal_title.rs`、`cc-tui/src/terminal_title_test.rs`（新增 8 条回归：锁死「标题请求不得自带 `max_tokens`」与「截断响应必须丢弃」）。验证：`cargo test -p cc-tui --lib -- terminal_title` 8/8 通过；`cargo clippy -p cc-tui --all-targets -- -D warnings` 干净；真实网关端到端对照修复前 5/5 截断为思考残片、修复后 5/5 输出正常标题（均在 8s 硬超时内）；PR #1065 三平台 CI 全绿。

---

## v0.6.281 — 2026-11-15

### Fixes

- **连按 Enter 不再被误判为多行粘贴（#1060, #1061）**：Windows Terminal 上，Agent 运行（loading）期间连续按 Enter，输入框会偶发凭空出现 `[Pasted text #N +X lines]` 占位符，而用户并未执行任何粘贴操作。原因是模拟粘贴检测（为不支持 bracketed paste 的终端把逐字符 Key 突发合并成 `Event::Paste`）的起始窗口用 `pump.next(START_WINDOW = 1 ms)` 实现，但输入泵对内部队列里已缓存的事件会立即返回、根本不看 deadline，「1ms 内是否还有后续事件」实际退化成「输入泵此刻是否已有排队事件」；主线程渲染/流式处理让队列积压，连按时多个 Enter 同时排队，被合并为 `Event::Paste("\n\n")`，再经 `paste_line_count > 1` 折叠成占位符落进输入框。现给事件带上被读到瞬间的到达时刻（`StampedEvent` 在输入线程 `event::read()` 返回后立刻打点），起始探测与空闲续帧一律改按真实到达间隔判定，超窗事件退回队列按独立按键逐轮处理——既不并入粘贴也不丢弃，事件顺序保持单调；顺带修掉「加载/流式卡顿期间快速打字被误判成粘贴」的同类隐患。改动文件：`cc-tui/src/event/input_pump.rs`、`cc-tui/src/event/mod.rs`、`cc-tui/src/event/mouse_batch.rs`，以及 `input_pump_test.rs` / `mouse_batch_test.rs` / `responsiveness_test.rs` / `hover_console_test.rs` / `paste_boundary_test.rs`（新增 4 条回归：积压多 Enter 必须逐个独立提交、超窗事件必须推迟到下一轮、0.5ms 慢连发仍合并为完整 Paste、2ms 间隔超出起始窗口必须拆分）。验证：`cargo test -p cc-tui --lib` 1621 passed / 0 failed；`cargo clippy -p cc-tui --all-targets` 0 warning；反转验证（临时把 START_WINDOW 放大成旧语义）下新增回归测试失败并打印 `left: Paste("\n\n")`，确认测试非空转；PR #1061 的 Linux、macOS、Windows 三平台 workspace build 全部通过。

- **修复 `cc-code update` 在 Windows 上解压阶段必然失败（#1058, #1059）**：`cc-code update` 与官方脚本安装（`irm … | iex`）在 Windows 上必然报「使用"2"个参数调用"ExtractToDirectory"时发生异常:"未能找到路径 …\npm-vX.Y.Z\cc-code-windows-x86_64.zip"的一部分"」，用户完全无法升级。原因是 v0.6.279 为绕开 Windows PowerShell 5.1 缺少三参数 `ExtractToDirectory` 重载的问题，把覆盖语义改由「解压前删除并重建 `$VersionDir`」保证，而 `$ZipPath` 恰好就在 `$VersionDir` 内，删除目录时把待解压的 zip 一起删掉了，解压随即找不到源文件。现把 zip 改到系统临时目录（`[System.IO.Path]::GetTempPath()`），收尾仍按变量清理、不在安装目录留下归档残留。覆盖语义不变（重复安装同版本仍由解压前删除目录保证），checksum 缺失 / 摘要不匹配等失败分支的 zip 清理逻辑不变，Unix 侧 `install.sh` 不涉及（`tar -xzf` 前不删 `VERSION_DIR`）。改动文件：`scripts/install.ps1`。验证：本机 PowerShell 5.1 实测原路径必然复现、新路径解压成功。（运维提示：0.6.279 / 0.6.280 二进制内嵌的 `CC_INSTALL_SCRIPT_REF` 钉在含缺陷的 commit 上，这两个版本**无法自更新**，是最后需要手工 `irm https://raw.githubusercontent.com/cc-claws/cc-code/main/scripts/install.ps1 | iex` 的版本；0.6.281 起 ref 已含本修复，`cc-code update` 恢复正常。）

---

## v0.6.280 — 2026-11-14

### Fixes

- **报错后失败总结行不再被补发的 Done 清空（#1055, #1056）**：TUI 中一轮以 LLM 报错结束时（如 provider 端点不可达，界面出现 `Agent Error` 卡片），错误卡片下方完全空白——正常完成时可见的 `✻ Charged for 36s · done 20:29` 总结行消失，本轮耗时与完成时刻无从获知。原因是结算顺序：ACP executor 恒定先发 `Error` 再补发 `AgentDone`，`handle_error` 经 `cleanup_agent_state(Some(..))` 写入失败总结行后，紧随的 `handle_done` 会以 `langfuse_error = None` 再走一次同一函数；此时 `is_abnormal` 因 `reconcile_already_done` 仍为真，落进清空支执行 `clear_summary()`，把刚写入的失败总结行连同耗时、完成时刻一起擦掉，`persist_last_task_summary()` 也随之被覆盖成 `None`，`-c`/`-r` 恢复会话时失败耗时同样丢失。现于清空支增加 `last_summary_is_error()` 守卫——已结算为失败总结行时不再清空；中断 / 取消清的是非错误态总结行，行为不变。改动文件：`cc-tui/src/app/agent_ops/lifecycle.rs`（守卫）、`cc-tui/src/ui/main_ui/message_area_test.rs`（新增回归 `test_handle_error_then_done_retains_failed_summary`，按真实事件时序 `AgentError` → `Done` 断言失败总结行存活；原测试只覆盖 `handle_error` 单步，正是该缺陷的盲区）。验证：`cargo test -p cc-tui --lib` 1617 passed / 0 failed；PR #1056 的 Linux、macOS、Windows 三平台 workspace build、tests、Clippy 全部通过。
- **解除 clippy 1.100.0 新增告警造成的 CI 门禁全平台失败（#1056）**：stable 通道升到 1.100.0 后，`needless_range_loop` 命中 `cc-widgets/src/markdown/mod_test.rs` 两处 `for i in 1..len` 索引循环，使 `main` 与所有 PR 均无法通过 Clippy 步骤——非代码回归，属 toolchain 漂移（1.100.0 于 2026-11-09 发布、stable 约 11-12 切换，同期 `main` 上一轮 CI 仍为绿）。现改为 `text.lines.iter().enumerate().skip(1)`，与原索引语义等价。仅测试代码，无产品行为变更。改动文件：`cc-widgets/src/markdown/mod_test.rs`。

---

## v0.6.279 — 2026-11-12

### Fixes

- **修复 Windows PowerShell 5.1 上安装/更新脚本解压失败（#1052, #1053）**：`scripts/install.ps1` 的解压步骤使用 `Expand-Archive -Force`，其「覆盖已存在目录」语义依赖 .NET 的三参数 `ExtractToDirectory(path, dest, overwrite)`，而 Windows PowerShell 5.1 的 .NET Framework 4.8 只提供 `(path, dest)` 与 `(path, dest, encoding)` 两个重载，调用即抛「找不到"ExtractToDirectory"的重载，参数计数为:"3"」，导致 `cc-code update` 与官方脚本安装（`irm ... | iex`）在 5.1 环境下整体不可用。现改为先删除已存在的版本目录，再直接调用两参数重载 `ExtractToDirectory(path, dest)`，覆盖语义由前置删除保证。改动文件：`scripts/install.ps1`。验证：本机 PowerShell 5.1.19041.6456 实测原路径复现失败、新路径解压成功且覆盖语义正确；`[Parser]::ParseFile` 语法解析通过。

---

## v0.6.278 — 2026-11-12

### Fixes

- **worktree 隔离区删除失败不再卡死会话（#1049, #1051）**：在隔离 worktree 内把分支改名后再 `ExitWorktree {action: "remove"}`，checkout 目录实际已被删除，但按登记旧名 `git branch -D` 失败使 `worktree::remove` 整体返回 Err，调用方提前 return 跳过紧随其后的状态复位——会话目录仍指向已删除路径，之后每次 Bash 调用都无法启动（Windows 报 os error 267），`EnterWorktree` 也无法自救。现 `remove()` 中分支清理失败降级为警告（checkout 已移除即视为删除成功，残留分支不构成幽灵状态）；`ExitWorktree` 删除报错后先检查目录是否仍在，已不在则照常执行 `forget_session` + 目录复位，只有目录仍存在才当作真失败。改动文件：`cc-tools/src/worktree/mod.rs`、`cc-middlewares/src/tools/worktree_tool.rs`。新增两条回归测试均先在原实现上失败验证非空转（分支改名后删除复位端到端）。验证：PR #1051 的 Linux、macOS、Windows 三平台 workspace build、tests、Clippy 全部通过。

---

## v0.6.277 — 2026-11-12

### Fixes

- **恢复输入框 │ 细线光标（回归自 #1043，#1050）**：v0.6.276 为修复长草稿光标越界，把 `draw_bar_cursor` 的竖线光标整体替换为 tui-textarea 原生 REVERSED 反色块光标，越界修好但视觉回归——输入框竖线消失。现恢复 │ 细线绘制的完整旧行为：行内光标右移后续文本腾出 1 格（防抖动）、行首画在左侧内边距不占文本位、行尾覆盖尾部空格、闪烁灭相留空格；同时保留 v0.6.276 的滚动可见性修复——光标坐标不再自行计算（旧实现在长草稿/长行时越界丢失），改为渲染后反查 REVERSED 定位标记，借 tui-textarea 内部滚动使长草稿垂直滚动与长行水平滚动后光标仍可见，渲染后清除标记不残留反色格。改动文件：`cc-tui/src/ui/main_ui/mod.rs`（恢复 `draw_bar_cursor` / `write_cursor_cell`，定位改为反查）、`cc-tui/src/ui/main_ui/input_draft_test.rs`（光标定位断言改为竖线符号，行首断言按旧行为落左侧内边距）。验证：PR #1050 的 Linux、macOS、Windows 三平台 workspace build、tests、Clippy 全部通过，长草稿滚动、长行水平滚动、shell 前缀隐藏、闪烁灭相四组回归保留。

---

## v0.6.276 — 2026-11-12

### Fixes

- **跨长消息滚动不再跳位、窗口缩放残影清理、多行草稿布局稳定与 worktree 删除后工具目录跟随（#1042, #1044, #1045, #772, #1043）**：一并修复 TUI 视口与 worktree 切换中四个可复现问题。**滚动跳位**：跨未测量的长消息向上滚动时先测量实际跨过的消息再消费滚轮距离，连续输入、反向滚动和重排按 revision 确认，避免跳过内容或重复移动；未被渲染结果确认的滚轮批次随 `ViewportAnchor` 保留在 `pending_relative_scroll`，不在估算坐标顶部提前丢弃。**窗口残影**：紧凑启动后缩小、放大终端时，先清理重排到新视口之外的旧状态行再完整重绘，避免重复底栏；清理覆盖当前可见网格并保留滚动历史。**worktree 工具目录**：`ExitWorktree` 删除目录后，已有 Bash 与文件工具每次调用读取当前会话目录（`SessionCwd` 共享句柄），避免从已删除路径启动失败（Windows 错误 267）；主代理审批目录同步更新，子代理仍保留原作用域。**草稿布局**：多行草稿只借用已分配视口中的消息区，不推动 inline 视口增长；补齐输入高度上限及长草稿光标可见性，删除后恢复布局。改动文件：`cc-tui/src/app/{chat_session,message_state,thread_ops,ui_state}.rs`、`cc-tui/src/ui/render_thread{,/worker}.rs`、`cc-tui/src/ui/main_ui/{viewport_layout,message_area,mod}.rs`、`cc-terminal/src/terminal_backend/viewport.rs`、`cc-middlewares/src/tools/worktree_tool.rs`、`cc-tools/src/bash/mod.rs`、`cc-agent/src/session_cwd.rs`、`cc-tools/src/tools/filesystem/*.rs` 及对应测试与文档。新增回归覆盖滚动 revision 确认、尾部消失、极小窗口、视口去重、草稿光标可见性（输入高度函数 harness 2,113,528 组组合验证）与 worktree 目录跟随。验证：PR #1043 的 Linux、macOS、Windows 三平台 workspace build、tests、Clippy 全部通过。
- **后台任务结果去重守卫与通知文本共用单一事实来源（#1046, #1047）**：后台任务续接的去重守卫 `is_bg_result_delivered` 原先用独立硬编码字面量判重，与 `BackgroundTaskResult::to_notification()` 生成通知文本的前缀各自维护一份；任一处改措辞都会静默失配，导致已投递结果在续接时被再次以合成 `tool_result` 注入，同一份 output 在上下文出现两次。现新增 `BackgroundTaskResult::notification_prefix()` 收敛为单一事实来源，`to_notification()` 复用它拼接（输出逐字节不变），守卫改调同一份判据；新增跨 crate 不变量测试锁死「通知必须以前缀开头」，负向验证确认测试非空转。该文本刻意不走 i18n（属 agent 内部上下文），故采用共享生成逻辑而非翻译化。改动文件：`cc-agent/src/agent/events.rs`、`cc-acp/src/session/executor.rs` 及对应测试。验证：PR #1047 的 Linux、macOS、Windows 三平台 workspace build、tests、Clippy 全部通过。

---

## v0.6.275 — 2026-11-12

### Fixes

- **进入/退出 worktree 后状态栏及时跟随目录（#1039, #1040）**：`EnterWorktree` 成功后原先要等下一次 prompt 才发送目录变化通知；运行中追加消息仍属同一轮，状态栏会一直显示主工作区分支。现向 `TransportEventSink` 注入共享会话 cwd，在工具结果与结束通知之前发送 `notifications/peri/cwd_changed`，覆盖 `ExecuteExtraTool` 包装调用，并串行去重、失败重试；TUI 清空旧 Git 缓存并替换查询器，避免旧目录的在途结果覆盖新分支。下一轮的目录提醒与指引重载保留。
- **修复任务完成后长期停留在 Retrieving（#1039, #1040）**：跨轮工具缓存持有 worktree 工具及其 `HookRuntime`，间接保留主事件通道的 Sender；清掉原始发送端后，事件泵仍等不到 EOF，导致模型和 prompt 已完成但 TUI 收不到 Done。现由执行结束信号显式关闭接收端，完整排空已入队事件后发送唯一完成通知，正常、错误与取消共用该收尾路径；迟到事件被拒绝，避免下一轮释放旧工具时补发 Done。同步修正超时日志，避免误导为 Langfuse flush 阻塞。

改动文件：`cc-acp/src/session/{event_sink,executor}.rs`、`cc-acp/src/session/acp_server/{mod,prompt}.rs`、`cc-tui/src/app/agent_ops/acp_bridge.rs` 及对应测试。新增 13 项回归，覆盖目录通知、并发去重、失败重试、保留 Sender 时的收尾、尾部事件排空和 TUI 缓存/会话过滤。验证：PR #1040 的 Linux、macOS、Windows 三平台 workspace build、tests、Clippy 全部通过。

---

## v0.6.274 — 2026-11-11

### Features

- **Git worktree 能力落地：启动参数、两个 Agent 工具、四个 hook 事件与子 Agent 隔离（#1034）**：worktree 此前只存在于提示词的一句「不承诺隔离」，代码层面没有可执行的能力。现把隔离补齐——**启动参数**：`cc-code --worktree [NAME]` 直接在隔离 checkout 里启动 TUI（目录落 `~/.cc-code/worktrees`，分支 `worktree/<name>`，不传名称用随机名；只对 TUI 生效，`acp` / `plugin` / `update` 子命令不受影响），退出时若仍停在会话内创建的 checkout 里，逐个询问 keep / remove，删除只在用户明确同意时发生。**Agent 工具**：新增 `EnterWorktree` / `ExitWorktree`——前者按 HEAD 建 `worktree/<name>` 分支的独立 checkout 并把会话工作目录切进去（下一轮生效），托管目录优先仓库内 `.claude/worktrees`（创建时自动写入 `.git/info/exclude`，不污染 `git status`），不在 Git 仓库内时回退 `~/.cc-code/worktrees`；名称按「分段白名单 + 64 字符」校验，同名目录直接复用；后者按 keep / remove 收尾，存在未提交文件或新增提交时默认拒绝删除（需显式 `discard_changes`），且只作用于本会话创建的 worktree——跨会话或手工 `git worktree add` 的目录一律不碰，进程重启后回退读磁盘登记快照。**Hook 事件**：新增 `WorktreeCreate` / `WorktreeRemove` / `PermissionDenied` / `CwdChanged` 四个事件，`HookRuntime` 抽为可跨组件共享的执行器，工具这类链外组件也能触发 hook；`WorktreeCreate` hook 可以否决创建或直接交出目录（交出目录时完全不调用 git）。**权限裁决**：`permissionDecision` 的 allow / deny / ask 真正生效——allow 跳过审批弹框，deny 当场拒绝。**会话目录**：新增 `SessionCwd` 共享句柄，ACP 每轮从它取 cwd 并发出 `notifications/peri/cwd_changed`，TUI 状态栏的 git 探测跟随该目录，目录变化后向对话追加 cwd reminder 并按新目录重读 CLAUDE.md / AGENTS.md（会话内冻结的系统提示不受影响）。**子 Agent 隔离**：`isolation: "worktree"` 真正生效——独立 checkout 运行，留下改动则保留并把路径写回结果，无改动删除，变更统计失败按「未知即不安全」保留。改动文件：`cc-tools/src/worktree/`（创建 / 列表 / 删除 / 变更统计）、`cc-middlewares/src/tools/worktree_tool.rs`（两个工具与会话登记）、`cc-middlewares/src/hooks/{types,runtime,executor,permission_bridge}.rs`、`cc-middlewares/src/subagent/tool/execute_bg.rs`、`cc-agent/src/session_cwd.rs`、`cc-acp/src/session/acp_server/prompt.rs`、`cc-tui/src/main.rs` 与 `cc-tui/src/app/agent_ops/acp_bridge.rs`。验证：`cargo check`（cc-middlewares / cc-tools / cc-acp / cc-tui，含 bins）通过；`cargo test`（cc-middlewares 1135、cc-tools 294、cc-acp 262、cc-tui-core 241）通过；`cargo clippy --all-targets -D warnings` 通过。特性/影响：worktree 从「模型口头承诺」变成有工具、有 hook、有退出清理的可执行隔离；既有会话目录与工具调用路径不受影响。

---

## v0.6.273 — 2026-11-11

### Fixes

- **工具错配改道后历史回放不再显示「声明名 + 改道后输出」杂交体（#1027）**：模型声明工具 A 却传工具 B 的参数、经自动改道（`rescue_mismatched_call`）实际执行 B 后，历史回放（`StateSnapshot` 到达 / `resume` / 会话恢复）把该调用渲染成杂交体：头部是**声明名**（如 `● Bash` 且无参数摘要括号——`tool_display` 按声明名取 `input["command"]` 而错配入参里没有该键），正文却是改道后工具的输出；且同一块在流式与回放两个时刻显示两个名字——流式事件携带改道后身份（`● Search(pattern: "…")`），回放则按 `tool_call_id` 回查 AI 消息的声明名，v0.6.265 把改道前移到阶段零治好了事件与审批，漏了历史回放这条展示路径。根因是运行时的真实工具名没有落到任何持久化字段：改道有意只替换运行时 `ToolCall`（事件、审批、熔断归因读它），写入历史的 AI 消息保留模型原始声明（喂 LLM 的历史口径不变），而 `BaseMessage::Tool` 不存工具名，展示层只能回查声明名。现 `BaseMessage::Tool` 新增 `tool_name` 字段（serde `default` + `skip_if_none`，旧记录反序列化为 `None` 自动回退原行为）记录**实际产生该结果**的工具名，`build_tool_msg_with_hints` 构造结果消息时填入 `ToolResult.tool_name`（阶段零改道后即执行名）；展示层（`message_view`）取名优先用该字段、缺省回退声明名回查，参数摘要仍取 AI 消息声明入参——错配场景里它恰是目标工具的参数（正是「恰好一个候选」改道判定的成立条件），故头部括号正常出参。LLM 历史口径不变：请求序列化手工构造 provider 形状、不携带该字段。改动文件：`cc-agent/src/messages/message.rs`、`cc-agent/src/agent/executor/tool_dispatch.rs`（`build_tool_msg_with_hints` 拆出 `build_tool_msg_body` 并填名）、`cc-tui-core/src/message_view/mod.rs`、`cc-agent/src/llm/anthropic/invoke.rs`（match 补 `..`）、各测试字面量构造点补 `tool_name: None`、`message_test.rs`（serde 兼容 1 例）、`tool_dispatch_test.rs`（集成 1 例：改道后 Tool 消息记录 `Grep` 且 AI 消息保留 `WrongTool`）、`message_view_test.rs`（展示优先级 2 例）、`docs/2026-11-11-tool-mismatch-reroute-display-hybrid.md`。验证：`cargo test -p cc-agent --lib` 定向 17 项通过；CI 三平台 build + test + clippy 全绿（含 cc-tui-core 新增展示测试）。特性/影响：流式、回放、resume 的工具块展示同源一致，不再出现同一块前后翻转；旧会话记录自动回退，历史已产生的 2 例杂交记录（927 会话扫描口径）不回修。

- **Grep files 模式输出的 Windows 路径不再残留反斜杠与 `.\` 前缀（#1029）**：`files_with_matches`（默认模式，`grep_args.rs` 的 `unwrap_or("files_with_matches")`）/ `files_without_matches` 输出整行是文件路径、无行号冒号，`convert_rg_line` 的路径定位（`find_path_end`「跳过盘符找第一个 `:`」）落空返回 0 后整行原样返回，`\`→`/`、剥 `./` 前缀、strip cwd 三步归一化全部跳过（会话库该形态 1182 条输出中 1171 条路径带反斜杠、177 条带 `.\` 前缀，另有混合分隔符形态）；而 `content` 模式（带 `行号:` 冒号走完整归一化）与 Glob（`relativize_path`）一直是正斜杠相对路径，同一工具两种口径。现新增 `normalize_display_path`（strip cwd → 反斜杠转正斜杠 → 剥 `./` 前缀）并抽为 `convert_rg_line` 路径段与 files 模式共用的单点归一化；新增 `convert_rg_line_for_mode` 按 `output_mode` 分流——files 模式（`-l`/`-L`）**整行就是路径**，直接归一化（在语义明确处处理，不做「这行像不像路径」的启发式猜测：content 行正文可能含 `.\` 字面量，`find_path_end == 0` 本身意味着不可识别为路径结构），content/count 行仍按 `path:line:content` 结构处理，正文反斜杠字面量不受影响。`count`（`path:count`）带冒号本就走完整归一化，随测试钉住口径。改动文件：`cc-tools/src/tools/filesystem/rg_engine.rs`、`cc-tools/src/tools/filesystem/rg_engine_test.rs`（新增 7 例：`.\` 前缀剥离、混合分隔符、cwd 前缀剥离、files 模式分流、content 正文守护、无冒号行不猜测改写、count 口径）、`docs/2026-11-11-grep-files-only-path-not-normalized.md`。验证：`cargo test -p cc-tools --lib` 274 项全部通过（含既有 `convert_rg_line` 回归）；CI 三平台全绿。特性/影响：files 模式输出与 content 模式、Glob 口径一致（正斜杠相对路径）；content/count 行为零变化，纯 Rust 回退引擎本就不经此路径；历史会话记录里的旧输出不回修。

---

## v0.6.272 — 2026-11-11

### Fixes

- **自动改道按候选工具重解原始方言入参，修复写错工具名时的自愈失效（#1018）**：模型把工具名写错、但参数按其**本内核方言**填对时（dsh 内核下搜索内容却声明 `glob`，参数用 `grep` 方言 `include`），已有的自动改道（`try_auto_rescue`）无法自愈，只报 `Invalid arguments for tool glob` 并要求额外一轮 LLM 往返。原因是入站归一化（`normalize_reasoning`）按**模型声明的工具名**查 `ParamSpec`：名字错成 `glob` 就套用 Glob 的 `RENAME_NONE`，grep 的 `include` 原样残留，而 canonical `Grep` 不认 `include`，于是改道的「恰好一个候选通过」判定 0 命中、静默回退参数错误——改名规则与「工具名是否正确」形成循环依赖。现改道判定改用模型**原始方言入参**（`normalize_reasoning` 已留存于 `raw_tool_calls`），并按**候选工具自身**的 `ParamSpec` 重新归一化后再跑严格 schema 校验，使「能否改道」不再依赖模型是否写对工具名。严格只放宽内核方言层：`path → file_path` 这类参数别名仍按**声明的工具名**施加、不按候选施加，避免凭空扩大改道面；候选集 `Grep` / `Glob` / `Read`（+ 只读 `Bash`）、「恰好一个命中」歧义判定与只读安全边界均不变。改动文件：`cc-agent/src/agent/executor/tool_dispatch.rs`（`try_auto_rescue` 增 `kernel` / `raw_input`、`rescue_mismatched_call` 增 `raw_input`、`collect_tool_results` 增 `raw_calls` 并按 `tool_call_id` 配对、`dispatch_tools` 传 `reasoning.raw_tool_calls`）、`cc-agent/src/agent/executor/tool_dispatch_test.rs`（新增 2 例：`test_auto_rescue_uses_raw_dialect_input_under_wrong_tool_name`、`test_auto_rescue_does_not_apply_param_alias_by_candidate`，另有 21 处既有调用点补参）。验证：`cc-agent --lib` 692 passed；`clippy --all-targets -D warnings` 无告警；两项负向验证（去掉按候选重解 → 断言 `left: "Glob"` 失败；改为按候选施加别名 → 该调用被静默改道到 `Read`）确认回归保护有效。特性/影响：cc / dsh / pi 三内核的真实工具端到端实测均改道成功（`is_error=false`）；工具调用身份（`tool_name` / `tool_call_id`）与对外事件行为不变。与已关闭的 #988（白名单覆盖不足）机制不同，可独立复现。

### Tests

- **钉住 kernel 测试的 `agent_kernel`，去除对宿主全局配置的依赖（#1020）**：`cc-acp` 的两条 kernel 用例（`test_kernel_switch_persists_recovers_and_forks_without_changing_other_sessions`、`test_failed_kernel_switch_keeps_live_session_and_configuration`）在本机开发环境必挂——`make_minimal_cfg` 未固定 `agent_kernel`，而 `session/new` 的 kernel 解析链会先读宿主全局 `~/.cc-code/settings.json`（`store::load_for_session` → `config_path()`），只有工作区配置才 `merge_overrides` 覆盖它；报错只有 `left: Some("dsh")` / `right: Some("cc")`，看不出根因是「本机全局配了内核」。CI 之所以通过，仅因 runner 不存在该文件（`load_from` 缺失时返回 `PeriConfig::default()` → `agent_kernel = None` → 回退 `cc`）。现 fixture 自包含：`make_minimal_cfg` 在临时 cwd 写入工作区 `.cc-code/settings.json` 钉住 `agent_kernel = "cc"`（新增 `write_workspace_kernel` 辅助，只写该字段，其余留空按 `merge_overrides` 语义不覆盖）。验证：宿主设为 `dsh` / `pi` / 未知值时该 2 例均通过（此前 `dsh` 下必挂）；未削弱断言——把 fixture 钉的值改成 `pi`（与断言不符）时用例仍 FAIL。无生产代码改动，仅测试 fixture。

---

## v0.6.271 — 2026-11-11

### Fixes

- **聚合组折叠态为失败的 Grep / Glob 补上工具头（#1014）**：v0.6.269 让失败的 Bash 在聚合组折叠态显示命令头（`● Bash(<command>)`），但只覆盖了 Bash。Grep / Glob 失败时折叠态仍只渲染一段截断错误摘要（如 `⎿ Error: regex parse error: Loaded \{\} hooks from|...`），用户看不出是哪个 pattern 挂的；两者显示名同为 `Search`，只有 pattern 才能指出具体是哪次搜索失败。现把折叠态工具头的渲染条件由 `tool_name == "Bash"` 放宽为 `matches!(tool_name, "Bash" | "Grep" | "Glob")`——`push_group_entry_header` 的非 Bash 分支已输出 `● Search(<args>)`，函数本身零改动。`cc-tui/src/ui/render_layout/estimator.rs` 的折叠态高度估算同步计入 Grep / Glob 失败时的工具头与截断摘要（口径与 Bash 一致：`1 + ERROR_SUMMARY_MAX_LINES + 1`），否则渲染多出的行不被计入，会重新引入 v0.6.269 刚修掉的首帧高度偏小导致滚动定位漂移。改动文件：`cc-tui/src/ui/message_render/mod.rs`、`cc-tui/src/ui/render_layout/estimator.rs`、`cc-tui/src/ui/message_render/bash_file_inspect_test.rs`（新增 `test_grep_failed_group_collapsed_keeps_tool_header_and_truncated_summary`，断言折叠态同时输出 `● Search(<pattern>)` 与截断后的错误摘要）。验证：CI 三平台（macos / ubuntu / windows）build + test + clippy 全绿，`cc-tui --lib` 1598 passed。特性/影响：仅影响普通模式（未按 `Ctrl+O`）下工具聚合组内失败的 Grep / Glob 调用，报错正文仍是截断摘要；详细模式行为不变。**未改动的同类场景**：`Read` / `WebFetch` / `WebSearch` 失败时折叠态仍无工具头（`Read` 在估算侧为 `count += 3` 提前返回，需动该结构）。
- **默认日志过滤降级 `cc_middlewares::hooks` 到 warn（#1016）**：hooks loader 在 Windows 关窗 SessionEnd 快照路径（`main.rs` 每 500ms 重刷一次 App 状态）会被反复调用，每次调用都对全局 `settings.json`、项目 `settings.json` 与 `settings.local.json` 三个文件做读盘 + serde 解析，且每成功加载一次就打一行 info 日志。实测用户日志 2,880,892 行中 2,874,833 行为 hook loader 输出（占 99.79%），单文件膨胀到 402 MB，稳态速率 12 条/秒，完全淹没有效日志。现沿用文件内既有的按模块降级写法，在 `cc-agent/src/telemetry/subscriber.rs` 的默认 `EnvFilter` 增加 `cc_middlewares::hooks=warn`。特性/影响：默认配置下不再输出 hook loader 的加载成功日志；warning / error 级别的 hook 日志（解析失败、未信任项目提示）不受影响；用户显式设置 `RUST_LOG` 时仍可调回 info。

---

## v0.6.270 — 2026-11-10

### Features

- **MCP 工具头按 server/tool 展示并列出参数（#1011）**：MCP 工具在消息区的展示形态此前不佳：工具名由 `to_pascal` 拼成 `McpTavilyTavilySearch`（server 名重复两遍、无分隔符），参数摘要走兜底逻辑只取「第一个字符串字段」——因 serde_json 的 Map 按字母序迭代，命中的是 `country` 之类的字段而非 `query`，且丢掉 key 名，用户看不出实际传了哪些参数；状态栏统计同样显示 `McpTavilyTavilySearch`。现新增 `parse_mcp_tool_name` 拆 `mcp__{server}__{tool}`——第一段为 server、其余整体为 tool（tool 名本身可能含 `__`）；`format_tool_name` 输出 `server - tool (MCP)`、`format_tool_name_for_stats` 取 tool 段短名、`format_tool_args` 走新增的 `mcp_args_summary` 逐顶层 key 输出 `key: value`（值按 JSON 序列化，按 `TOOL_ARGS_MAX_CHARS` 兜底截断，与其余分支口径一致）。改动文件：`cc-tui-core/src/tool_display.rs`、`cc-tui-core/src/tool_display_test.rs`（新增 7 个单测：名称解析、三个函数、嵌套值、空入参、字符上限、控制序列转义）、`cc-tui/src/ui/message_render/message_render_test.rs`（新增 3 个端到端渲染测试：完整形态、窄宽度截断、详细模式完整参数）、`docs/2026-11-10-mcp-tool-render-audit.md`。验证：`cargo test -p cc-tui-core --lib` 251 passed；`cargo test -p cc-tui --lib` MCP 相关 4 项通过。特性/影响：属展示层改动，不涉及工具执行、权限判定与消息内容；消息区工具头由 `McpTavilyTavilySearch(China)` 变为 `tavily - tavily_search (MCP)(country: "China", max_results: 8, ...)`，状态栏统计由 `McpTavilyTavilySearch` 变为 `tavily_search`（短名），非 MCP 工具行为不变。未做真机验证（未启动 TUI、未连真实 MCP server）。

### Fixes

- **对齐 dsh/pi 工具参数并明确执行语义（#1008）**：dsh/pi 内核缺少上游方言参数映射，模型调用被严格校验拒绝；单位和行号基准说明不完整。本次在内核边界修复映射并补充可执行的 find 限额。其一，`cc-agent/src/kernel/spec/{dsh,pi}.rs` 对齐 skill、bash、questions 与 grep 参数，修正 dsh 来源标注；`cc-agent/src/kernel/prompts/{dsh,pi}.md` 明确毫秒超时、0-based offset、搜索上限及 workdir/id 能力限制。其二，新增 `cc-agent/src/kernel/find.rs` 接入仅 pi 生效的 `find.limit` 适配，保留底层警告并覆盖两种工具注册路径（`cc-agent/src/agent/executor/mod.rs`）。改动文件另含 `cc-agent/src/kernel/{mod.rs,find_test.rs}`、`cc-acp/src/kernel_tool_params_test.rs`（验证真实 schema、搜索与交互参数、执行器限额及 cc 字节等价）、`cc-acp/src/lib.rs`（注册回归测试）。验证：内核测试 37 项及跨 crate 回归 6 项通过。特性/影响：仅改变 dsh/pi 方言层，保留 peri 的超时、offset 与搜索执行语义，不修改共享工具实现。

### Docs

- **注释规范化，去除外部源码路径与品牌缩写引用（#1007）**：清理源码注释中指向仓库外具体实现的路径与品牌缩写引用，注释只描述本仓库内的实际行为。

---

## v0.6.269 — 2026-11-10

### Fixes

- **聚合组折叠态补上失败 Bash 的命令头（#1005）**：普通模式下，同一轮聚合的工具组里失败的 Bash 调用只渲染一段截断错误摘要，没有命令本身，用户无从判断是哪条命令失败，只能切到详细模式才看得到。现抽出 `push_group_entry_header` 与 `render_group_bash_body` 两个组内渲染函数，详细模式与折叠态共用同一份命令头与正文口径；聚合组折叠态下失败的 Bash 先渲染 `● Bash(<command>)` 命令头，再接原有的截断错误摘要（前 3 行 + `… +N lines (ctrl+o to expand)`），成功的调用仍按原样折叠隐藏；`cc-tui/src/ui/render_layout/estimator.rs` 的聚合组折叠态行数计入失败调用的命令头与摘要行，避免首帧高度偏小导致滚动定位漂移。改动文件：`cc-tui/src/ui/message_render/mod.rs`、`cc-tui/src/ui/render_layout/estimator.rs`、`cc-tui/src/ui/message_render/bash_file_inspect_test.rs`（更新折叠态快照，新增失败命令头与截断摘要断言）。特性/影响：仅影响普通模式（未按 `Ctrl+O`）下工具聚合组内失败的 Bash 调用；报错正文仍是截断摘要，不会满屏都是错误；详细模式行为不变。

---

## v0.6.268 — 2026-11-10

### Fixes

- **RTK 重写的 `exit 3` 被当作失败丢弃，git 类命令的 RTK 压缩未生效（#999, #1000）**：Bash 工具在执行前调 `rtk rewrite "<cmd>"` 重写命令以获取 RTK 的输出压缩能力，但判断重写是否成功时只接受 `exit code 0`。RTK 文档化了四个退出码——`0`（重写且 allow 规则覆盖命令链每个命令）、`1`（无重写）、`2`（deny 命中）、`3`（**打印了重写命令**，但命中 ask 规则或 allow 未全覆盖，含「根本没有配置任何规则」）。`0` 与 `3` 都打印了重写命令、都须采纳，区别只在「是否可由 hook 自动放行」——而调用点处于**审批之后**的执行阶段，审批已由 HITL 门控独立完成。由于 `exit 3` 覆盖「未配置任何规则」的默认情形，此前常见的 git 类命令（`git status` / `log` / `diff` 等）的重写被整体丢弃。现新增 `rtk_rewrite_succeeded()` 认可 `0`/`3`、拒绝 `1`/`2` 与其余非文档化码。实测对照（RTK 1.2.0）：`git status` / `git log` / `git diff` / `cargo test` 均为 `exit 3`，修复前全部丢弃、修复后全部采纳。**不改变审批语义**：HITL 门控仍用纯字符串预测 `predict_rtk_rewrite`（零子进程，见 #288 约束），不因本改动获得任何自动放行能力。改动文件：`cc-tools/src/process/{mod.rs,process_test.rs}`、`cc-tools/src/tools/output_filter.rs`（版本基准注释补 `v1.2.0`，实测该版本 `rtk git status` 仍输出 U+2014 em dash）。验证：`cargo test -p cc-tools --lib` 267 passed；`cargo clippy -p cc-tools --all-targets -- -D warnings` 无告警。

### Refactor

- **抽出 `cc-compress` 叶子 crate 承载 CLI 输出压缩（#1001, #1002）**：CLI 输出压缩过滤器此前内嵌在 `cc-tools/src/tools/output_filter.rs`，仅含 3 个过滤器，而规则量将按命令持续扩充；同时 `cc-middlewares` 的 hooks 侧需要 `strip_ansi`，得绕道 `cc-tools` 取。现抽出独立叶子 crate（与 `cc-widgets` 同级：零 workspace 内部依赖，纯函数库，不 spawn 进程 / 不读环境 / 不碰文件系统）。本次迁入三个通用设施：`ansi`（`strip_ansi`：ANSI 剥离 + `\r` 覆盖规范化）、`guard`（`estimate_tokens` 按 `bytes/4` 估算 + `never_worse` 守卫：过滤结果更费 token 时回退原文，避免小输出场景追加标记行后反向膨胀）、`dedup`（`dedup_adjacent_lines`：相邻 ≥3 相同行折叠为 `[xN]`，空行豁免、不跨距离）。`cc-tools/src/tools/output_filter.rs` 删除本地 `strip_ansi` 实现（约 30 行）改为转出新 crate、`filter_command_output` 出口接上 `never_worse` 守卫。**本次未新增按命令的过滤器**；`git log` / `diff` / `show` 的压缩需改写 argv 额外拉取（上游会注入 `--pretty=format:` 并多取一条判截断），与 HITL 的「门控评估 == 审批展示 == 实际执行」不变量冲突，需单独设计。改动文件：`cc-compress/`（新建）、`cc-tools/src/tools/output_filter.rs`、`cc-tools/Cargo.toml`、`Cargo.toml`。另补充上游压缩规则提炼文档（`docs/2026-11-10-cli-output-compression-rules.md`、`docs/designs/2026-11-10-git-output-filter-rules.md`，上游引擎为 BUSL-1.1，仅记录行为判据与自造示例、未复制代码）。验证：`cargo test -p cc-compress --lib` 12 passed；`cargo test -p cc-tools --lib` 266 passed；`cargo test -p cc-middlewares --lib` 1114 passed；`cargo clippy -p cc-compress -p cc-tools --all-targets -- -D warnings` 无告警。

---

## v0.6.267 — 2026-11-10

### Features

- **后台运行状态行前加旋转图标（#996, #997）**：Bash 工具移入后台后，工具行下方的状态文案 `Running in the background (↓ to manage)` 是纯文字，与上方带图标的工具行相比不够醒目。现于文案前加一个旋转语义图标 🔄（U+1F504）。该文案常量被两处渲染点共用（后台任务卡片、Bash 工具行），改常量即两处一致生效。🔄 为 East Asian Width 双宽字符，与既有截断函数（`unicode-width`）口径一致，静态渲染下宽度稳定，不会引发后续文本抖动。改动文件：`cc-tui/src/ui/message_render/{mod.rs,message_render_test.rs}`。验证：`cargo test -p cc-tui --lib message_render` 240 passed。属纯展示文案改动，不改状态机、任务句柄或快捷键行为。

---

## v0.6.266 — 2026-11-10

### Fixes

- **SSH + X11 转发环境下复制到剪贴板失效（#992）**：SSH 会话一律跳过 native clipboard、直接走 OSC 52 转义。但在 X11 转发（`DISPLAY` / `WAYLAND_DISPLAY` 指向用户本机）场景下，`arboard` 写的正是用户剪贴板，且终端不支持 OSC 52 时它是唯一可用通路，结果拖选有选区高亮和「已复制 N 字符」提示，而剪贴板内容为空。现于 `cc-terminal` 的 `CopyEnvironment` 增加 `forwarded_display` 判定，SSH 且显示已转发时先试 `arboard`、失败回落 tmux / OSC 52，错误信息聚合两条链路；`cc-tui` 侧复制失败不再设置「已复制」提示，改为落一条系统提示。改动文件：`cc-terminal/src/clipboard/{copy.rs,mod.rs}`、`cc-tui/src/event/mouse.rs`、`cc-tui-core/locales/{en,zh-CN}/main.ftl`（新增 `statusbar-copy-failed`）。特性/影响：仅影响 SSH + 显示转发环境下的复制路径，普通本地会话行为不变。

### Refactor

- **工具描述补反锚定并对齐 schema，精简工具策略段（#993, #994）**：工具提示词统一遵循「schema 是唯一真相」原则——参数细节只写在工具 schema，描述里不重复；防错锚定就近写在工具描述内部，而非系统提示词的通用条款。其一，`Glob` 描述此前没有 NEVER 反锚定句（`Grep` / `Write` 均有），是「把 Bash 参数 `{command, description}` 发给只读工具」这类错配的防护缺口，现补上 `NEVER use Glob to execute shell commands or scripts — that is Bash. \`command\` is not a valid parameter here.`，句式与既有 `Write` 描述对齐；同时修正 `cc-tools/src/tools/filesystem/glob.rs` 中 `.hidden(true)` 的注释——`ignore` crate 语义为「忽略隐藏路径」，原注释「搜索隐藏文件」与行为相反。其二，`Glob` 与 `Grep` 描述删除与自身 schema 逐字重复的内容（`pattern` / `path` 的必填与默认值、`output_mode` 全枚举、`-C` / `-A` / `-B` 语义、`head_limit` / `offset`、`Relativizes paths...` 等），对应字段的 schema 描述完好保留；两者描述分别由 151 / 248 词精简至 78 / 138 词，并保留本仓库特有且 schema 未覆盖的真实行为（Grep 超长行 500 字节不输出、Glob 最多 1000 条与 `.gitignore` / `.ignore` 遵守及隐藏目录排除）。其三，`cc-agent/src/kernel/prompts/cc.md` 工具策略段删除与工具 schema 重复的三条签名条款（`Read` / `Write` / `Edit` 用 `file_path`、`Glob` / `Grep` 需 `pattern`、`Bash` 需 `command`），把 Bash 切换点提示并入「优先用专用工具」一句，并删掉与 Grep 描述重复的错配条款，该段由 373 词压至 198 词。改动文件：`cc-agent/src/kernel/prompts/cc.md`、`cc-tools/src/tools/filesystem/{glob.rs,grep.rs,glob_test.rs,grep_test.rs}`。验证：`cargo test -p cc-tools --lib` 266 passed；`cargo test -p cc-agent --lib` 687 passed；`cargo test -p cc-acp --lib` 256 passed；`cargo clippy -p cc-tools --all-targets -- -D warnings` 无告警。属纯提示词与描述文案改动，不改任何工具行为、参数或返回值；系统提示词改动位于缓存边界之前的静态段，升级后新会话前缀缓存失效一次，会话内 `frozen_system_prompt` 不变。

---

## v0.6.265 — 2026-11-10

### Features

- **工具错配自动改道支持只读 Bash，并把改道时机前移到事件之前（#988, #989）**：模型把 Bash 参数（`{command, description}`）发给只读工具是高频繁错配，此前只能报 schema 错误并提示 `💡 Did you mean to use 'Bash'?`，需额外一轮 LLM 往返纠正。现把这类错配纳入自动改道，并修正了改道时机过晚导致的展示与审批不一致。其一，只读判定 `is_readonly_shell_command` 原只存在于 `cc-tui-core`（供展示分类），而改道逻辑在 `cc-agent`，`cc-tui-core` 依赖 `cc-agent` 使反向调用不成立，故将判定与三个私有辅助（`split_shell_segments` / `has_file_redirect` / `mask_quoted`）整体迁入 `cc-agent/src/shell/readonly.rs`，`cc-tui-core` 改为 re-export 转出，调用点与展示行为零变化。其二，原实现把改道放在执行前的阶段二，而 `ToolPending` / `ToolStart` / `ToolEnd` 事件与 HITL 审批都在其之前发出，导致界面显示「Grep」名 + Bash 参数、颜色按 Grep 取绿、Bash 的文件查看折叠 `file_inspect` 恒为 false，且 `requires_approval` 看到原名 Grep 而静默跳过审批、`ToolResult.tool_name` 归因错位；现在 `collect_tool_results` 入口新增阶段零 `rescue_mismatched_call`，命中时直接替换 `ToolCall` 的 name/input，使下游事件、审批、归因一次对齐。安全边界：Bash 是唯一例外，仅当 schema 严格匹配且命令经只读判定通过时构成候选，仍沿用「恰好一个候选命中」的唯一性语义（`bash_eligible` 为假时路径与原来逐字节等价）；判定属启发式而非沙箱，故不给改道额外免除审批，改道后的 Bash 照常走 HITL。改动文件：`cc-agent/src/shell/{readonly.rs,readonly_test.rs,mod.rs}`、`cc-agent/src/agent/executor/tool_dispatch.rs`、`cc-tui-core/src/message_view/tools.rs`。验证：`cargo test -p cc-agent --lib` 687 passed；`cargo test -p cc-tui-core --lib` 230 passed；`cargo clippy -p cc-agent --all-targets -- -D warnings` 无告警；新增 5 条测试覆盖只读命令改道成功、写盘命令拒绝、非白名单命令拒绝、事件携带改道后名字、审批阶段收到改道后名字；既有断言 `test_auto_rescue_grep_with_unique_grep_params` 由「外层保留模型声明的工具名」改判为实际执行的工具名，属有意的行为变更。

### Fixes

- **修正 Grep/Glob 的 `pattern` 语义歧义并补零匹配兜底（#986, #987）**：向 `Grep` 传入文件路径或 glob 形态的 `pattern`（如 `src/*.rs`）时，该字符串对 Grep 的 schema 完全合法，会被当作正则执行——`.` 通配、`*` 作量词，于是合法地匹配不到任何文件内容，工具静默返回 `No files found`。既有的错配诊断、自动改道、失败熔断全部挂在参数校验失败路径上，这条路径无任何守卫触发，调用方容易把零匹配误判为「该路径下确实没有这些文件」。现从两个层面收敛：其一，源头加特征，把「本字段搜内容 / 本字段匹配文件名」写进 `pattern` 的参数级描述（原先只有工具级描述写了，而模型构造参数时盯着的是参数说明），并给出 `"src/*.rs"` 这类就地反例，两侧对称写以避免单向提示造成工具间震荡；其二，出口兜底，零匹配且 `pattern` 含 glob 元字符时，复用 Glob 的 `collect_files` 反查命中数，命中则追加统一格式的 `💡 Did you mean to use 'Glob'?` 提示。三重收窄避免对真阴性误报——仅零匹配介入、仅含 `*`/`?`/`[` 才试探、当 glob 也零命中即原样返回，故纯字面路径（如 `cc-tools/src/lib.rs`）与正常搜索输出逐字节不变。改动文件：`cc-tools/src/tools/filesystem/{grep.rs,glob.rs,grep_args.rs}`。验证：`cargo test -p cc-tools --lib` 266 passed（含 3 条新增：glob 形态提示、纯字面路径精确等于 `No matches found` 的防噪音回归、正常命中不受影响）；`cargo clippy -p cc-tools --all-targets -- -D warnings` 无告警。

---

## v0.6.264 — 2026-11-10

### Fixes

- **状态栏快捷键提示去除重复冒号并修正 `Alt+P` 文案（#984）**：状态栏第二行快捷键提示此前渲染为 `Ctrl+O ::详情`、`Ctrl+O ::退出详细`，键名与说明之间出现两个冒号——locale 的 `key-*` 文案自带前导 `:`（供 `setup_wizard` 等直接拼接 desc 的渲染点共用），`format_hints` 又补了一个冒号，两处叠加所致；同时键名段带尾随空格，使冒号与键名之间还多出一个空格。现将冒号收口到 `format_hints` 一处：先 `trim_start_matches(':')` 剥掉 locale 文案的前导冒号再补一个，并去掉键名段尾随空格让冒号紧贴键名（空 desc 段如 `● Verbose` 保留尾随空格以维持段间距一致）；不改 locale 的 `key-*` 值，避免波及共用的面板文案。修复后默认模式为 `Ctrl+O:详情  Ctrl+P:内核  Alt+P:模型`，详细模式为 `● Verbose  Ctrl+O:退出详细`，OAuth / Questions / Rewind / 退出确认及各面板 `status_bar_hints()` 同步生效。顺带修正 `Alt+P` 说明文案：该键实际打开命令面板（Provider / Model / Effort 选择），原文案「设置」比实际范围窄，`key-status-settings` 中英文分别改为 `:模型` / `:model`，`TUI-STYLE.md` 同步。验证：`cargo test -p cc-tui --lib ui::main_ui::status_bar::tests` 22 passed（含新增 `test_format_hints_attaches_colon_to_key_without_extra_space`、`test_format_hints_keeps_bare_desc_and_skips_empty` 锁定排版）；`cargo test -p cc-tui --lib main_ui` 204 passed；`cargo check -p cc-tui --all-targets` 通过。

## v0.6.263 — 2026-11-10

### Features

- **`Ctrl+P` 切换内核面板，`Alt+P` 打开命令面板（#981, #982）**：此前 `Ctrl+P` 与 `Alt+P` 两个快捷键都绑定到命令面板，内核（Agent Kernel）切换只能手动输入 `/kernel`，没有独立快捷键入口。现将重叠绑定拆开：`Ctrl+P` 弹出内核选择面板（cc / dsh / pi），复用 `/kernel` 无参入口逻辑（新增 `App::open_kernel_panel()` 封装，`/kernel` 命令改为调用它，消除重复代码）；`Alt+P` 保持打开命令面板（Provider / Model / Effort 选择），行为不变。两面板同属 `MutexGroup::Settings` 互斥组，按键切换时自动关闭另一面板。文案同步：状态栏第二行提示改为 `Ctrl+O ::详情 │ Ctrl+P ::内核 │ Alt+P ::设置`（新增 `key-status-kernel` 本地化键），tips `tip-2` 改为「Ctrl+P 切换 Agent 内核，Alt+P 打开命令面板」、`tip-18` 改为「Ctrl+P 或 /kernel 切换 Agent 内核」，`/help` 快捷键列表新增内核选择项（`help-shortcuts` 增加 `$kernel` 占位符），`command_palette_label()` 返回值由 `"Ctrl+P / Alt+P"` 改为 `"Alt+P"` 并新增 `kernel_panel_label()`，`TUI-STYLE.md` 状态栏默认行说明同步。验证：`cargo test -p cc-tui --lib keyboard::` 55 passed（含新增 3 个测试：`test_shortcuts_ctrl_p_toggles_kernel_panel`、`test_shortcuts_alt_p_toggles_command_palette`、`test_shortcuts_ctrl_p_replaces_open_command_palette` 覆盖两面板互斥替换）；CI 三平台（macos / ubuntu / windows）build 全绿。

## v0.6.262 — 2026-11-10

### Features

- **工具调用参数错配自动改道到唯一只读工具（#980）**：LLM 调错工具但参数 100% 符合某个只读工具时，此前只能静默失败并把结构化参数错误回灌给模型，需额外一轮 LLM 往返纠正。现新增 `AUTO_RESCUE_WHITELIST` 与 `try_auto_rescue()`：在 schema 校验失败分支先尝试改道，判定口径为对白名单 `Grep`/`Glob`/`Read` 逐个跑严格 schema 校验，**恰好一个通过**才改道——0 个命中（空参数 / 多余键）或 ≥2 个命中（如 `{pattern, path}` 同时符合 `Grep` 与 `Glob`）均回退原参数错误路径。方向单向安全：只降级到只读工具，反向场景（调 `Grep` 传 Bash 参数）绝不执行，`command` 类参数永不被改道。改道只在参数 100% 命中唯一只读工具时发生，工具调用身份（`tool_name` / `tool_call_id`）对外保持 LLM 声明不变，仅 `tracing::warn` 记录 from→to（TUI 无感、不触发熔断计数）。改动文件：`cc-agent/src/agent/executor/tool_dispatch.rs`、`cc-agent/src/agent/executor/tool_dispatch_test.rs`（新增 10 个测试：三只读工具正向改道、`{pattern,path}` 歧义不改道、Glob 唯一命中（子 agent 白名单场景）、command→Bash 绝不改道、空参数/多余键不改道、连续改道不触发熔断、大写工具名大小写无关解析与改道、参数名大小写敏感不自愈）。特性/影响：cc/dsh/pi 三内核均生效（入站 `normalize_reasoning` 已统一参数名），子 agent 与 fork 走同一分发路径同样生效；参数名大小写不匹配（如 `-N` ≠ `-n`）不自愈，仍走报错提示由模型重试。本版为自动改道的第一阶段（只读工具之间），第二阶段（放宽到只读 Bash 并把改道前移到事件之前）见 v0.6.265。

### Fixes

- **状态栏快捷键提示键名字母大写（#978）**：v0.6.261 只把状态栏默认提示的 `ctrl` 改成 `Ctrl`，键名字母 `o` / `p` 仍为小写，显示为 `Ctrl+o` / `Ctrl+p`，与文档 `Ctrl+O` / `Ctrl+P` 仍不一致。现将默认提示两处的键名字母一并大写，`format_hints` 与其余提示（OAuth 弹窗 `ctrl+o`、detail 模式 `Ctrl+o`）保持原样。改动文件：`cc-tui/src/ui/main_ui/status_bar.rs`。特性/影响：仅状态栏默认快捷键提示文案，无功能行为变化。

- **状态栏详细模式快捷键提示键名字母大写（#979）**：默认分支两处提示已在 #978 修复；detail 模式（按 `Ctrl+O` 后的 `● Verbose` 行）的 `Ctrl+o` → `key-exit-detail` 键名字母同步大写，保持全站一致，`format_hints`、OAuth 弹窗 `ctrl+o` 保持原样。改动文件：`cc-tui/src/ui/main_ui/status_bar.rs`。特性/影响：仅 detail 模式状态栏提示文案，无功能行为变化。

---

## v0.6.261 — 2026-11-09

### Fixes

- **状态栏快捷键提示首字母大写（#975）**：状态栏第二行默认与详细模式的快捷键提示原为小写 `ctrl+o` / `ctrl+p`，与文档（TUI-STYLE.md `Ctrl+O`/`Ctrl+P`）及其余快捷键表述大小写不一致，现统一改为 `Ctrl+o` / `Ctrl+p` 首字母大写形式。仅文案大小写变化，无行为改动。

## v0.6.260 — 2026-11-09

### Features

- **思考行数字加粗与 diff 上下文行号提亮（#971, #970）**：对齐参考实现视觉强调。推理思考摘要行（`Thought for 11s, listed 1 directory`）的时长与动作计数数字此前与普通文字同字重、扫读抓不到重点，现将文本中连续数字拆分为独立 span 单独加粗——时长 `Ns` 整体加粗、字数仅数字加粗（单位词如 `chars` 保持常规）；ToolCallGroup 自带思考行、活跃 / 冻结状态同款处理，无亮度跳变；底部 `Brewed` 总结行与 unit 词不加粗。Edit/Write diff 视图的上下文行号由最暗灰阶 `theme.dim()`（#505050）提亮为 `theme.muted()`（#999999，与 tip 提示同色阶），仅影响 diff 上下文行，+/- 行 decoration 色不动。验证：`cargo check -p cc-tui --lib`；`cargo test -p cc-tui --lib message_render`（240 passed）；`cargo test -p cc-widgets --features markdown-highlight diff`（63 passed）；改动文件 `rustfmt --check` 无差异。

### Fixes

- **工具描述加反向锚定压制工具名参数错配（#972, #973）**：Write/Edit 写文件与 Bash 跑命令高频交替时，模型会输出 Bash 的参数（`command` / `description`）却把工具名抽成 Write/Grep，触发 schema 校验报错，单会话可连续发生 3 次以上——rules 里的参数签名表（先选工具再按 schema 组参、Grep 不执行命令等）虽存在却失守，因为串台发生在「填参数」时刻，那时视野里只有工具描述与参数 schema。现锚定下沉到工具描述：`cc-tools/src/tools/filesystem/write.rs` 的 `WRITE_FILE_DESCRIPTION` Usage 首行加 NEVER 反向锚定「NEVER use Write to execute shell commands or scripts — that is Bash. `command` is not a valid parameter here.」（直接点名错配时填的参数名，锚定距离最近）；`grep.rs` 弱句「Use Bash for Git/CLI commands…」升级为「NEVER send shell commands to Grep — executing commands is Bash's job, not a valid Grep call.」；`cc-agent/src/kernel/prompts/cc.md` Tool usage policy 补一行邻接扳机提示（Write/Edit 后接 Bash 的切换点核对工具名与参数绑定）。设计取舍：不做 runtime 自动纠正，schema 校验维持 fail-fast，错配由模型自行纠正——自动改写是权限放大（写文件→执行命令）且掩盖模型输出质量问题。验证：`cargo test -p cc-tools` 263 + 5 passed（改动前基线）；`cargo test -p cc-agent -p cc-acp`（kernel / prompt 断言）本地 D 盘空间不足编译失败未能运行，待 CI 全量验证。

## v0.6.259 — 2026-11-09

### Fixes

- **修正 diff 行号前多余空格与提前折行（#970, #969）**：把 diff 加减号 marker 移到行号右侧行号前多加了一个空格，致行号、marker 与正文整体右移一列，并使长行提前一列折行；本修复恢复参考截图 ` 17 +### Docs` 布局——上下文与增删行前导空格由两格恢复为一格、gutter 宽度由 n+4 恢复为 n+3，续行 marker 前占位由 n+3 恢复为 n+2，保持与首行同列；修正原有布局断言，新增固定第 17 行列位置与折行边界测试（40 列宽下 35 字符正文完整显示、36 字符才折行）。同步审批预览删除标记转换处的布局注释。验证：回归测试修复前复现失败、修复后通过；`cargo test -p cc-widgets --features markdown-highlight --lib` 306 passed；两处 Rust 文件 `rustfmt --check` 与 `git diff --check` 通过；按本机资源约束仅完成组件验证，未跑 TUI / 全量构建。

## v0.6.258 — 2026-11-09

### Features

- **欢迎页显示当前内核并完善内核切换交互（#967）**：欢迎页按当前会话显示 Agent Kernel；`/kernel` 提供 cc / dsh / pi 选择列表面板（`kernel_panel.rs`），切换成功复用与模型切换一致的短暂通知（「内核已切换为」、同 toast 位置与 2.5 秒时长）。`welcome.rs`、`session_metadata.rs` 与 ACP 客户端同步当前会话内核，覆盖新建、历史恢复和切换回执；内核请求期间阻止重复操作与会话切换，保留草稿并延后队列、后台任务续接。继续支持原对话内切换内核，后端确认后更新当前状态。

## v0.6.257 — 2026-11-09

### Refactor

- **统一 cc 工具规则与 spec 装配（#966）**：cc 已有内核 spec，但工具定义直接绕过转换器、工具规则散落在共享提示目录，与 dsh/pi 的装配路径不一致。现 `kernel/prompts/cc.md` 原样迁入原 `05_using_tools.md` 并由 `spec/cc.rs` 声明引用；`kernel/mod.rs` 新增 `StaticToolPolicy` 来源及静态、追加消费接口，移除工具定义转换的 cc 早退；`prompt/mod.rs` 从 spec 读取静态工具策略，`builder.rs` 避免重复追加同一规则。cc 规则文本与静态段位置保持不变，dsh/pi 和 ByModel 保留原有追加行为，同一对话内切换内核、历史与冻结快照语义不变，子代理继续按实际工具集生成指引。

### Fixes

- **补齐 cc 内核身份与工具规则结构（#966）**：cc 工具规则迁入内核目录后仍保留原共享提示模板，缺少 dsh/pi 已有的内核身份声明和工具说明结构。现 `kernel/prompts/cc.md` 增加 cc 身份、准确工具及参数命名声明，按 `tools` / `rules` 分节列出核心工具与原有规则，保留调用正例与错误恢复行为；仅调整 cc 主会话提示，dsh/pi 原文及子代理装配保持现状，同一对话切换内核与静态缓存段位置不变。

## v0.6.256 — 2026-11-09

### Features

- **spinner 提示新增内核切换引导（#960, #961）**：中英文 `main.ftl` 新增 cc / dsh / pi 内核切换提示，`tips.rs` 注册新提示并提高其同等展示间隔下的优先级，帮助用户发现 `/kernel` 命令；现有按会话间隔选择与 10 个会话冷却规则保留不变。
- **diff 行加减号 marker 移到行号右侧（#964, #965）**：diff 展示的 `+` / `-` marker 此前渲染在行号左侧（`+ 25 内容`），按参考样式改为行号右侧（`  25 + 内容`）——两空格前缀 + 右对齐行号 + 空格 + marker，context 行的 marker 位同步右移，行号列保持对齐；gutter 宽度由 n+3 调整为 n+4，续行占位改为行号位填空格、marker 固定在同一列。影响所有 diff 渲染路径（工具结果详情、HITL 审批弹窗，删除行仍显示 U+2212 减号），新建文件预览不受影响，marker/行号仍共用 decoration 色分层，正文高亮与底色逻辑不变。

### Fixes

- **跨工具 Schema 失败第 2 次即注入提醒（#959, #962）**：跨工具轮换猜参数时，单工具窗口计数仅 1、聚合熔断需窗口内 3 次且涉及 ≥2 个工具，导致第 2 个不同工具首次 Schema 校验失败时全程无反馈。现 `SchemaFailureTracker` 维护历史累计失败工具列表与一次性跨工具首现提示状态，在 Schema 失败分支消费首现提示并随 ToolResult 正文下发（已触发熔断时不重复追加）；提示不新增 system 消息、不影响 prompt cache，全局仅发一次，聚合熔断阈值与强制止动行为不变。
- **前置工具参数声明并校验延迟工具入参（#963）**：工具参数混传时仅有事后提醒，`ExecuteExtraTool` 只校验外层参数，目标入参错误会退化为普通执行失败。现 `05_using_tools.md` 与 Bash/Grep/Glob 描述补充准确参数名及禁止混传字段；`tools/schema.rs` 抽取共享预校验器（内置工具保留严格规则、外部 schema 保留动态字段与可空语义）；`tool_dispatch.rs` 保留代理返回的目标工具名与 SchemaValidation 错误分类，`execute_tool.rs` 校验目标入参后再执行并按内核附条件式搜索、执行示例。固定声明位于工具描述与静态提示段、会话内稳定，正确调用无需额外搜索，错误调用在目标执行前返回字段级反馈。
- **按操作选择工具并明确错配恢复顺序（#963）**：原规则重复强调只读操作优先搜索工具，Git/CLI 查询与磁盘文件搜索的边界不明确。现 `05_using_tools.md` 明确命令查询与文件搜索边界、拆分参数名声明、增加四组调用示例及「先换工具、再修参数」的恢复顺序；Bash 描述明确 Git/CLI 与命令输出过滤用 Bash，Grep 明确只搜索文件内容并解释 `glob` 字段仅为本次过滤条件，Glob 明确按文件名匹配、仅接受 `pattern` / `path`。文本位于静态系统提示与工具描述、会话内稳定，仅影响 cc 出站链路，dsh/pi 继续使用自身提示与描述。

## v0.6.255 — 2026-11-09

### Features

- **command hook 支持 exec form args（#954, #955）**：Windows 上 `~/.claude/settings.json` 中的 hook 常被第三方桌面工具写成 `command` + `args` 的 exec form（参考实现 2.1.139+ 语义），而 `HookType::Command` 此前没有 `args` 字段，serde 会静默丢弃参数并把 `command` 整串交给 `cmd /C`——可执行路径含空格（如 `C:\Program Files\nodejs\node.exe`）时被切碎，此类 hook 全部以 exit 1 失败。现 `args` 非空时直接以 `command` 为可执行文件、`args` 为 argv 启动（不经过 shell），逐项做 `${CLAUDE_PLUGIN_ROOT}` / `${CLAUDE_PLUGIN_DATA}` / `$ARGUMENTS` 变量替换；`args` 为空的旧配置行为不变，exec form 下 `shell` 字段被忽略（与参考实现语义一致）。

### Fixes

- **状态栏无 LLM 响应时不再显示 Cache 占位（#956, #957）**：状态栏在「有对话消息但尚无 LLM 响应」时渲染 `Cache -` 灰色占位，既非数据也非状态，且与真实读数 `Cache 0%` 混在一起无法区分「还没有数据」与「命中为 0」。现 Cache 段仅在存在真实 LLM 响应（`last_usage` 存在）时渲染（含 ` · ` 分隔符），MEM 段不受影响；`Cache 0%` 作为真实读数继续保留（命中为 0 可诊断缓存失效）。

### Docs

- **README 赞助标题 emoji 后补空格**：中英两版（README.md / README_ZH.md）的 `## ❤️Sponsor` 统一改为 `## ❤️ Sponsor`，与 `### 🌐 Official Website` 等带 emoji 标题的空格风格对齐。

## v0.6.254 — 2026-11-08

### Fixes

- **面板关闭后视口回缩，页面继续紧贴内容（#951, #952）**：`Ctrl+P` 打开命令面板再取消后页面留白——欢迎卡片在顶部、输入框/状态栏浮在屏幕中部、下方大片空白。根因是 growing 视口的高度记忆 `allocated_rows` 只增不减，面板撑出的高度被永久记住，关闭后 `required_rows` 回落被 `max` 吞掉。现面板等开关型瞬时块只影响当帧高度、不进持久记忆，关闭立即回收；收缩释放行显式清理（解决固定视口缩小留幽灵残影的物理限制）；视口顶边回落启动锚点、底边回收。输入框编辑等持久波动仍保持只增不减防抖语义，全屏锁定语义不变。

## v0.6.253 — 2026-11-08

### Fixes

- **状态栏 Verbose 标识首字母恢复大写（#948, #949）**：详细模式状态栏的 `● verbose` 标识恢复为 `● Verbose`。该标识历史文案即为大写，v0.6.244 状态栏快捷键文案小写化时被一并误改。

## v0.6.252 — 2026-11-08

### Fixes

- **修复思考耗时显示被 TUI 组计时覆盖，LLM 计时优先（#945, #946）**：`Thought for 1s` 与实际思考时长严重不符（真机近 1 分钟思考仅显示 1s）。7a4abf80（v0.6.248）已让流式适配器回填「请求发起 → 思考结束」含 TTFT 的 `duration_ms`，但 TUI 的 `mark_live_thinking` 每次装配都用组计时覆盖该值，而组计时锚点为首条 reasoning chunk 到达（不含 TTFT），思考大头落在 TTFT 等待、token 末尾倾泻时显示仅 1s。现 `fill_group_duration` 统一填充——LLM 值优先、组计时仅兜底（下限 1s）；组语义重构为「一段思考的墙钟」：工具运行时长不计入思考耗时、组边界只在 reasoning / 工具边界开合、每轮清零跨轮残留；多行冻结思考行按 `finished_groups` 逐行消费修复 off-by-one 错位（两行曾显示同一数值）；正文 chunk 不再冻结组、终结近零值灌注。非流式路径 `duration_ms` 仍为 None（维持兜底显示），留待后续。

## v0.6.251 — 2026-11-08

### Fixes

- **关窗/退出可靠触发 SessionEnd，hook payload session_id 全链路对齐（#941, #942）**：Windows 点 X 关窗时 `CTRL_CLOSE_EVENT` 无人处理，SessionEnd 从不触发，clawd 等按 session_id 聚合的外部 hook 消费方里会话永远停在 working；正常退出与 `/clear` 路径的 session_id 也硬编码为空串，异步 hook 通知可能因 runtime 提前 drop 被吞掉。现在关窗在 handler 线程从事件循环每 500ms 刷新的全局快照同步触发 SessionEnd（3.5s 超时 + `SESSION_END_FIRED` 原子互斥，与正常退出不重复触发）；三条 SessionEnd 路径均携带真实 session_id 与 CC 对齐的 reason（关窗 `other`、`/clear` `clear`、输入框可见时退出 `prompt_input_exit`）；退出路径等待异步 hook 完成（`EXIT_HOOK_WAIT` 总超时）。另补齐 SubagentStart/SubagentStop 的真实 session_id 透传（原硬编码 `""` 会把子 Agent 生命周期事件归到 "default" 会话），并新增 SessionEnd/subagent hook payload 与 blocking 等待行为的回归测试。

## v0.6.250 — 2026-11-07

### Fixes

- **Bash 输出折叠态先截断源行再 JSON 美化（#940）**：修复 [#645](https://github.com/cc-claws/cc-code/issues/645)——渲染原先对**全文**做 JSON 美化后才截断显示（ToolBlock 折叠 3 行、流式实时输出留 5 行、组折叠错误摘要取 400 字符），98% 的美化工作算完就扔。现按 `BodyWindow` 窗口（`HeadLines`/`HeadChars`/`TailLines`）只对可见部分的源行做美化，可见输出与旧版逐字节一致（逐行变换独立保序 + 全文长度守卫不变）；`… +N lines` 计数改为源行口径（流式省略数保留展开行计入）。折叠渲染的无效 JSON 解析基本消除，流式输出每个 chunk 与全量重建时历史消息不再重复付全文美化成本。
- **`✻` 标题行过暗修复（#939）**：Context compacted 等 `✻` 前缀标题行配色从 `subtle` 提升为 `inactive`，低对比度终端下不再难以辨认。

## v0.6.249 — 2026-11-07

### Fixes

- **async hook 去占位行，运行状态收进 spinner 行（#935）**：异步 hook 执行时原在消息区插入占位行（`HookRowKind::Async`），完成瞬间消失造成闪烁，与完成/失败行的混排节奏也割裂。现删除占位行机制，运行状态统一由底部 spinner 行表达（`Async hook X running…` / `2 async X hooks running…` / `Async hooks A, B running…` / `N async hooks running…` 四种形态），hook 完成即从 spinner 消失，成功静默、失败/阻断行保留；`HooksStarted`/`HooksCompleted` 不配对时在轮次结束兜底清空运行登记，防止 spinner 残留。
- **Hook payload 传真实 session_id，修复外部 hook 多会话合并（#937）**：`build_agent_inner` 构造 `HookMiddleware` 时把 session_id / transcript_path 硬编码为空串，外部 hook 生态（如 clawd 宠物）按 session_id 聚合会话时全部 peri 会话上报成 `default` 并互相覆盖（实际 2 个会话只显示 1 个）。现 session_id 传入真实会话 ID；transcript_path 保持空串（peri 无 transcript JSONL 对应物，接收端对空值安全返回）。新增 SessionStart hook 落盘 stdin payload 的 session_id 并断言等于真实会话 ID 的回归测试。

## v0.6.248 — 2026-11-07

### Features

- **默认模型升级至 Claude 5.5 / GPT-6 系列（#929）**：登录面板（DEFAULT_MODELS）、Setup 向导与 OpenAI / Anthropic 适配器兜底默认模型更新为 `claude-opus-5-5` / `claude-sonnet-5-5` / `claude-haiku-5-5` / `claude-fable-5-1` 与 `gpt-6-astra` / `gpt-6.1-sol` / `gpt-6-luna`。已核查 Claude 5.5 破坏性变更（temperature 400、forced tool use、thinking 不可关闭）对适配层无影响。

### Fixes

- **slash 命令着色收窄到提示位（#931）**：#925 把 slash 着色接入 `format_prefixed_text` 通用渲染路径，导致工具输出中的 `/tmp`、"和/或" 等被误染。现收窄到 tips / welcome / 队列提示 / System 消息普通行（/help）等提示位保留着色，工具输出恢复正常渲染。
- **`Thought for Ns` 计时含 TTFT（#933）**：思考耗时原从首条 reasoning chunk 起算，漏算首 token 前的等待（TTFT）。改为「请求发起 → 思考结束」墙钟时间：OpenAI 流以 `reasoning_ended_at` 定格于首个 content / tool delta，Anthropic 流计时起点改为请求发起。

## v0.6.247 — 2026-11-06

### Features

- **slash 命令输入高亮（#925）**：输入框内 slash 命令识别并着色显示（后续在 #931 收窄到提示位，工具输出不再误染）。

### Fixes

- **后台 shell 输出保留（#927）**：后台 shell 命令输出不再被轮次结束清理丢弃，长任务输出可回看。

## v0.6.246 — 2026-11-06

### Fixes

- **搜索工具头统一显示 `Search` 并补充 `path`（#923）**：消息区的 Glob / Grep 工具头此前各自显示工具名，且只展示裸 pattern。现统一显示为 `Search`（对齐参考实现的 `userFacingName`），摘要改为 `pattern: "…", path: "…"`，`path` 在 cwd 内折叠为相对路径；`-n` / `-i` / `-A` / `-B` / `-C` / `output_mode` 等只影响执行的参数不进入工具头。状态栏 `✓ Name ×N` 统计仍按真实工具名 `Glob` / `Grep` 计数，避免出现两条同名 `Search`；详细模式下 Glob 也不再重复包装 `pattern:` 前缀。

## v0.6.244 — 2026-11-06

### Fixes

- **状态栏与工具名显示风格收敛、权限模式切换视觉稳定及 git diff 原始输出保留（#906, #908, #910, #912, #914）**：本批 cc-tui 显示层修复统一了状态栏文案与工具头配色风格。状态栏快捷键提示与描述统一为小写（`ctrl+o`、`ctrl+p`、`:detail`、`:settings`），权限模式文案改为 `auto mode on` / `bypass permissions on`，并新增状态栏专用的 `key-status-detail` / `key-status-settings` locale 键，不改动 MCP、插件与后台任务面板共用的键；`Shift+Tab` 切换 Auto / Bypass 时移除权限标签的临时加粗与高亮计时，切换只更新模式文字与颜色，消除短暂闪烁跳变；用户执行 `!git diff` 时不再自动重排为带摘要和行号的 diff 卡片，改为保留 Git 原始文件头、`@@` 区块、`+/-` 内容及命令自带的 ANSI 颜色，并沿用普通命令的折叠与展开；工具名颜色在 #906 由 `text_soft` 调亮为 `text` 后，按用户反馈于 #914 恢复为 `theme::cur().text_soft` 柔灰层级，工具状态仍由指示器颜色表达。以上均为显示文案、配色与渲染路径调整，不改变权限切换逻辑与快捷键绑定。

## v0.6.241 — 2026-11-05

### Features

- **支持运行时切换 cc / dsh / pi Agent 内核（#826, #903）**：实现多 Agent 内核运行时无缝切换。用户可通过配置项 `agent_kernel`（`~/.cc-code/settings.json`）或 `/kernel` 命令在 `cc`（参考实现经典内核）、`dsh`（Devin-style Shell 内核）以及 `pi`（轻量流式内核）之间切换。内部统一采用规范名并通过方言层（工具定义/历史消息/提示词）双向翻译，保证各内核下工具调用与审批契约一致，cc 内核保持逐字节等价；支持子代理能力对齐、pi `edits[]` 多编辑原子写盘与差异生成、切换事务与内核身份继承。
- **Markdown LaTeX 数学公式解析与 Unicode 提纯渲染（#901, #902）**：为终端 Markdown 渲染增加 LaTeX 数学公式解析与提纯渲染支持，将 `$...$`（行内）和 `$$...$$`（块级）公式转为终端友好的 Unicode 格式展示。支持提纯 `\text{...}` 等格式包裹并保留内部自然文本；将上下标（如 `^2`、`_1`、`^{10}`）转写为对应 Unicode 字符；将希腊字母与关系符转为 Unicode 字符；格式化分式 `\frac{A}{B}` 与根号 `\sqrt{x}`；自动清理修饰符 `\left( \right)` 及多余内侧空格；适配列表缩进与表格单元格。

## v0.6.240 — 2026-11-05

### Fixes

- **文件工具支持 MSYS 盘符路径（#899, #900）**：Windows 下 Read/Edit/Write/Glob/Grep 收到 Git Bash 习惯的 `/c/Users/...` 路径时无法定位真实文件。这类路径有 root 但无盘符，`is_absolute()` 返回 false，`Path::join` 会丢弃 cwd 落到「当前驱动器根」，解析结果随进程状态漂移，最终报 `File not found`，且错误只回显原始入参，容易误判为路径写法被拒绝。新增 `msys_drive_path()` 在 `resolve_path` 前置还原盘符（`/c/foo` → `C:/foo`），Grep / rg_engine 的搜索路径构造同样接入；not found 文案改为回显 resolved 路径，便于定位实际查找位置。仅 Windows 生效，`/cc/...`、`/1/...` 与相对路径不受影响。

## v0.6.235 — 2026-11-04

### Fixes

- **解除 Bash 超时硬编码限制并支持 BASH_MAX_TIMEOUT_MS（#886, #887）**：此前 Bash 工具在参数校验时将超时硬编码死卡在最大 600,000 毫秒（10 分钟），导致模型在执行大项目全量构建、超长测试或数据下载传入更大超时值时，被底层代码强行截断或判定为参数非法抛错，导致命令提前被杀。本次优化为：完全尊重模型显式指定的更大超时（解除 600,000 上限），在未传 `execution_timeout` 时自动取 `max(max_timeout, timeout_ms)`，长任务不被底层看门狗误杀；同时新增 `BASH_DEFAULT_TIMEOUT_MS` 与 `BASH_MAX_TIMEOUT_MS` 环境变量支持，允许用户自定义默认前台与后台看门狗超时上限，兼顾长命令执行与死锁挂死兜底。

## v0.6.234 — 2026-11-04

### Fixes

- **修复自动会话回顾失败红字刷屏与无限死循环重试（#881, #882）**：当网络或上游代理网关偶发不可用（如 503 等）时，修复此前错误处理将后台自动生成的回顾报错直接作为系统红字消息反复追加到主消息流的问题。修改为区分后台自动触发与用户手动执行：后台自动回顾失败时转为 debug 日志静默处理，绝不污染对话界面；重试调度器增加连续失败次数上限 `MAX_AUTO_RETRY_COUNT = 1`（最多重试 1 次），超限立即阻断并停止重试，彻底杜绝网关故障时终端每隔 30 秒无限循环请求与红字刷屏。

## v0.6.233 — 2026-11-04

### Fixes

- **移除 tool_result 非标准 id 字段与国产端点双向自适应（#878, #879）**：在 Anthropic 官方规范中，`tool_result` 块的属性仅包括 `type`、`tool_use_id`、`content` 与 `is_error`。修复历史遗留实现塞入非标准 `id` 属性导致经严格校验的上游代理网关报错 `messages.2.content.0.tool_result.id: Extra inputs are not permitted` 的问题。默认严格遵循官方标准不发送 `id` 字段；同时新增 `detect_tool_result_id_requirement` 嗅探器，当且仅当遇到特殊非标国产网关明确报错提示缺少 `id` 时，系统自动学习并补齐 `id` 原地自愈重试，实现官方标准端点与非标国产端点双向兼容。
- **思考协议自愈检测优化（#878, #879）**：移除针对模型的死板静态拦截，完全由基于错误特征的运行时动态嗅探自愈（检测到未支持时平滑降级为 `Disabled`），保持对新老模型的完整平滑兼容。

## v0.6.232 — 2026-11-04

### Fixes

- **修复轻量模型 thinking 400 报错未自动降级禁用（#875, #876）**：针对 Haiku 3.x / 4.x 系列等轻量模型原生不开放 Extended Thinking 的特性，修复当全局开启 thinking 时请求遭遇上游网关报错直接中断的问题。Thinking 模式枚举新增 `Disabled` 状态，静态预判轻量系列天生无 thinking 并彻底不传 `thinking` 与 `output_config` 字段；协议自适应嗅探机制新增 `DisableThinking` 指示，当检测到模型或网关不支持思考时，自适应重试最多 2 级平滑降级（`Budget → Adaptive → Disabled`），自动关闭 thinking 并重试成功，同时严密限定仅包含相关错误特征时触发，防止普通业务 400 错误被误拦截。

## v0.6.231 — 2026-11-04

### Features

- **Bash 输出 git diff 智能高亮渲染（#872, #873）**：当用户在输入框输入 `!git diff` 或由 Agent 调用 Bash 工具执行 `git diff` 时，输出不再退化为无样式的纯文本或刺眼的 ANSI 转义序列。内置轻量 Unified Diff 解析器，自动提取改动结构并调用渲染引擎，呈现与 Edit/Write 工具完全一致的高颜值语法高亮（按语言对改动行精准语法着色）、词级变更深色背景对比（Word-diff）、整齐单侧行号 Gutter 以及 `(ctrl+o to expand)` 折叠提示。
- **纯 PHP 代码逐行高亮失效修复（#872, #873）**：修复新建 PHP 文件预览或逐行无状态解析时，因 syntect 将 `.php` 绑定到 HTML 嵌入语法（`embedding.php`）导致离开 `<?php` 开头标签后后续代码全部退化为单色白字的问题。新增 `find_syntax_for_token` 优先定位纯源码语法 `"PHP Source"`（`<source.php>`），无论是否有前置 `<?php` 标签，关键字与变量均能稳定着色。

### Fixes

- **修复斜杠开头的路径与 API 地址被误判为未知命令（#870, #871）**：修复用户在输入框输入以 `/` 开头的绝对路径（如 `/var/log/...`）或接口地址（如 `/api/v1/...`）时，被本地命令分发系统误当成未注册的 slash command 拦截并报错的问题。仅在匹配到注册的命令名或有效命令语法时才作为命令执行，其余纯路径输入正常作为用户消息提交给模型。

## v0.6.230 — 2026-11-04

### Features

- **Anthropic thinking 协议自适应降级与 400 嗅探转义修复（#867, #869）**：针对第三方反向代理或网关在启用 thinking 时返回的各类 HTTP 400 格式错误，增强错误响应体嗅探器，自动剥离网关转义反斜杠与引号包裹，精准捕获 thinking 不支持错误并无缝触发动态自愈重试，避免会话中断。

## v0.6.229 — 2026-11-03

### Features

- **任务报错与失败场景下保留雪花总结行并展示耗时与完成时刻（#863, #864）**：在 Agent 或 SubAgent 遇到错误异常终止时，此前在清理阶段会盲目清空 Spinner 总结行（`clear_summary`），导致报错信息下方完全空白、丢失了本次任务运行的耗时与结束时刻反馈。本版本改进为：遇错时记录失败态总结行，保留耗时与时间戳打点，统一展示为雪花前缀的失败总结行（`✻ Failed after Xs · HH:MM`）。错误信息（`● Agent Error` 卡片）本身保持红色醒目，底部总结行保留时间与时刻打点（`✻ Failed after 35s · 17:43`），样式与正常完成态保持统一的雪花和暗灰色调，消除了信息缺失感，同时避免了成功过去式动词造成的认知冲突。子 Agent 失败进入独立视口时同样能呈现失败耗时行，并支持会话恢复（`-c`/`-r`）时重现。

## v0.6.228 — 2026-11-03

### Fixes

- **含 VS16 宽字形的表格行不再整体右移一格（#860）**：修复 markdown 表格某行单元格含 `⚠️`（`U+26A0 U+FE0F`）时，该行的竖线分隔符与最右竖边框整体右移 1 格、右边框冲出表格边界、滚动重绘后右侧残留悬空竖线的问题。根因在输出层而非表格算法：表格布局、`Buffer` 分配与真实控制台的字形列宽（2 列，与 `unicode-width` 一致）均正确；`ratatui` 的 `Buffer::diff` 会为宽字形额外补画尾格，而 crossterm 后端判断「能否连续打印」只看 cell 索引、不认宽字形已把光标推进 2 列，尾格被当作相邻格续写后落到右边一格，该行尾格之后的内容整体右移——这也解释了「双击整块重绘恢复、滚动增量 diff 复现」。修复在定向降级之后丢弃被前一个宽字形覆盖的尾格，判断依据取实际下发的字形宽度（宽字形若被降级成 1 列 ASCII 则保留尾格），表格渲染算法未改动。

## v0.6.227 — 2026-11-03

### Fixes

- **LLM baseUrl 容错规范化与友好错误提示（#856, #857）**：修复用户在配置或向导中填写的 `baseUrl` 缺少 `http://` / `https://` 协议头导致 reqwest 抛出底层 `builder error: relative URL without a base` 的问题。新增 `normalize_base_url` 自动容错清洗：自动识别 `localhost`、`127.0.0.1` 及私有内网 IP 并补齐 `http://`，公网域名自动补齐 `https://`；针对 Anthropic 适配器剥除用户误填的尾部 `/v1` 与 `/messages`，避免拼接为 `/v1/v1/messages` 导致 404；针对 OpenAI 适配器剥除 `/chat/completions` 并为根域名补充缺省 `/v1`。同时引入 `format_reqwest_error`，将请求构建、连接拒绝及超时错误转换为具有明确排查指向的中文提示，并在配置加载与保存入口完成多层校验防呆。

## v0.6.226 — 2026-11-03

### Features

- **Setup 向导自动探测外部配置并支持一键迁移（#852）**：废弃冷启动时强弹的语言选择弹窗，自动继承系统环境语言；启动时自动检测本机的外部已有配置与环境变量（Anthropic / OpenAI / Codex），在向导首屏展示检测到的配置卡片并支持一键迁移，减少重复输入。

### Fixes

- **Compact 压缩后重挂快照锚点避免重发历史（#850）**：修复会话执行 compact 压缩后快照锚点未正确更新，导致后续轮次向模型重复发送已压缩历史消息的问题。
- **浮层覆盖后清除底下的 OSC 8 链接（#854）**：修复终端弹窗或浮层覆盖在正文区域上方时，底层未被正确擦除的 OSC 8 超链接转义序列发生穿透与错位的问题。

## v0.6.225 — 2026-11-03

### Fixes

- **子 Agent 先取消再启动时的重复渲染与索引漂移修复（#848）**：修复子 Agent 长任务在被用户取消后重新启动时，历史卡片重复渲染与视图模型索引漂移的问题。

## v0.6.224 — 2026-11-02

### Features

- **Compact 阈值数值选项与范围优化（#844, #845）**：`/config` 配置面板中的「Compact 阈值」重构为带百分比标识的选项样式，阈值下限放宽至 10%（支持 10-99% 范围，满足更早触发压缩以节省上下文的需求）；移出无限制自由文本框，支持按 `←` / `→`（或 `-` / `+`）以 5% 步进调节、按 `Space` 循环切换，同时支持数字键盘纯数字输入，失焦或按 Enter 时自动规范化回写至 `10..=99`，彻底杜绝非数字输入与 `800005` 类长字符串回显。

## v0.6.223 — 2026-11-02

### Features

- **终端色彩能力探测与输出降级（#601）**：此前所有主题与状态栏都直接输出 `Color::Rgb`（24-bit 序列），只支持 256 色/16 色的终端只能自行近似，设了 `NO_COLOR` 的环境也照样全彩。现按 `NO_COLOR`（存在且非空）/ `TERM=dumb` / `COLORTERM`·`TERM` 的真彩标识 / Apple Terminal 与 `*256*` 判定四档色深，在输出层统一降级：256 档量化到「6×6×6 色立方 + 24 级灰阶」两个候选中更近的一档（纯立方量化会把橙色压成灰扑扑的 salmon），16 档落到基础色，`NO_COLOR` 只清颜色、保留 bold/dim 等属性。对齐参考实现补两处环境修正：VS Code 的 xterm.js 从 256 提回真彩（code-server 常不设 `COLORTERM`），`TMUX` 内压到 256（默认配置不转发 `38;2` 背景，色块会整块丢失），`PERI_TMUX_TRUECOLOR=1` 可显式豁免。配色表、主题指纹与渲染缓存均不受影响，真彩终端输出与改动前逐字节一致。

### Fixes

- **长会话恢复减少重复分配并补齐子会话增量（#813）**：上下文缓存命中后不再重新序列化、回写整份历史，增量按本线程尾消息位置读取，避免祖先消息条数导致新增子会话消息被跳过；首次缓存写入移交字符串所有权，减少 SQL 参数复制。TUI load 与 Stdio resume 复用已有非空运行时历史，仍校验线程、补载空历史；Stdio load 保留完整历史回放，冻结数据不变。
- **关闭会话后安全回收串行锁（#813，关联 #26）**：只释放已关闭且无运行中或排队请求引用的锁，请求结束后再次清理；关闭后同 ID 恢复仍复用在途请求的旧锁，避免串行约束被绕过。

## v0.6.220 — 2026-10-30

### Features

- **活跃思考行显示实时字数（#836）**：思考进行中消息区改为 `∴ Thinking for 1247 chars, read 2 files…`，字数取流式推理缓冲的实时长度、随 chunk 增长，用户能看出推理是否仍在推进；思考结束落成 `Thought for 16s, …`，耗时只在冻结态出现。活跃与冻结统一为同一暗色，去掉冻结瞬间的亮度跳变（活跃态靠 `∴ ` 前缀与末尾省略号区分）。`duration_ms` 缺失时（旧会话、非流式响应）冻结行为不变，仍回退 `Thought for N chars`。

## v0.6.212 — 2026-10-29

### Features

- **Hook 行展示开关（#808）**：配置新增 `hooks_ui`（缺省 `true`），`/config` 面板新增 `Hooks display` 一行，保存即生效；关闭后 TUI 不展示 hook 行、数据保留，切回立即恢复。

### Fixes

- **渲染开关在拥塞后可靠同步（#796）**：渲染队列满时，hooks、diff、详细模式等开关按类型保留最新值并重试；hook 显隐改变布局时同时使旧宽度确认失效，避免界面选项与实际显示长期不一致。
- **子 Agent 长任务期间恢复输入与滚动响应（#796）**：ACP 通知按 FIFO 分批消费，每批最多 128 条，已处理至少一条且耗时达到 4ms 时也会让出 UI 循环，避免流式事件积压长期阻塞键鼠。当前子视口的文本与推理按 16ms 窗口合并刷新，隐藏子任务只更新规范状态，完成时也延后视图转换，切入后再构建；流式刷新不再连带重建父时间线。已完成历史的基础视图投影使用估算上限 16 MiB 的缓存，历史或主题变化时失效、切离子视口时释放，hook 与 shell 运行状态仍逐次更新；超限保持原有转换路径。渲染队列满时保留并重试最新快照，完成、视口切换、滚动锚点与清空不会因最后一帧未入队而停留在旧画面。
- **Hook 行降噪与折叠规则（#808）**：折叠块不再展示 hook 行，hook 行强制单行；同事件失败去重降噪，异步与会话级按事件合并。

## v0.6.211 — 2026-10-29

### Fixes

- **自更新残留 exe.old 回收（#809）**：Windows 自更新失败改名的 `cc-code.exe.old.<stamp>` 副本此前不在清理收集范围，且清理需交互确认、自更新场景下恒被跳过，导致每次更新残留约 25MB 无上限增长；现清理集合覆盖 `*.old.*` 文件，运行中实例占用的副本删除失败时保留待下次回收，不中断整体清理。
- **空思考正文占位（#811）**：详细模式下思考正文为空时只剩孤立的 `⎿` 分支前缀；现按 Bash `(No output)` 同款口径补 `(No content)` 占位。

## v0.6.210 — 2026-10-29

### Features

- **Hook 执行结果上报到 UI（#804）**：hook 执行行挂进 ToolBlock，详细模式展示汇总；异步 hook 先占位 running、完成时就地替换；hook 行按事件合并，异步完成行不参与折叠；子代理继承会话 hooks，SubagentStart/Stop 真正执行；非阻断失败经 `HookAction::Error` 上报，非法 JSON 与 prompt/http/agent hook 的失败分类补全；会话级 hook 不在 TUI 展示，SessionEnd 不再向 TUI 上报。
- **`/ps` 命令打开后台任务面板（#806）**：随时输入 `/ps` 打开后台任务面板查看历史命令与实时输出；Agent 运行中也可立即弹出，不进队列、不报拒绝。

### Fixes

- **Shell 运行态走秒抖动修复（#802）**：统一动态走秒时长抽象，修复整分时刻缺少 `00s` 导致的抖动闪烁。
- **信任清单追加原子化（#800）**：信任清单追加改为单次 write，避免换行丢失导致记录粘连。

## v0.6.209 — 2026-10-29

### Features

- **后台 Shell 输出路径缩短（#795）**：后台任务输出文件名改用任务 ID 的 8 位 SHA-256 短 hash（原子预占、撞名重算），新任务写入 `cc-code-{user}` 临时目录；保留用户与会话隔离，历史输出文件不迁移，预占失败时回退完整任务 ID。

## v0.6.208 — 2026-10-29

### Features

- **压缩进行中显示小人 / 飞碟动画（#792）**：压缩时不再往消息流插一条永久残留的「正在压缩上下文…」，历史里只留结果通知（`✻ Context compacted`）与摘要占位。进度反馈改由 spinner 承担：每次压缩开始时随机选一种动画——小人（12 格跑道，前 20 秒 `🏃` 每 150ms 一格，之后 `🚶` 每 420ms，经过的格子留 `•` 足迹）或飞碟（逐行移植 MiMo-Code 的 `ScannerState` 算法：14 格、40ms/帧、尾迹 5 格按 `· ∙ ˙` 轮换）。两种动画都是「前进 → 终点停留 → 后退 → 起点停留」的双向节奏，占的是 tip 那一行，不增加布局高度，压缩结束即消失。传统控制台通过 ASCII 降级表渲染为 `R` / `W` / `o`。

## v0.6.207 — 2026-10-29

### Features

- **`!` 命令统一走 Bash 方言（#790）**：`!` 直接执行的命令此前在 Windows 上走 `cmd /C`，`sleep` / `ls` / `grep` 全部不可用；现与 Bash 工具一致强制 Git Bash（缺失时报错不退回 CMD），与参考实现的 `!` 语义对齐。运行态文案同时统一为 `Running… (Xs)`：前 2 秒只显示裸 `Running…`，满 2 秒把耗时拼进状态行，秒数按 tick 持续推进（此前 `!` 命令块不在渲染线程的刷新名单里，秒数会冻住）。
- **未信任 hooks 提示不再吞掉欢迎卡（#788）**：项目有 hooks 但未信任时，启动提示此前会把欢迎卡与吉祥物整块顶掉——因为提示被当成「已有历史」写进了启动判定。现以「存在非系统通知」作为会话历史判据，欢迎卡恢复，提示改用 warning 语义（`⚠` + 琥珀色），与普通灰色系统提示区分。

## v0.6.206 — 2026-10-28

### Features

- **审批弹窗补描述行与文件级 diff 预览（#785）**：工具入参带 `description` 时，弹窗在标题下方、虚线之上单独显示说明行，参数区不再重复渲染该键；Write/Edit 不再只出 diff 片段，而是先读磁盘文件还原成「替换前全文 / 替换后全文」再出 diff，用户能看到改动上下文；Write 覆盖已有文件按 diff 渲染，新建文件改走带行号与语法高亮的代码预览；读不到文件、超限（512 KB）或片段在磁盘内容里定位不到时回退片段 diff，与改动前行为一致。同批审批弹窗布局与配色对齐参考实现：顶部满宽实线、缩进标题、内容区上下虚线、正文与提问句、编号选项、底部快捷键提示，空间不足时按选项 → 提示 → notice → 摘要 → 内容的顺序退让，diff 主题随 `/theme` 切换生效。

## v0.6.205 — 2026-10-28

### Fixes

- **信任清单改为 JSONL 并修复 HOME 未设置导致信任失效（#783）**：Windows PowerShell/cmd 默认不设置 HOME（只有 USERPROFILE），此前 `trust-project` 直接报「HOME not set」退出、信任检查静默返回 false，导致项目 hooks 与插件 hooks 全部被跳过（实测警告在日志里出现 1539 次，用户只看到「hooks 不生效」却无从排查）。现信任清单改为 `~/.cc-code/trusted_projects.jsonl`（一行一条，坏行只跳过该行，不让整份白名单失效），home 解析统一走系统 home 目录解析（与同文件其他路径对齐），写入与比较两端统一归一化并剥掉 Windows verbatim 前缀；旧版纯文本清单自动迁移为 JSONL、旧文件改名 `.legacy.bak` 留档；CLI 输出补「已写入：<路径>」；TUI 启动时若本项目有 hooks 却未信任，界面上显式提示原因与放行命令。

## v0.6.204 — 2026-10-28

### Performance

- **语法高亮全局集改为启动阶段后台预热（#644）**：`SYNTAX_SET` / `THEME_SET` 两个 `Lazy` 静态变量此前在渲染线程首次遇到代码块或 diff 时同步初始化，debug 构建约 103ms（release 约 10–20ms）直接压在首帧上。现于 TUI 启动流程中用 `spawn_blocking` 后台提前触发，与终端初始化并行完成，首帧不再等待；语法覆盖、配色与常驻内存均无变化。

## v0.6.203 — 2026-10-28

### Fixes

- **后台 shell 通知保留输入草稿（#777）**：空闲时自动提交后台 shell 通知，不再清空正在编辑的输入框，也不会消费或展开草稿中的粘贴内容和图片；文字、光标位置和附件均可继续编辑并发送。
- **Markdown 链接统一使用终端链接蓝色（#775）**：链接解析不再设置主题成功色，保留下划线，由现有终端超链接渲染逻辑设置颜色。

## v0.6.202 — 2026-10-28

### Features

- **Grep / Glob 工具对齐参考实现最新规范（#773）**：`Grep` 描述强调与权限审查 UI、可点击文件链接（`file_path:line_number`）集成，补 ripgrep 语法转义与跨行模式说明，参数新增 `context` 别名（等价 `-C`）并支持解析；`Glob` 明确按修改时间倒序、返回 cwd 相对路径以节省 token，禁止传 `"undefined"` / `"null"` 字面量，无匹配统一返回 `No files found`、截断改用标准提示文案，rg 引擎与纯 Rust ignore 引擎两条路径都做了路径相对化。系统提示词同步强化 Grep/Glob 优先，杜绝在 Shell 里裸调 `grep`/`rg`/`find`。

## v0.6.201 — 2026-10-28

### Fixes

- **滚动与输入不再逐帧等待渲染线程（#768）**：交互、流式输出与后台更新共用 33ms 绘制期限；宽度与模式变化由后台保序准备，未就绪时继续处理输入并保留旧屏。稳定布局滚动复用宽度确认，经典缓存的大对象替换与析构移出写锁；虚拟列表 resize 实际重排，选区释放、全屏首帧与终端 resize 清理保持原有顺序。

## v0.6.200 — 2026-10-28

### Fixes

- **OSC 8 超链接跨帧更新不再残留旧颜色或旧目标**：链接颜色在帧差分前写入普通 Cell 样式，URL、锚点或启用状态变化时只补画受影响的字符；移除链接后恢复普通文本。每个链接命中区使用稳定的显式 ID，局部重画保持悬停分组；附件自身颜色、选区背景、宽字符和固定视口行为保持兼容。

## v0.6.199 — 2026-10-27

### Features

- **项目级 hooks 真正加载并补齐信任入口**：项目 `.claude/settings.json` 的 hooks 此前从来没人读（全局 hooks 可用、项目 hooks 静默失效），且唯一项目级路径 `settings.local.json` 还被零调用的信任门挡着。现在项目 hooks 与全局 hooks 一并组装进六处执行点，新增真实的 `cc-code trust-project` 子命令作为信任入口；项目 settings.json 随仓库提交、仍是 clone 即 RCE 向量，故仍须显式信任后才执行（或设 `CC_CODE_TRUST_PROJECT_HOOKS=1`）。
- **用户级与插件级 agent 定义查找（#759）**：subagent 定义此前只在 cwd 下查找，`~/.claude/agents/` 的自定义 agent 在别的目录会报找不到定义，同名覆盖内置 agent 时静默回退；插件 agent 只出现在提示词列表里、实际不可调用。现在查找顺序为项目级 > 用户级（`~/.claude/agents/`）> 插件 > 内置，`Agent` 工具与构建器均接入插件 agent 目录。

## v0.6.198 — 2026-10-27

### Fixes

- **批量修复 #760/#758/#757**：MCP 配置合并函数拆出可注入路径的版本，测试不再依赖本机全局配置（#760）；mimalloc 负值 stats 判为不可信，`/gc` 不再派生失真指标（#758）；TUI 聚合函数改为移动重建，去掉 transient 深拷贝（经核 rebuild 的 `last_messages` clone 是 load-bearing 的，予以保留）（#757）。

## v0.6.197 — 2026-10-27

### Features

- **只读 Bash 并入工具折叠组，折叠组成为一等公民**：文件查询类 Bash（`ls` / `cat` / `head` / `tail` / `find` / `wc` / `rg` / `grep` / `tree` / `du` / `stat` / `file` / `less` / `more` / `strings` / `jq` / `awk` / `cut` / `sort` / `uniq` / `tr`，`sed` 仅 `-n`）现在与 `Read` / `Grep` / `Glob` 合并进同一个只读组，折叠摘要固定顺序 `read → listed → searched → ran shell → recalled → updated`；`Ctrl+O` 逐条展开命令与输出，失败命令保留退出码与 stderr。判定**完全收敛到前端命令词法**（读取器白名单 + 中性命令 `cd`/`pwd`/`echo`/`printf`/`true`/`false`/`:`/`export`/`set`/`which` + 拒绝写盘），模型不再输出展示专用参数——`Bash` 的 `file_inspect` 参数已从工具 schema 删除，历史会话里的残留字段一律忽略。词法判定补齐三处：`2>/dev/null` / `2>&1` / `>&2` 只丢弃或合并 stderr，不再算写盘；引号内的 `;` `|` `&&` `>` 是参数内容，不再当分隔符或重定向；命令替换与反引号仍保守判为非只读。折叠组自带思考行，跨轮重建也不丢。

- **思考行重做**：普通模式只保留一行摘要——活跃态 `∴ Thinking for Ns, <现在时计数>…`（符号常显、每秒刷新，不再做 500ms 显隐闪烁），正文到达即冻结为暗色 `  Thought for Ns, <过去时> (ctrl+o to expand)`（无符号）。思考正文不再在普通模式展示（此前会闪现最后 10 行并在结束后留存 960ms，读不清还抖动），完整正文统一走 `Ctrl+O`。随之下线 `THINKING_RETAIN_MS` 与整套留存渲染态，消灭"留存期间到期无人重绘"这一类问题。

### Fixes

- **自动 compact 不再清空消息区**：手动 `/compact` 仍按压缩后上下文重置视图；自动触发保留全部已显示历史，只追加一行 `Context compacted` 通知，并把重建起点前移到视图末尾（后续重建只处理新增部分）。视图历史新增上限 1 万条，超出时裁掉最老一段并在顶部显示一行省略提示，同步平移重建起点与临时通知锚点、作废跨裁剪的文本选区——被裁的只是屏幕历史，模型上下文不受影响。

- **取消后思考行不再继续走秒**：`interrupt()` 只清了 `pending_tools`，`thinking_now` 未复位，`live_thinking_active()` 仍为真，视图装配点保留最后一行的活跃标记，真机表现是"中断后 `∴ Thinking for 54s…` 继续走秒、符号还在闪"。现在中断即冻结当前思考段。同批修掉活跃态残留的 `(ctrl+o to expand)` 提示（活跃思考没有可展开的正文）。

- **卡住检测不再误伤连续编辑**：thinking 指纹此前只取前 200 字符，连续多轮 `Edit` 的思考常以同一套话起手、后文才分化，被判成同一指纹后注入换策略提示并**跳过当轮工具执行**。指纹改为全文摘要（64 位，逐词喂 hasher），判定语义不变——逐字重复的真循环与 A→B→C 周期循环仍能命中，只是开头雷同的轮次不再误触发；滑动窗口只保存 8 个 u64。

- **渲染缓存不再冻结走秒**：`is_cosmetic_change` 会把"blocks 相同、只有秒数在变"的活跃思考判成可复用，走秒被旧成品冻住。现在含活跃思考的视图模型一律走真重渲染。

- **压缩提示文案与符号**：英文 `Context compressed` → `Context compacted`（与内部 `Compact*` 术语一致）；system-reminder 折叠行去掉 emoji 前缀；`/compact` 提示语术语对齐。

- **记忆索引重复注入与常驻提示开销（#732）**：会话创建时只读一次 `MEMORY.md`，主提示词承载一份精简读取规则及最多 20 KB（20,000 UTF-8 字节）索引，保留入口 200 行限制；相关任务遇到空预览、截断或未命中时按关键词搜索磁盘完整索引，索引缺失或无匹配再检索记忆目录，按需读取相关详情。移除宿主链上的重复记忆中间件，空索引同样冻结。提示词仅在用户明确要求时保存、修改或删除记忆，不要求每轮自动积累，也不增加后台提炼/整合调用。独立记忆中间件和旧公开构建器保持兼容。
- **自动压缩后保留记忆入口和系统规则**：full compact 原样保留冻结系统前缀的内容、顺序及消息 ID，同一 ReAct 轮内继续请求时仍各携带一份；模型失败或取消后也清理临时前缀，避免下一轮重复注入。压缩事件仍只携带摘要及恢复项，不增加记忆生成调用。

## v0.6.196 — 2026-10-27

### Fixes

- **记忆索引重复注入修复（#732）**：`MEMORY.md` 此前经主系统提示词与记忆中间件双路注入，每轮请求重复携带索引。现统一宿主注入来源：会话创建时只读一次并冻结（空索引同样冻结），旧公开构建入口保持兼容；同批修复多字节内容在原字节上限处截断时的 panic。
- **自动压缩后保留系统规则与记忆入口**：自动 full compact 替换消息历史时曾丢失冻结系统提示词和记忆索引，模型失败或取消时还会跳过临时前缀清理、导致后续轮次重复注入。现按全局头部连续 System 及祖先边界保留原消息（内容、顺序与 ID 不变），成功、模型错误与取消返回后统一清理临时前缀。
- **记忆索引预算扩至 20 KB 并补全长记忆召回**：原 2 KiB 预览会过早隐藏索引条目，空索引或未命中时又缺少明确检索路径。现宿主索引预算为 20,000 UTF-8 字节，保留入口 200 行限制；空预览、截断或未命中时按关键词检索完整索引与记忆目录，长文件分页、编辑前先读当前索引；仍只在用户明确要求时保存记忆，不增加后台记忆提炼或整合调用。

## v0.6.195 — 2026-10-27

### Features

- **文件查询类 Bash 并入只读工具组**：Bash 工具新增可选布尔参数 `file_inspect`——模型在执行"只读地查看文件内容/列举目录"的命令（`ls` / `cat` / `head` / `tail` / `find` / `wc` / `rg` / `grep` 读文件）时置 `true`，单条也同样置位；该字段纯展示，不参与执行、权限、审批或遥测判断（`required` 仍只有 `command`，解析入参时不读取）。前端把带标记且**已落定**的 Bash 与 `Read` / `Grep` / `Glob` 合并成同一个只读组：普通模式不再逐条展开命令与输出，折叠摘要新增 `ran N shell command(s)` 计数（与 `read` / `listed` / `searched` 并列，顺序固定为 read → listed → searched → ran shell → recalled → updated），单条文件查询同样折叠。`Ctrl+O` 逐条展开，组内 Bash 复用单条的输出处理：退出码抽成错误头、stderr 分段、非零退出按错误色、空输出显示 `(No output)`；折叠态保留错误摘要，失败命令的退出码与 stderr 仍可见。运行中的文件查询 Bash **同样进组**（计数含正在跑的那条，屏幕上不再出现"块先弹出再收起"的闪烁；代价是这类命令运行期不显示独立块与实时输出，与参考实现一致），只有已转后台或带后台启动标记的仍保持单条。历史恢复与窗口重建按工具参数重算标记，保证 `/resume` 后折叠形态与退出前一致。同批给只读组的独立折叠摘要行补 `(ctrl+o to expand)` 提示（此前只有 Thought 行带）。

- **思考行（`Thought for Ns`）对齐参考实现**：活跃态显示 `● Thinking for Ns, <现在时计数>…`，圆点按墙钟 500ms 显隐闪烁、整行正常亮度；正文到达即冻结为暗色 `Thought for Ns`（无圆点/省略号/提示行）；耗时改为"组内事件间隔累计"（思考首 chunk / ToolStart / ToolEnd，单段封顶 600s），每组独立结算后从后往前贴回各自的行，因此会出现参考实现那种"活跃 46s → 完成 4s"的回落。`⎿` 提示行只在活跃组渲染（满 2 秒出现），内容优先显示该组最近一条工具的参数（命令/路径/pattern），无工具时回退思考尾部（最多 10 行）。同批在视图装配点强制"整个视图最多一行活跃 + 改动后重算渲染哈希"，修掉滚动历史里积攒一串 `● Thinking` 的假象。

### Fixes

- **工具聚合不再吞掉中间轮的思考正文与耗时**：`is_reasoning_only()` 此前把任何"纯 reasoning"气泡都当作空思考跳过，于是夹在只读工具之间的思考整段被丢弃、Thought 行只显示第一段耗时与字符数。现在只跳过真正空的（文本为空、无耗时、无动作摘要），思考文本照旧拼接、耗时累加，聚合与后续归并仍能合成一行。

## v0.6.194 — 2026-10-26

### Features

- **`Write` / `Edit` / `Read` 工具头的路径可点击（对齐参考实现）**：工具调用行的路径现在包成 OSC 8 `file://` 链接，点击由系统默认程序打开文件；Write 的 `Wrote N lines to <path>` 结果行路径同样可点（与参考实现 2.1.310 一致，此前按旧版源码判定为不可点）。链接目标是绝对路径（`~/` 与相对路径按 cwd 还原），显示文本仍保持相对路径 / `~` 记法，`DISABLE_HYPERLINKS=1` 时退回纯文本，摘要被截断时链接只覆盖可见前缀。打开方式对齐参考实现：`file:` 链接在 Windows 上直接 exec `explorer.exe`（不经 `cmd` 再解析一次命令行，含 `"` `%` `,` `=` 的路径放弃打开），macOS / Linux 走 `open` / `xdg-open`，非 `file:` 的 URL 行为不变。同批把 Read 的行范围显示改成参考实现口径：紧凑头只显示路径，详细模式显示 ` · lines 起-止`（无 limit 时 ` · from line 起`，offset 或 limit 任一存在就显示、起始行缺省为 1），详细模式下三者均显示完整绝对路径。摘要不再用 `:起-止` 拼进路径串——文件名自带 `:123` 时旧格式会被当成行号范围，把显示和链接一起指错；改成固定文案后由渲染层按 ` · ` 标记切分，不再从数字位置反推。


### Fixes

- **附件引用行与工具路径不再被染成链接蓝**：`⎿ [Image #N]`、`Write`/`Edit`/`Read` 工具头的路径、`Wrote N lines to <path>` 结果行都被登记为 OSC 8 链接，而输出层 `hyperlink::decorate` 会把每个链接 cell 的前景色统一改写成 `LightBlue`，把渲染层设的颜色盖掉——用户看到的是蓝色，而不是这些元素各自的配色。现给 `LinkHit` 增加 `recolor` 标记并在整条链路透传（`LinkHit` → `LinkColumns` → `register`）：上述文件路径链接传 `false`，只包 OSC 8 保持可点、不动前景色；Markdown 链接与工具输出里的裸 URL 仍传 `true`，维持既有亮蓝。附件引用行的前景色同步由正文纯白改为 `text_soft`，与 `⎿ Successfully loaded skill` 同档。

- **后台任务通知渲染对齐参考实现（#747）**：通知此前是灰色系统提示行、无前缀，文案为 `Background shell completed: <描述> (exit 0)`。现在 `shell-notify-*` 改写为整句 summary（`Background command "<描述>" completed (exit code 0)`，失败 / 停止 / 超时 / 等待输入各有句式，中英同步），并给 `MessageViewModel::SystemNote` 增加 `tone` 语义色：带 tone 的通知行渲染为 `● ` + 主题 success/error/warning 整行着色，多条合并取最严重的语义色（错误 > 警告 > 成功）；普通系统提示（compact 摘要、子 Agent 提示等）渲染保持不变。

- **后台任务通知改用模型描述（#738）**：后台 Bash 的完成通知与等待输入（stall）通知此前只显示命令原文前 80 字符，而 Bash 工具的 `description` 参数（模型写的用途说明）在 `cc-middlewares` 里被 `let _description = …` 直接丢弃，人在对话流里读到的是一串 `cd … && export …`。现在 `ShellRequest` 携带 `description`，经 `AgentShellRegistration` / `AgentShellSlot` 透传到通知生成：两类通知的 XML 在 `<command>` 之外新增 `<description>`（仅非空时写入；命令原文保留，模型仍靠它与 task-id 定位任务），展示层优先取描述、缺失才回退命令。同批修显示层两处：截断改用 `truncate_to_display_width`（CJK 不再超宽，`…` 收口，替换按字符数的 `truncate_chars`）；状态只保留括号内细节，不再渲染成 `(completed (exit 0))` 的双层括号。非 TUI 路径（`InlineShellExecutor`）拿不到描述，行为与旧版一致。

- **缩放后视口上方旧帧残留清理（#749）：** 终端尺寸变化会让宿主 reflow 正常屏内容，把旧帧搬到 Fixed 视口之上，而视口清理只覆盖自身行，缩窗/放窗后屏幕顶部会留一份重复的欢迎卡与边框（与 #718 的退出残留同一机制，本次补齐运行期路径）。现 reflow 时补清视口上方残留，视口尺寸未变时强制整帧重画。

- **长会话自动切虚拟布局**：`AUTO_DETAIL_ROWS` 从 300_000 降到 5_000，并新增消息条数（300 条）与估算字节（16 MB）两个触发维度。2 万渲染行的会话此前始终走全量重建路径，每次消息变化都要深拷贝整张行表，界面明显卡顿；现在超过任一阈值即切窗口化渲染，重建成本从全量行降到视口级。

- **测试不再包含本机业务路径**：`message_render` 的工具组用例曾把本机业务项目目录写死为测试输入，现改为运行时构造的绝对路径，断言也改为平台无关（`file:` 短写法的解析结果各平台不一致，不再作为契约）。

- **同批（#745）：** 只读工具组里的 `Read` 路径同样可点；消息区单击即可命中超链接。


## v0.6.193 — 2026-10-26

### Fixes

- **流式渲染不再每帧重复解析 Markdown，block 档围栏判定改用状态机（#739）**：流式气泡此前在 App 侧预解析 markdown，并把 `rendered_prefix_len` 报成全文长度、`dirty=false`——渲染线程的增量入口（`raw.len() == rendered_prefix_len` 时直接返回）因此短路；当终端内容宽度（终端宽 − 2）不等于 80 时，渲染线程还会按实际宽度再解析一遍，同一份文本每帧被解析两次。现构造气泡只交 `dirty=true` + 空 `rendered`，解析统一归渲染线程。同批把流式显示改为挂起未完成的长行：最后一个换行之后的内容超过 200 字符时暂不进入显示快照，等换行到达再显示，长段落不再每帧重排；尚未出现换行时整段照常显示，短回答与首字仍逐字可见，挂起只影响显示快照，最终消息由 StateSnapshot 的完整文本落地。block 档的块边界改由新增的 `BlockBoundaryScanner` 判定——按行扫描、跨调用保留围栏状态、只扫新增行，删掉「最后一行是否以 ` ``` ` 开头」的启发式；围栏内空行不再提前提交、正文出现裸围栏行不再误判，围栏闭合视为块结束。debug profile 下 2000 行文本单次全量解析约 121ms，改后构造流式气泡约 0.37ms；终端宽度恰为 82 列时改前改后都是一次解析，无额外收益。

- **图片引用附件行颜色对齐参考实现（#742）：** 用户消息里的 `[Image #N]` 附件行此前用 inactive 灰并叠加人工下划线，与参考实现口径不一致；现改为正文前景色、不加人工下划线，可点性完全交给终端对 OSC 8 的呈现。`  ⎿  ` 前缀、OSC 8 通道、`file://` URL、禁用超链接与路径缺失的降级行为不变。


## v0.6.192 — 2026-10-26

### Features

- **用户图片附件落盘与可点击引用（Phase 1）**：发送时仅保存输入中仍有 `[Image #N]` 占位符的图片，文件写入 `std::env::temp_dir()/cc-code-images/<session_uuid>/<image_id>.<ext>`，扩展名按媒体类型确定；删掉占位符的图片不发送、不写盘。写盘失败只记 `warn`，不阻断图片发送给模型。用户正文下每图一行 `  ⎿  [Image #N]`；引用行取 inactive 灰并带人工下划线，保存成功且超链接开启时复用既有 OSC 8 通道，可由支持的终端打开本地图片；`DISABLE_HYPERLINKS=1` 或缺少保存路径时降级为不可点击的普通文本。新消息不再追加 `[N image(s)]` 数量尾巴，已有历史文本不回改。路径索引仅在会话内存中保存，清会话时清空索引但不删文件，临时文件清理由系统或用户处理；恢复会话不保证链接可用。本期不向模型注入本地路径或缩放元数据，不包含 Phase 2 的恢复会话懒加载及待发送阶段链接。


### Fixes

- **状态栏段间分隔符改用次要信息色（#735）**：状态栏第一行的 ` | ` 分隔符（上下文仪表 / 项目名 / token 统计 / 计时之间）此前走 `plain_style()`，即 `Color::Reset`——终端默认前景色，深色终端下通常是纯白，比同一行的模型名、cwd、token 数字都亮，形成一条抢眼的竖线阵列。现改为从 `SbColors` 取 `muted`：default 主题为 `Rgb(153, 153, 153)`，其余主题取该主题调色板的 `inactive`（不写死色值），与 `tok:` 数值、提示文字同层级，只承担断句职责。改动仅影响分隔符配色，文本内容、列宽与布局不变。


## v0.6.191 — 2026-10-26

### Features

- **`Skill` 成为一级核心工具，技能触发不再走 `Read`（#730）**：此前技能只能靠模型自己用 `Read` 打开 `SKILL.md` 触发，界面上表现为一次普通文件读取；`/skill-name` 这类显式调用还会由中间件伪造 `Ai[ToolUse: Read]` + `Tool[ToolResult]` 插入历史——对强制校验 thinking 回传的模型来说，这条没有 thinking 的伪工具消息随时会引爆 400。现在新增核心工具 `Skill`（`cc-middlewares/src/tools/skill.rs`），`invoke` 返回技能指令全文与 camelCase 元数据（`commandName` / `status` / `allowedTools` / `instruction`），`tool_use(Skill)` 由模型自己发起、thinking 块自然产出，协议层面天然合法。配套改动：核心工具白名单 11 → 12；技能查找、frontmatter 解析、`$ARGUMENTS` 与 `${CLAUDE_SKILL_DIR}` 插值抽到 `skills/invocation.rs` 由工具与 Slash 共用；`SkillPreloadMiddleware` 改为注入 Human 元指令而非伪造 Ai 消息；`context: fork` 的技能在隔离子代理中执行并等待结果，取消随父调用级联；压缩恢复废弃「扫描技能目录路径」的启发式，改为按工具名精确配对，只恢复最近激活的技能正文。TUI 侧新增专属折叠卡片（默认收成一行 `Successfully loaded skill`，结果行取 `text_soft`、`⎿` 前缀保持 `inactive`，与普通工具块的写法区分开），`Skill` 纳入默认折叠白名单，折叠态高度固定 2 行，避免长正文撑爆视口与高度估算抖动。系统提示词与 `13_skills.md` 同步改为阻塞性调用契约并附正反例。


### Fixes

- **状态栏工具统计里的工具名改用调色板 inactive（#729）：** 工具名不再走默认前景色，改取调色板 `inactive`，与状态栏其他次要信息同层级。

- **传统终端缺字形定向降级（#727）：** 传统 conhost 等缺字形终端上，`❯` 与 `⏵` 定向降级；同批补齐面板箭头、recap 前缀、todo、面板导航与滚动条的缺字降级。


## v0.6.190 — 2026-10-26

### Fixes

- **终端标题帧间隔改为 960ms 并补多路复用器降级（#725）**：此前取 400ms，比参考实现快 2.4 倍，观感接近频闪；现每 960ms 换一帧、一轮 1920ms，与参考实现一致。另补多路复用器降级：检测到 `TMUX` / `STY` 环境变量时标题停在静态首帧、Action Required 也不再逐秒交替——tmux / screen 会转发 OSC 0 标题写，逐帧闪烁会让外层 tab 一起抖；该判定读一次即缓存（环境变量在进程内不变）。

- **最近工具最短可见时长调到 1200ms，图标统一为 `◐`（#723）：** 最短可见时长由 300ms 先调到 800ms、再调到 1200ms，避免最近工具行一闪而过；最近工具图标统一为 `◐`，不再翻成 `✓`。


## v0.6.189 — 2026-10-26

### Fixes

- **终端标题的闪烁符号改为 `◐` / `◑` 两帧交替**：标题栏此前与消息区共用同一套 6 字呼吸字形（`· ✢ * ✶ ✻ ✽`），其中 `✻` 在标题位置看着像一片雪花反复明灭。现为标题单独拆出帧源——`◐`（左半黑）/ `◑`（右半黑）两帧，由单调时钟驱动（`animation_elapsed_ms`）而非 tick 计数，与状态机解耦：换回合、切模式、`reset()` 都不重置相位。消息区 loading 行不受影响，仍走余弦呼吸那套字形。帧位由 `TERMINAL_TITLE_SPINNER_FRAMES` 承担——该常量原先挂着 10 帧盲文（历史呼吸算法的预留帧集），一直没有接入渲染，本次改为承载标题实际使用的两帧。

- **窗口尺寸变化后退出不再残留顶部边框（#718）：** 终端 reflow 会把旧帧重排到受管区域之上，记录的起点不再等于内容真实位置，退出时按旧起点清理会在屏幕顶部留下欢迎卡边框或分隔线。现尺寸变化时打 reflow 标记，退出清理改为从屏幕顶部开始；尺寸未变时保持原清理范围不变。


## v0.6.188 — 2026-10-24

### Features

- **`/gc` 按 size class 分解 allocated（#716）**：`/gc` 此前只报 allocated 总量与一条「已知合计估算」，差额一律归入「未识别」，看不出那些字节是几块大缓冲还是几万个中小对象。现新增 size class 段落：读 jemalloc 的 `arenas.nbins` / `arenas.nlextents` / `arenas.narenas`，逐 class 汇总全部 arena 的 `stats.arenas.<i>.bins.<j>.curregs` 与 `stats.arenas.<i>.lextents.<k>.curlextents`，打印 Top 12 + 其余合计 + 覆盖率校验行（`尺寸 × 存活对象数 = 字节`，占比以 allocated 为分母）。jemalloc 的 `allocated` 本身就是 `Σ curregs×reg_size + Σ curlextents×size`，逐 class 求和恒等于它，因此这张表是**精确分解**而非估算，能覆盖旧估算看不到的 SyntaxSet/ThemeSet、编译正则、tokio/ACP 缓冲等。两个实现要点：large class 的计数节点是 `lextents` 而不是 `large`（后者只有 allocated/nmalloc 等聚合字段，按 `large` 拼键会静默读到 0）；统计路径不许有堆分配——非 Windows 上被统计的分配器就是本进程的全局分配器，用 `format!` 拼约 4000 个 mallctl 键产生的临时 `String` 会立刻进入 arena 记账，实测让覆盖率凭空差 29,696 B（24.6 MB 上 0.12%），改用栈上键缓冲并把本函数的 `Vec` 全部提前到 epoch 快照之前分配后差额归零。尺寸列用精确字节数（`1,280 B`），因为 `fmt_bytes` 会把 1024 B 与 1280 B 都渲染成 `1 KB`。Windows（mimalloc）无对应接口，整段跳过而不打印空表。


## v0.6.187 — 2026-10-24

### Fixes

- **HTTP Hook 连接失败不再拖死主流程**：`execute_http_hook` 原先把配置里的 `timeout`（如 `PermissionRequest` 的 600 秒）直接塞给 `reqwest::Client` 的全局超时，且没有单独的连接超时——审批服务端口未监听时不会立刻 `ECONNREFUSED`，而是挂在 TCP 握手上直到数百秒后才失败，表现为「写文件偶发卡死」。现在把 `connect_timeout` 与业务超时拆开：连接阶段默认 800ms 硬超时（`HTTP_HOOK_CONNECT_TIMEOUT_MS` 可覆盖），只有连接建立后才按配置的超时等待人类决策；新增端点级熔断器（`hooks/http_health.rs`，按 `scheme://host:port` 分桶、进程内共享、300 秒冷却），连接失败或 5xx 时打开熔断，冷却期内该端点的后续 hook 直接 0 延迟放行，不再重复撞墙；请求成功即复位。5xx 视为端点性故障触发熔断，4xx 只记警告（请求/配置层面的确定性错误，重试无益但不代表端点不可达）。

- **菊花动画对齐上游参考实现 2.1.307**：原实现是 16 个盲文字形（`✵✶✷✸✹✺✻✼❃❊…`）按 `tick % 16` 线性步进，帧速直接由渲染帧率决定（帧率一抖旋转就忽快忽慢），字形集也与参考实现对不上。现改为参考实现的算法：字形集换成 `· ✢ * ✶ ✻ ✽`（Ghostty 用 `· ✢ ✳ ✶ ✻ ✻`，规避 `✽` 在该终端的偏移与 `✳` 被判双宽），帧号由**余弦缓动**算出——`round((1 - cos(2π·t/2000)) / 2 · 5)`，2 秒一次往返，两端字形停留更久、中段更快，是一段「呼吸」而非匀速转圈；并且完全由**单调时钟驱动**，跨回合、跨模式切换、`reset()` 都不重置相位，渲染帧率高低不再影响旋转速度。终端标题与消息区底部共用同一帧源；兼容终端的 ASCII 降级表与宽度探测字形表补上 `✢`/`✽`/`✳`。`SpinnerState` 随之删除已无用的 `tick`/`raw_tick` 计数。

## v0.6.186 — 2026-10-23

### Fixes

- **Bash 从等待进入执行时状态行不再整段消失（#706）**：工具块有三个互斥渲染分支（后台运行 / 排队与等待审批 / 执行中），执行中分支原先要求 `elapsed >= 2s`，导致 `Queued → Running` 切换后、2 秒到达前上一分支已退出而本分支尚未进入，状态行整段消失约 2 秒，界面只剩工具头。现改为执行一开始即渲染裸 `Running…` 占住状态行；耗时秒数与 `ctrl+b` 提示仍保持 2 秒后才出现，短命令不因计时刷屏。配套修正渲染线程的跨阈值重建判定——原逻辑只检查缓存里「有没有 Running 行」，裸 `Running…` 出现后该判定恒为真，跨过 2 秒将不再重建、秒数与提示永不出现，改为比对期望的完整状态文本。
- **排队与审批阶段的指示器改回恒亮（#706）**：`Queued` / `AwaitingApproval` 的 `●` 恢复常亮，只有 `Running` 闪烁（800ms 周期不变）。对齐参考实现的 `isQueued` 独立分支设计：排队不是「活跃」，等待语义由同屏 `Waiting…` / `Waiting for permission…` 文案承载；两者都闪会让「在等审批」与「正在执行」无法区分。

## v0.6.185 — 2026-10-23

### Fixes

- **统一未完成工具指示器闪烁频率（#698）**：修复处于 `⎿ Waiting…` 或 `⎿ Waiting for permission…` 等待阶段时 `● Bash` 指示器不闪烁、以及在不同状态间闪烁节奏一快一慢严重视觉错位的问题。`ToolCallStatus::Pending` 与 `Running` 共享 `(tick / 4).is_multiple_of(2)` 呼吸算法（800ms 亮 / 800ms 灭），只要指示器呈灰色未完成状态即全局同频同相位闪烁；打通渲染线程心跳与增量刷新管线，避免无 Running 工具时动画定时器休眠。
- **状态栏无就绪 Agent 时不再显示占位（#696）**：当前工作目录下活跃根会话数为 0 时，状态栏第三行不再显示 `· ← 0 agents`，消除无意义占位并释放状态栏宽度。
- **只读工具纯动作行独立显示时首字母大写（#694）**：无前置思考块的独立只读工具组（如 `Read 1 file`）在消息区独立成行折叠展示时，渲染侧自动将首字母转为大写，消除裸小写开头带来的视觉突兀，同时保持续写场景（`Thought for 3s, read 1 file`）的小写格式不变。
- **中断结果行移除重复 ✗ 符号并修正文案大小写（#692）**：工具被用户中断后，结果行不再同时展示红 `●` 与 `✗` 重复失败符号，避免相邻折角视觉拥挤；文案统一为首字母大写的 `Interrupted by user`。

## v0.6.184 — 2026-10-23

### Features

- **Bash 实时输出 L3（#675）**：前台命令首次输出立即采样，后续每秒最多一次，并补发静默前被节流的尾部。stdout/stderr 共用 64 KiB 展示缓存，运行两秒后显示最后五个视觉行、剩余行数、耗时、显式 timeout 与字节数，详细模式展开保留尾部；复用完成态 ANSI、URL、JSON 与折行规则。新增 `config.tool_output_streaming`（默认 `true`，支持项目配置覆盖），关闭后保留排队、审批与运行阶段。完成、取消和后台移交清理展示缓存及定时器，主/子 Agent 按调用来源隔离；增量输出不写模型历史，完整最终结果与磁盘输出保持原有语义，print/stdio 忽略展示事件。

### Fixes

- **Bash 排队与审批 L2（#675）**：工具审批前先显示 `Waiting…`，人工审批按调用 ID 精确显示 `Waiting for permission…`。取消或拒绝直接闭合工具块，并发结果保持原始调用顺序；同批排队与开始事件只发布最终阶段。增量状态不写入模型历史，print 与 stdio 忽略排队事件，Write 快照仍在批准后的 ToolStart 采集。

## v0.6.182 — 2026-10-22

### Fixes

- **OSC 8 注入改到输出层，修掉「链接后面整行文字不落笔」（#671 真根因）**：`ratatui` 的 `Buffer::diff` 用 `symbol.width()` 判断一个 cell 占几列，并把后续 `width - 1` 个 cell 从差分里跳过不画。v0.6.178 把 `ESC]8;;URL BEL 文字 ESC]8;;BEL` 整段塞进 `Cell` symbol，而序列载荷（URL）是可打印字符——`width()` 因此等于 URL 长度，链接后面几十个 cell 被整段跳过。线上表现：URL 只剩首字母（`origin h`），紧随其后的文字错位或残留上一帧内容。现改为 buffer 只存纯文本，超链接在 `WidthSafeBackend` 写字节时按坐标查表包裹（`terminal_backend/hyperlink.rs`，线程局部、每帧重置）；附回归测试锁定「buffer 内不得出现转义序列」与「链接后面的 cell 必须照常落笔」。
- **工具结果与 `!` 命令输出里的 URL 变成真超链接（#671 补全）**：v0.6.178 只给消息区的 Markdown 链接（`[文字](url)`）注入了 OSC 8，工具结果、`!` 命令输出、以及没有显示文字而退化成纯 URL 的链接仍是纯文本——终端不知道它是链接，悬停无下划线提示、Ctrl/Cmd+点击 无反应，鼠标单击也不会打开浏览器。同时这批 URL 被硬塞了 ANSI Cyan + 下划线，色号与修饰都与参考实现的 `createHyperlink`（`chalk.blue` + OSC 8、不加下划线）对不上。现在只在工具结果与 `!` 命令输出这两种消息里扫 `http(s)://` 并登记链接命中区（AI 正文、代码块与用户输入一律不参与，与参考实现的 `OutputLine` 口径一致），OSC 8 与点击命中共用同一份数据；`style_urls()` 随之删除，URL 改用亮蓝（`38;5;12`，不加人工下划线；参考实现源码为 `chalk.blue`=SGR 34，实测该终端下 34 偏深，12 号槽才与参考实现观感一致），悬停样式交给终端。识别口径不变（`find_url_ranges`，与参考实现 `OutputLine.tsx::URL_IN_JSON` 同源）。
- **OSC 8 启用条件不再借道 ConPTY 悬停能力**：原门控用 `conpty::hover_available()`——它衡量的是「宿主是否上报 ConPTY 鼠标悬停事件」，与「终端是否支持 OSC 8」并不等价，VS Code 集成终端、tmux、SSH 远端等会被判 false，于是连正文里的 Markdown 链接也点不动。改为默认开启，仅 `DISABLE_HYPERLINKS` 显式关闭；不认 OSC 8 的终端会丢弃该序列。

## v0.6.181 — 2026-10-22

### Fixes

- **运行中 Bash 的计时与指示器不再被事件流饿死（#683）**：长时间运行且期间无输出的命令，`Running… (Xs)` 秒数会停在某个值不再增长，块首 `●` 动画同时冻结，只有按 `Ctrl+O` 这类改变渲染键的操作才让它跳一次。根因是渲染线程每轮循环都重新创建 200ms 的 `sleep`：只要事件间隔短于 200ms（流式输出、每帧视口上报），sleep 就在到期前被 `rx.recv()` 抢先并丢弃，tick 一次都执行不到；而 `rebuild` 补不上这个洞——渲染键 = `content_hash ⊕ detail/diff 标志`，不含流逝时间，内容不变时直接复用旧行。现改为跨事件单调推进的 `tick_deadline` + `sleep_until`，`select!` 加 `biased` 保证 deadline 到期时 tick 分支优先被选中；`live` 转 false 时重置 deadline，避免积压后连发。新增回归用例 `test_worker_tick_not_starved_by_viewport_flood`，在 50ms 间隔的视口事件下断言秒数持续刷新。
- **发版重跑时 tag 存在性改走远程判断（#682）**：重跑 release 流程时不再用本地状态判断 `npm-v*` tag 是否已存在，改查远程，避免本地残缺状态误判导致重复打 tag 或漏发。

## v0.6.180 — 2026-10-22

### Fixes

- **Bash 执行状态 L1（#675）**：工具块使用显式执行阶段，空输出完成后显示 `Done`（详细模式为 `(No output)`），不再保留运行指示。显式 timeout 以 `Running… (Ns · timeout Nm)` 展示，并在完成结果底部保留尾注；后台化提示使用悬挂缩进，子 Agent 不显示该快捷键。历史恢复一律为完成态。
- **npm 发布校验等待 registry 异步处理（#680）**：v0.6.179 的发布在校验环节因 registry 尚未同步完成而中断；现发布校验改为等待 registry 异步处理完成后再确认结果。

## v0.6.179 — 2026-10-22

### Changed

- **npm 二进制改由平台可选依赖分发，去掉安装脚本（#678）**：主包 `@cc-claw/code` 不再在安装期执行脚本下载二进制。二进制拆成五个平台包（`@cc-claw/code-win32-x64`、`@cc-claw/code-darwin-x64`、`@cc-claw/code-darwin-arm64`、`@cc-claw/code-linux-x64`、`@cc-claw/code-linux-arm64`），经主包 `optionalDependencies` 引用，npm 按宿主 `os`/`cpu` 只装对应一个；`bin/cc-code` 启动器从平台包内定位并拉起二进制。安装过程除 npm registry 外不访问网络，也不执行任何安装脚本。

## v0.6.178 — 2026-10-22

### Features

- **消息区 Markdown 链接输出 OSC 8 终端超链接（#671）**：此前消息里的链接只能看到纯文本 URL（或带下划线的链接文字），在支持 OSC 8 的终端（Windows Terminal、iTerm2、WezTerm、kitty 等）里**点不动**——悬停无链接提示、Ctrl/Cmd+点击 无反应、右键菜单没有「打开链接」，只能手工复制 URL。根因是终端本身不知道哪段文字是链接：缺少 OSC 8 转义序列（Markdown 层早已产出 `LinkHit` 命中区，鼠标点击本就能打开，但终端侧无从得知）。现按 Codex CLI 的 `terminal_hyperlinks` 思路落地：转义序列**只注入 `Cell` symbol**，不参与任何布局或折行计算，注入点在 `Paragraph` 渲染进 Frame buffer 之后。新增 `cc-tui/src/ui/osc8.rs` 负责 grapheme 命中区→显示列换算（全角字符占两列）、逐 cell 包裹，以及 URL 控制字符剥离（否则含 `\x07` 的 URL 能提前终止序列并注入任意终端指令）；`message_area` 的 `ViewportClip` 增加 `link_rows`，在 cache 读锁内一次算好视口内的「行偏移 + 列区间」，输出层只做坐标平移。仅在终端能吃 VT 序列时启用，否则保留纯文本 URL，不把裸转义序列画到屏幕上。

### Fixes

- **宽度适配后端不再把终端转义序列当作字形测量（#671）**：本项目输出层的 `WidthSafeBackend` 会把非 ASCII 字形拿去探针**实测列宽**并在不符时降级替换——这是 Codex CLI 没有的环节。OSC 8 序列若流到这里会被当成宽字符测量，导致链接失效且整行错位。此前只靠各探针自觉（Windows 探针见控制字符返回 `None`），而探针替身与未来新增的探针并不保证如此，实测确实会去测量。现改为**适配器层强制守卫**：含控制字符的 symbol 一律原样输出，不再依赖下游探针。附带回归测试 `test_width_safe_backend_passes_osc8_symbols_untouched`，同时断言转义序列不会进入列宽探测。

---

## v0.6.177 — 2026-10-22

### Fixes

- **`.md` 文件在 Write/Edit 预览中不再染色（#669）**：此前 `.md` 内容会按 Markdown 语法着色，标题与粗体出现明显颜色；而 参考实现 对同类文件没有任何可见着色——它虽然把 `md` 识别为 markdown，但 highlight.js 对 Markdown 只产出 `section` / `strong` scope，参考实现的三套主题 scope 表均未映射这两个键，颜色回退到默认前景色，`.md` 与 `.txt` 的输出逐字节相同。现从 `EXTENSION_LANGS` 移除 `md` / `markdown` / `mdown` / `mkdn`，`.md` 按未识别语言回退纯文本，同时作用于 Write 新建预览与 Edit diff。新增回归测试 `test_render_new_file_code_md_falls_back_to_plain_text`，并把 `test_detect_language_by_extension` 的 `.md` 断言改为 `None`；同步更正 `code-highlight.md` 的语言识别规则与 2026-10-20 审计报告中的旧结论。

---

## v0.6.176 — 2026-10-22

### UI / Style

- **Markdown 渲染全面对齐参考实现（#666）**：此前 Markdown 的标题配色、列表编号、引用条、分隔线、行内代码与表格框线均与 参考实现 有肉眼可见的差异，同一条回复在两边长得不像。现逐项对齐：① 标题 H1 为 `BOLD|ITALIC|UNDERLINED`、H2 及以下仅 `BOLD`，且**不再带前景色**；② 无序列表统一 `- `，有序列表按嵌套深度在「数字 / 字母 / 罗马数字」间切换；③ 引用块 `▎` 用 DIM、正文用 ITALIC，行首空格不带样式；④ 分隔线渲染为 `---` 且无颜色，删除线关闭；⑤ 行内代码改用 `Theme::permission()`（dark 下 `#B1B9F9`）作前景色；⑥ 链接在没有 OSC 8 支持时显示纯 URL 且不带样式，`mailto:` 显示为邮箱地址；图片输出其 URL。

- **表格对齐参考实现 `MarkdownTable` 框线表（#666）**：新增 `MIN_COLUMN_WIDTH=3`、`SAFETY_MARGIN=4`、`MAX_ROW_LINES=4` 三项约束，列宽由「最长单词宽（下限）/ 整格内容宽（理想）」计算后再分配，表头居中并在**每行之间**补齐 `├─┼─┤` 分隔线；单元格内折行按 grapheme 逐个保留行内样式，断点语义对齐 `wrap-ansi` 的 hard 折行。内容超出行数上限或可用宽度不足时回退为纵向键值渲染，避免窄终端下把表格挤成乱码。

### Tests

- **新增 Markdown 渲染对拍基线与 126 例金标准（#666）**：新增 `cc-widgets/tests/cc_markdown_parity.rs` 与 `fixtures/cc_markdown_golden.json`，逐 grapheme 比对纯文本与归一化样式标签（`b/i/u/d/s` 与 `#rrggbb`），用同一套用例验证本项目与 参考实现 的表现一致；14 项已知偏离单独登记，并额外校验「实义字符一致」与「行宽不超过渲染宽度」两条不变式。同时新增 `examples/md_dump.rs` 与 `docs/markdown-verify.md` 便于人工比对。

### Refactor

- **Markdown 解析入口与主题接口调整（#666）**：`parse_markdown_with_options` 增加 `hyperlinks` 开关，解析选项收窄为 `ENABLE_TABLES | ENABLE_TASKLISTS`，避免开启 `Options::all()` 后 math、footnote 内容被静默丢弃；`Theme` 新增 `permission()`（含默认实现），`CustomTheme` 相应新增 `permission` 字段。同时修复嵌套行内样式的 `inline_style_stack` 还原问题。

---

## v0.6.175 — 2026-10-22

### UI / Style

- **统一 Bash 及工具输出折叠截断提示为 `… +N lines (ctrl+o to expand)`（#661）**：此前 TUI 中工具结果截断存在两套不一致风格——diff 与新建文件预览使用 `… +N lines (ctrl+o to expand)`，而 Bash 工具结果、用户 `!` 本机命令输出以及错误摘要行显示为 `... (N more lines) (ctrl+o to expand)`。现抽象统一的 `format_expand_hint` 辅助函数，将所有截断提示统一为 `… +N lines (ctrl+o to expand)` 风格，包含单复数行支持（单数 `… +1 line`）与单行折行超额截断格式（`… (ctrl+o to expand)`）。

### Fixes

- **彻底移除浮层对视口高度的干扰，消除留白与全屏误切（#659）**：PR #658 试图通过 `total`/`persistent` 拆分缓解输入 `/` 后删除导致的视口留白，但 `frame_rows`（含浮层）仍会击穿终端高度（`frame_rows >= size.height`），在标准 24 行终端下将视口永久锁死全屏并造成大面积空白；且终端原生滚屏不可逆，视口收缩后屏底留白。现彻底重构：临时浮层（命令提示与 @ 文件提及）天然属于覆盖在输入框上方已有空间之上的 Overlay，且内部具备 `available` 空间自适应逻辑，不计入持久视口 `required_rows`，恢复单调递增视口判定，杜绝了抖动、留白和意外全屏锁死。

---

## v0.6.174 — 2026-10-22

### Fixes

- **输入 `/` 触发命令提示后删除，视口底部留白（#658）**：紧凑启动（growing）模式下，输入 `/` 会把命令候选浮层高度并入 `required_rows`，`ViewportState::prepare()` 的 `allocated_rows` 单调递增记住了这个高度；删除 `/` 后浮层消失、内容高度回落，但 `allocated_rows` 不收缩，多出的行全部分给消息区，底部成片空白。现把 `required_rows()` 拆成 `total`（含浮层，决定当帧视口面积）与 `persistent`（不含浮层，决定 `allocated_rows` 的持久记忆），新增 `ViewportState::prepare_persistent()`——浮层贡献只影响当帧 `area`，不再被持久记忆，浮层消失后视口高度正确回落。`prepare()` 保留原签名并委托给新方法，既有调用方与测试不变。附带回归测试 `test_hint_popup_expand_then_dismiss_leaves_no_blank_gap`。

- **Write 文件内容预览恢复（#654）**：修复文件新建、覆盖成功后只有结果行而无内容预览，以及追加预览重复内容的问题。旧内容改为在执行侧审批通过后、发出 `ToolStart` 前采集，经 ACP 元数据传给 TUI，主、子 Agent 与 StateSnapshot 重建共同使用，避免异步队列导致界面读到写入后的文件。工具入参、模型历史和真实写入行为保持原样，同内容仍不展示空 diff；不超过 500,000 字节的普通 UTF-8 旧文件参与真实 diff，其余沿用内容预览回退。快照仍是进程内有界缓存，不跨进程持久化。

---

## v0.6.173 — 2026-10-21

### Fixes

- **URL 链接背景与状态栏模型名对齐（PR #656）**：工具结果和 `!` 输出的 URL 显式使用终端默认背景，避免继承消息区域背景后，同为 ANSI Cyan 的链接与状态栏模型名出现可见色差；下划线和链接识别保持原样。

---

## v0.6.172 — 2026-10-21

### Features

- **欢迎卡显示模型档位与版本更新提示（#653）**：空会话首屏此前只有「CC Code  v<版本>」一行标题、当前目录一行和开始提示，用户看不出当前跑的是哪个模型、哪一档推理强度，也不知道手上这份二进制是不是最新。现补齐两处：① 标题拆成品牌名 ACCENT + BOLD、版本号 MUTED 两段，版本号按剩余宽度收口而品牌名永不截断；② 新增 `model · (effort effort)` 副标题，模型名取 `services.model_name`（`/model` 切换后同步更新）、档位取配置 `thinking.effort`，任一项缺失或未配 Provider 时整行省略——不编造默认档位。③ 探测到新版本时，用 WARNING `Update available! <当前> → <最新>` + MUTED `To update, run: cc-code update` 两行**替换**原来的开始提示。新增 `cc-tui/src/app/update_check.rs`：启动后在后台查一次 GitHub release 列表（只认 `npm-v*` tag，跳过 prerelease，按语义版本取最大值而非取列表第一条），整个请求压在 3s 超时内，结果经 oneshot 回传、事件循环 `poll_update_check()` 收取，渲染路径只读缓存、永不等待网络；任何失败（无网、限流、JSON 变体）都只记 `debug` 日志并保持正常欢迎页。每个进程只查一次，`CC_CODE_DISABLE_UPDATE_CHECK=1`（或 `CCCODE_DISABLE_UPDATE_CHECK`）可关闭；`cargo test` 下自动禁用，不产生真实请求。

### Fixes

- **空会话首屏不再显示无意义的 Cache/MEM 指标（#653）**：状态栏第三行在还没有任何 LLM 响应时一直挂着 `Cache - · MEM 19MB`——此时 Cache 必然是命中不了的占位符，MEM 也只是空转进程的基线值，两个数字既不提供信息，又把权限模式与快捷键提示挤到一边。现给这块内容加上「已有消息」判定：复用消息区欢迎卡的既有口径（`current_view_messages()` 为空即视为未开始），而不用 `session_start_time`——后者只在首条消息发出时置位，会把恢复历史会话和聚焦子 Agent 视口误判成「未开始」。隐藏仅限这两项，同一行的权限模式、后台任务、重试、MCP、LSP 与快捷键提示不受影响。

### UI

- **欢迎卡边框在中英文下严格闭合，高度恒为 7 行**：更新提示是**替换**而非追加开始提示——卡片内高由吉祥物的 5 行决定，开始提示占 1 行、更新提示占 2 行，正好补满那 1 行空位，因此启动占用不随「是否有更新」变化；无 Provider 时省略副标题、同时补上 `/login` 引导，两项抵消。同步更新 `TUI-STYLE.md` 的欢迎卡规格（新增「模型与档位」「更新提示」两行说明与高度不变量）。

---

## v0.6.171 — 2026-10-21

### Features

- **紧凑启动与随内容增长的终端视口（#652）**：终端此前一启动就占满整屏，空会话下方大片留白。现改为从 shell 输出下方紧凑启动，随输入、回复与面板按实际视觉行数增长，长满宿主高度后才锁定全屏：新增 `terminal_backend/viewport.rs` 与 `main.rs` 的增长起点、必要滚屏、单向全屏锁定与退出区域清理（同步输出切屏与首帧，避免切屏闪烁与退出残留）；`ui/main_ui/viewport_layout.rs` 统一内容与底部高度测量，`ui/render_thread.rs` 增加宽度重排完成通知；`ui/welcome.rs` 与 `message_area.rs` 渲染紧凑吉祥物欢迎卡作为纯 UI 前缀参与滚动，并在首条用户消息前保留一行空白；`app/text_selection.rs`、`event/mod.rs`、`main.rs` 修正非零视口起点及欢迎前缀下的复制、链接与高亮坐标；`app/panel_memory.rs` 恢复外部编辑器挂起前的终端模式，`terminal_backend/compatible.rs` 把清理范围限制为应用自己拥有的行。视口阶段只属于本次终端运行——折叠、新建会话和放大窗口都保留已占用高度与全屏锁定。

---

## v0.6.170 — 2026-10-21

### Fixes

- **工具结果与 `!` 命令输出里的 URL 链接色定稿为 ANSI Cyan（#649）**：此前裸 URL 用 `theme::cur().ide`（深色 `#4782C8`），随 `/theme` 切换漂移，且与正文 `text_soft` 明度接近，扫读时难以快速定位。现 `message_render/mod.rs::style_urls()` 固定用 `Color::Cyan` + 下划线，不随主题切换，与状态栏模型名 / 分支名同一口径。覆盖两个调用点：`format_prefixed_text()`（Bash / Read / Grep / Glob 等所有走 `⎿` 前缀的工具结果行）与 `format_shell_output_lines()`（用户 `!命令` 输出）。识别口径对齐参考实现 `OutputLine.tsx::URL_IN_JSON`，额外切掉句末 `)` `]` `}` `,` `;` `.` `:`；仍非 OSC 8 真超链接（ratatui cell 模型塞不了转义序列，`sanitize_display_text()` 会剥 `\x1b`），点击由终端自身 URL 识别提供。注意与 Markdown 链接区分：AI 回复正文里的 `[text](url)` 走 `theme.link()` = SAGE `#4EBA65`，不受本改动影响。

---

## v0.6.169 — 2026-10-21

### Features

- **长会话详情按视口渲染（#629）**：新增 `config.detail_render_strategy` 与 `/config`「详情渲染」选项，支持 auto/cache/virtual，保留 cache 兼容路径。auto 在估算详情达到 30 万行或成品达到 64 MiB 时升档；virtual 使用全局高度索引和逻辑内容锚点，只发布当前消息窗口，并将两种模式的离屏成品共用 16 MiB LRU 预算。跨窗口选区按源消息/行/字素导出，复制不阻塞输入；宽度、主题、历史切换立即使旧选区失效。修复 Resize 合并误吞后继控制事件及旧窗口回写滚动位置的竞态。该预算不覆盖源 VM、单条可见巨型消息、剪贴板或进程 RSS；单条消息内切片仍属 #627 边界。

---

## v0.6.168 — 2026-10-20

### Features

- **Bash 输出 JSON 逐行美化（OutputLine 装饰器，对齐参考实现 `OutputLine`）**：新增 `cc-tui/src/ui/message_render/decorators/output_line.rs`，Bash / MCP 工具结果统一过这一层：逐行尝试 JSON 美化——单行 JSON 展开为 2 空格缩进；带精度守卫（紧凑重序列化与原文去空白后不一致即放弃美化，避免大整数被降级、`1.10` 被改写等伪造输出）；顶层非 `{` / `[` 的行走快速路径跳过解析；整段超过 10,000 字符跳过美化。折行与截断口径同步统一：按显示宽度预折行、每行 `trimEnd`、折叠态只显示前 3 行 + `… +N lines (ctrl+o to expand)`。

### Fixes

- **diff 删除行三档配色、工具路径按参考实现显示、状态栏 Edit 命名**：diff 删除行改为三档深浅配色区分删除强度；工具调用中的文件路径按参考实现口径显示；状态栏把 Edit 操作显示为 `Edit`，不再误写为 `Update`。

---

## v0.6.167 — 2026-10-20

### UI

- **工具结果与 `!` 命令输出中的 URL 以链接色 + 下划线呈现**：在纯文本里识别 `http://` / `https://` 起头的 URL（手写前缀扫描，不引正则；句末的 `)` / `]` / `}` 等标点自动切除），着色在 span 阶段完成，与 JSON 美化、截断共享同一份文本口径。`!` shell 命令输出先按 ANSI 切段保留命令自带着色，再逐段挑出 URL 上链接色（`cc-tui/src/ui/message_render/mod.rs` 的 `find_url_ranges` / `style_urls`）。这不是 OSC 8 真超链接（ratatui cell 模型不支持），点击仍由终端自身的 URL 识别提供。

---

## v0.6.166 — 2026-10-20

### Performance

- **Ctrl+O 反复切换不再全量重渲染（#626，PR #631）**：此前 ToggleDetail 会清空全部消息的渲染哈希并对整段历史重渲染、重折行，270 条消息的会话单次切换约 6.9 秒、10,000 条消息约 239 秒（debug 实测）。现渲染线程引入三件套：①**渲染键**——内容哈希只与真正影响该消息渲染的维度（detail / diff 标志且仅当该消息类型对该维度敏感时）合成键，未变的维度切换直接复用已渲染行；②**双变体缓存**——每条消息同时保留展开 / 折叠两份渲染结果，切换时整表交换；③**分段 wrap 缓存**——折行结果按消息分段缓存（段键含逐行 epoch，指示器秒数、spinner 动画等行内容变更会使对应段失效），流式输出时只有尾段重折。实测：270 条消息热切换约 33ms、10,000 条消息热切换 1.38 秒；执行期（流式尾巴 + 运行中工具）反复切换与从零渲染逐行一致，有专门回归测试锁定（含合并前的两处回归修复：分段越界 panic、指示器行旧 wrap 复用）。

### Features

- **diff 与 markdown 渲染对齐参考实现（PR #638）**：diff 渲染新增逐行语法高亮（syntect；语法集换用 bat 的 two_face 集合，语言覆盖 75 → 220；新增 Monokai Extended dark / light 主题对齐参考实现 diff 配色），删除行配三档底色与词级高亮；markdown 块间空行改为只来自源文本（块级元素不再无条件补空行），收敛全量重建入口。配套领域文档与审计台账见 `docs/2026-10-20-diff-highlight-alignment-audit.md`。
- **候选浮层运行中交互对齐参考实现 useTypeahead（Agent 运行时浮层可操作）**：此前 Agent 运行中（loading）时斜杠命令/Skills 候选浮层只渲染不响应——`↑`/`↓`/`Tab` 被 `!loading` 守卫挡掉，「看得到列表却选不动」。现对齐参考实现 `useTypeahead.tsx` 语义：`↑`/`↓`/`Tab` 在候选存在时即可导航（不再按 loading 分流，`Tab` 同时避免运行中落入通用分支插入字面 Tab 字符）；`Enter` 仅在用户已通过 Tab/↑/↓ 明确选中候选时执行补全（只改输入框文本不提交），未选中时保持既有语义走 `handle_busy_input` 入队；`Esc` 分层关闭——先关候选浮层（不中断 Agent，`@` 提及弹窗关闭优先级同步前移与渲染一致），再按一次才中断运行，关闭时记录 `hint_dismissed_for` 抑制位，输入文本不变不再弹、编辑后自动恢复；`↓` 优先级调整为候选浮层导航 > 后台 shell 入口聚焦 > @ 提及导航 > 滚动消息区，解决「有后台 shell + 输入 `/xxx` 时浮层选不动」。涉及 `cc-tui/src/event/keyboard/normal_keys.rs`、`cc-tui/src/app/hint_ops.rs`、`ui_state.rs`（新增 `hint_dismissed_for`）。
- **「立即补充」（steer）遇前台命令 2 秒宽限期后自动转后台**：此前前台 Bash 命令阻塞时 steering 注入永远轮不到（只在本轮 LLM 调用前 drain）。现点「立即补充」时若恰有一条前台命令在跑，先登记 2 秒宽限期（`STEER_FOREGROUND_GRACE`，短命令如 `ls`/`git status` 自行结束即收口）；宽限期到仍在前台则自动移交后台（等价替用户按 `Ctrl+B`）并提示「前台命令已转入后台，补充信息将立即生效」（locale `queue-steer-backgrounded`）；多条前台并行不自动选择，与 `Ctrl+B` 行为一致；重复点不重置计时器。涉及 `cc-tui/src/app/shell_command.rs`、`queued_messages.rs`、`ui_state.rs`（新增 `SteerForegroundGrace`）。

### UI

- **状态栏权限模式标签增加 `⏵⏵` 前缀符号**：对齐参考实现 `PermissionMode.ts` 的 symbol 字段，`auto`/`bypass` 标签前显示 `⏵⏵`（`cc-tui/src/ui/main_ui/status_bar.rs`）。
- **状态栏行首缩进与工具段截断收敛**，抽屉未选中行配色对齐提示行。

### Fixes

- **Glob 遍历禁用符号链接跟随并加安全上限（PR #636）**：文件遍历此前 `follow_links(true)`，在 `/proc`、`/sys` 等虚拟文件系统上会因符号链接指数级膨胀；现禁止跟随符号链接、跳过虚拟文件系统根目录，并加遍历条目数（500,000）与时长（10 秒）上限，超限返回已收集结果并标记截断。
- **主题切换后全量重建并推送提示**：切换主题后消息区按新调色板全量重建（不再残留旧主题颜色），并弹出切换提示。
- **抽屉导航不再改写输入框**：主会话抽屉导航时输入框压暗为定稿行为，子视口内例外；子 Agent 视图内忽略 BackTab 切换；**后台任务面板只列后台 shell**，不再重复展示子 Agent 与前台命令。

---

## v0.6.165 — 2026-10-20

### Fixes

- **`cc-code update` 恒定报安装脚本 SHA256 mismatch，升级通道被永久堵死（#632）**：update 流程从浮动的 `main` 分支下载 `scripts/install.sh`，但期望的 SHA256 是编译期硬编码常量（`cc-tui/src/update.rs`）。`scripts/install.sh` 在 `main` 上任何一次改动都会让所有已发布版本的校验失败，且提示文案误报为「脚本可能被篡改」。现令下载地址与校验值同源：`cc-tui/build.rs` 从 HEAD 提交的 blob 原文计算 SHA256（避开 CRLF checkout 差异），并把同一 commit sha 注入为 `CC_INSTALL_SCRIPT_REF`，`update.rs` 据此拼出 `raw.githubusercontent.com/cc-claws/cc-code/<commit>/scripts/install.sh`，`install.ps1` 同步钉到同一 commit。已发布版本各自拉取自己构建时那个提交的脚本副本，脚本后续演进不再影响升级通道；`UPDATE THIS when scripts/install.sh changes` 的人工约束随之移除。无 git 环境（源码包）回退到 `main` 并输出构建警告。注意：本次修复之前发布的旧版本内置旧哈希，需手动执行一次安装脚本才能升到本版本。

---

## v0.6.164 — 2026-10-19

### Fixes

- **tmux 内复制改走 OSC 52 直写 client tty（#624，PR #625）**：tmux 环境下原复制路径依赖外部剪贴板命令 / tmux 缓冲区中转，复制经常失效。现检测到 tmux 时直接向客户端 tty 写 OSC 52 转义序列，由终端模拟器本体设置系统剪贴板，绕开 tmux 的中转限制；附真实 tmux 会话的端到端传输测试锁定该路径。

---

## v0.6.163 — 2026-10-19

### Fixes

- **jemalloc 启动配置从未生效（#622，PR #623）**：`alloc_config.rs` 通过环境变量设置的是 `MALLOC_CONF`，但 tikv-jemalloc 根本不读这个名字——它只认 `_RJEM_MALLOC_CONF` 环境变量或静态符号 `_rjem_malloc_conf`，此前所有分配器调优（decay、后台线程等）一直在空转。现改为在二进制内导出静态 `_rjem_malloc_conf` 配置符号；发布版二进制已实测验证调优真正生效（以 `stats_print` 运行可见配置被读取）。
- **ripgrep 包内二进制永不落地（#620，PR #621）**：安装脚本解压 ripgrep 的 tar.gz 时失败，导致发布包内的 `bin/rg` 缺失、依赖 rg 的功能不可用；现修正解压路径处理，rg 随安装正确落地。

---

## v0.6.162 — 2026-10-19

### Fixes

- **普通模式下 Bash 单行超长 JSON 截断失效刷屏，及 WebSearch 详细模式长参数展开修复（#618）**：
  1. **按折行视觉行截断工具输出**：此前普通模式（非详细模式）下工具输出的 3 行截断判定（`max_lines = 3`）在折行前按 `\n` 换行符计算逻辑行。当 Bash 输出单行无换行的巨型 JSON 时，因逻辑行数仅为 1 行而绕过截断，并在推入渲染区时被终端宽度硬折为上百行视觉行导致刷屏。现重构输出流渲染为 `push_visual_capped_output`，统一在折行后按累计视觉行数配额精确截断（严格限制 ≤3 视觉行），并自适应显示 `... (ctrl+o to expand)` 或 `... (N more lines) (ctrl+o to expand)`。本地 `!` shell 命令同步采用该视觉行截断机制。
  2. **解除 WebSearch / WebFetch 参数的过早硬截断**：此前 `WebSearch`（`query`）和 `WebFetch`（`url`）在消息入队摘要时被硬编码 `truncate(s, 60)` 切成带 `...` 的残串，导致用户在按 `Ctrl+O` 开启详细模式时下游无法还原完整参数折行展示。现将入队字符上限放宽到与 `Bash` 一致的防御上限 `TOOL_ARGS_MAX_CHARS = 4000`，由下游渲染层自适应终端列宽做单行截断（普通模式）或完整折行展开（详细模式）。

---

## v0.6.161 — 2026-10-19

### Refactor

- **面板/弹窗光标指示符与配色统一（#615）**：`TUI-STYLE.md:355` 早已约定「面板/弹窗选中行统一 `❯` + THINKING 色」，但代码里 16 处各自手写 `"❯"` / `"❯ "` / `"\u{276f}"` 三套字面量，配色也混用 `selected_fg` / `claude` / `thinking`，改一次光标样式只能逐文件搜索替换，且容易写成新的转义形式。现 `cc-tui/src/ui/theme/mod.rs` 提供唯一入口 `SYMBOL_CURSOR` / `SYMBOL_CURSOR_SPACED` / `cursor_style()`（THINKING 色）并附契约测试，agent、cron、hooks、login、mcp、memory、model、theme、command_palette、thread_browser 面板与 ask_user、hitl_content、hints、setup_wizard、rewind 弹窗及 at_mention 下拉全部改用该入口。真实变色仅两处：会话浏览器光标 `selected_fg` → THINKING、回滚弹窗光标 `claude` → THINKING，其余为等价替换（符号仍为 `❯`、宽度仍 2 列，布局与键位不变）。输入框提示符、UserBubble 消息前缀、sticky header 装饰前缀语义不同，刻意保留原样。

---

## v0.6.160 — 2026-10-19

### Fixes

- **后台子 Agent 运行中完成时，同一份结果被重复投递给模型（#613）**：后台任务在主 Agent 本轮尚未结束时完成，完整 output 会经两条通道各进一次上下文——`drain_notifications` 以 `BaseMessage::human(result.to_notification())` 写入 history（`cc-agent/src/agent/executor/final_answer.rs`），自动续接再由 `inject_bg_result_messages` 注入合成的 `AgentResult` tool_use + tool_result（`cc-acp/src/session/executor.rs`）。两份文本同源逐字相同，模型在同一段对话里看到两遍，续接轮退化为复述上一条回答（实测会话 messages 109 → 113，续接轮回复即「已在上一条消息中完整给出」）。现 `inject_bg_result_messages` 在注入前按 `[Background task {short_id} ` 前缀（与 `to_notification()` 同源的 8 位 id，`completed` / `failed` 共用）在 history 中判重，命中即跳过该条合成注入；全部命中时不再追加空的 AI 工具调用消息。三种时序均正确：工具步骤后 drain（history 已有 → 跳过）、final answer 后 drain（history 已有 → 跳过，续接轮仍能在 history 中看到）、`Done` 之后完成（history 无 → 正常注入且仅一次）。新增 3 个单测覆盖全量跳过、部分跳过与失败通知判重。

---

## v0.6.159 — 2026-10-19

### Fixes

- **取消 Spinner 动词的强制中文多语言分流，统一使用英文动词（#611）**：此前 Spinner 动词按界面语言强制切到机翻中文列表 `ZH_VERBS`，导致出现如“漂移中”、“光合中”、“编舞中”等生硬突兀的直译词。现将 `DEFAULT_VERBS` 与 `verbs_for_lang` 统一指向原版英文趣味动词列表 `EN_VERBS`（如 `Thinking…`、`Drifting…` 等），不再按语言分流；单测同步对齐。

---

## v0.6.158 — 2026-10-18

### Fixes

- **macOS bash 用户装完命令找不到（#585，PR #606）**：`scripts/install.sh` 把 PATH 一律写进 `.bashrc`，但 macOS 的登录 shell 读的是 `.bash_profile`，bash 用户安装后新开终端仍然没有 `cc-code`。现按平台与 shell 类型选择正确的 rc 文件写入。
- **从外部编辑器返回后 TUI 残缺（#587，PR #605）**：在外部编辑器（如 `$EDITOR`）里编辑输入返回后，终端画面残缺错位；现返回时强制清屏并全量重绘一帧。

---

## v0.6.157 — 2026-10-18

### Features

- **`/theme` 新增 `auto`，按终端颜色能力与背景明暗自动选主题（#604）**：此前 `/theme` 只能显式选一套配色——Apple Terminal 这类只有 16/256 色的终端一旦选中 `light` / `dark`（24-bit 真彩色调色板）就会退化，而切系统深浅色或换终端跑同一份配置时还得手改 `settings.json`。现 `theme = "auto"` 由新模块 `cc-tui/src/terminal_theme/` 两级判定：① **颜色能力**——`TERM_PROGRAM=Apple_Terminal` 记为 `Ansi`，其余记为 `TrueColor`；② **背景明暗**——先发 OSC 11 查询（`\x1b]11;?\x07`），按回复的 sRGB 相对亮度判明暗（阈值 0.5，接受 8/16 bit 分量与 BEL / ST 两种终止符），终端不应答时 macOS 退回系统外观（`defaults read -g AppleInterfaceStyle`，键不存在即浅色），其余平台按深色兜底。两维组合映射到既有的 `light-ansi` / `dark-ansi` / `light` / `dark` 四套主题，`default` 与 daltonized 偏好不参与自动选择。判定结果缓存进 `OnceLock`（`theme::cur()` 在渲染热路径上，子进程探测最多发生一次）；OSC 往返在 `enable_raw_mode()` 之后、`EventReader::start()` 之前由 `terminal_theme::preload()` 完成（回复从 stdin 原始字节读入，事件读取器一旦启动就会抢先消费），且仅在持久化主题为 `auto` 时预探测，显式主题的用户不付这笔启动开销，stdin / stdout 任一侧不是 tty 时直接跳过以免吃掉管道输入。`/theme` 面板该行显示 `Auto (follow terminal: <解析结果>)`，面板高度随 `ThemeName::ALL` 伸缩。**刻意不从 Terminal.app 的 `Default Window Settings` profile 推断背景色**：那只是下一个新窗口用哪个 profile，窗口可在 `Shell > Show Inspector` 里单独指定（本机默认 profile 是黑底的 Pro，实际窗口却是白底的 Basic），据此判定必错，该链路已删除。

## v0.6.156 — 2026-10-18

### Fixes

- **11 个 RSS 内存测试在 macOS 上读数恒为 0，测试等于空转（#589）**：这批测试统一用 `std::fs::read_to_string("/proc/self/status")` 解析 `VmRSS` 取进程 RSS，而 `/proc` 只存在于 Linux——macOS 上读取失败被 `unwrap_or(0)` 吞成 0，`saturating_sub` 再把「0 减 0」洗成「无增长」，断言永远是绿的。实测 `syntect_first_load_cost` 在 macOS 上打印 `RSS = 0 KB (+0 KB)` 且 `test result: ok`，11 个测试全部空转（同一 pid 用 `ps -o rss=` 读到 964 KB，证明确有读数可用，只是取错了通道）。现新增 `cc-tui/tests/common/mod.rs` 与 `cc-widgets/tests/common/mod.rs`（内容一致），改用 `sysinfo` 的 `process.memory()` 取 RSS / 虚拟内存，口径与 `cc-tui/src/alloc_config.rs` 一致；**采集失败直接 panic、绝不返回 0**（0 会被饱和减法洗成「无增长」，等于把测量失败伪装成通过）；删除 11 个测试文件里各自复制的 `/proc` 实现（含 `jemalloc_precise_attribution.rs` 的 `current_vsize_kb()` 与 `headless_app_real_rss.rs` 手写的 `windows_sys` 版），`headless_first_round_stages.rs` 的 `print_rss_delta` 去掉 `#[cfg(unix)]`，`cc-widgets` 的 dev-dependencies 补 `sysinfo`。另新增守护测试 `rss_measurement_sanity.rs`（`cc-tui` / `cc-widgets` 各一份，单独成测试二进制避免扰动并行测试）：触碰 64 MiB 后 RSS 必须涨 ≥32 MiB，反向验证时把读数改回 `return 0` 会立即失败（`RSS 基线读数必须 > 0，实得 0 KB`），测试基础设施自身空转能被当场发现。验证：macOS 实测基线 2244 KB → 50 条 markdown 后 8412 KB（+6168 KB），与 `ps -o rss=` 同 pid 交叉校验误差 32 KB（<2%），13 个受影响测试目标与 `clippy --all-targets -D warnings` 全绿。

## v0.6.155 — 2026-10-18

> 本条为事后补记：0.6.155 发版时漏更新 CHANGELOG，PR #596 / #598 均在该版中。

### Fixes

- **状态栏按主题取色，修复 Light 主题下白字贴浅底（#597）**：`/theme` 切到 Light 系列后，消息区变成浅底深字，状态栏却仍沿用深色主题的字面量（主文字 `Rgb(255,255,255)`、次要信息 `Rgb(153,153,153)`），白字压浅底几乎不可读；同时第一行走 ANSI 名色、第三行写死 RGB，换终端配色方案时同一根状态栏会劈成两种风格。`status_bar.rs` 新增 `SbColors`，按当前主题解析一帧渲染所需的全部颜色：`default` 主题逐值保留原有字面量（ANSI 名色 + 写死 RGB，观感零变化，守住 #522 的结论）；其余 6 套主题取 `/theme` palette 的 `cyan / yellow / magenta / success / warning / error / inactive / text / selection_bg / cursor_bg`；上下文仪表原本是 ANSI `Green/Yellow/Red`，与 `SAGE` 的 `Rgb(78,186,101)` 并非同值，故单列 `context_ok / context_warn / context_high`，避免默认主题被顶替；`ansi_style` 改名 `fg_style`（取色已不限于 ANSI 名色）。
- **markdown 缓存补字节预算，条数上限降为兜底（#594）**：`cc-widgets/src/markdown/cache.rs` 只有 `CACHE_CAPACITY = 1024` 的**条数**上限、没有**字节**上限，1024 条 × 平均 53 KB ≈ 52.8 MB 常驻（实测满容量 139258 行 / 952218 Span，最大单条 85 KB）；而 `make_key` 里含 `max_width`，每次 resize 都产生一批新宽度变体，把缓存灌满。现加 8 MB 字节预算、条数上限降为兜底，超预算按 LRU 淘汰；`diff/byte_cache.rs` 上提为 `cc-widgets/src/byte_cache.rs`，供 diff 与 markdown 共用；顺带修掉条数上限触发 `LruCache::put` 静默淘汰时不扣减字节、导致 `bytes` 单调虚高的既有缺陷（改插入前自行 `peek` + `pop_lru` 并扣减）；`/gc` 的 markdown-cache 行补字节预算读数。

## v0.6.154 — 2026-10-18

### Fixes

- **`/gc` 的差值不再被钳成 0（#593、#595）**：`OS RSS - jemalloc resident` 与「已知估算合计 - allocated」两个差值此前用 `saturating_sub` 计算，而被减的一方并不保证更大——实测 jemalloc resident（93.6 MB）大于内核 RSS（84.9 MB）时真差是 `-8.7 MB`，却被钳成 `= 0 B`，渲染出一个算术不成立的等式；而「差值为负」与「两边完全相等」在诊断上含义相反，钳位让两者不可区分。现统一改为有符号差，负值时分别补一条提示（resident 仍计入内核已不再统计的 madvise 页，两个口径不可直接比较／估算项互相重叠且按 `capacity` 估算含冗余）。同批修正三处同源噪音：删掉与 `RSS:` 行完全重复的 `OS RSS:` 行（同一个 sysinfo `process.memory()` 读数，只是整数 MB 截断后再相减，白丢 0.8 MB）；jemalloc stats 读取失败时不再用 RSS 冒充 `allocated`（否则 `allocated-RSS` 恒为 0，把测量失败伪装成「完全一致」）；macOS 上 `stats.retained` 恒为 0（`opt.retain` 默认 false），改为输出「不适用」而不是一个永远为零的读数。
- **`Ctrl+Enter` 在支持键盘增强协议的终端上真正生效（#592）**：`keyboard_modes.rs` 从未被 `lib.rs` 声明，`enable_keyboard_enhancement()` 全仓零调用点，应用因此从未向终端推送 kitty keyboard protocol——`Ctrl+Enter`、`Ctrl+I`、`Esc` 等组合在 iTerm2 ≥3.5 / WezTerm / Ghostty / kitty / Alacritty 上都拿不到区分信号，排队消息的「立即补充」快捷键随之失效。现接通该模块（只推送 `DISAMBIGUATE_ESCAPE_CODES`，不碰会改变按键语义的 `REPORT_EVENT_TYPES` / `REPORT_ALTERNATE_KEYS`），在 `enable_raw_mode()` 之后启用、正常退出与 SIGTERM/SIGINT 恢复路径各恢复一次；不支持的终端（如 Terminal.app）直接忽略该序列、行为与之前一致，另可用 `PERI_TUI_DISABLE_KEYBOARD_ENHANCEMENT=1` 关闭。
- **排队提示按平台显示可用的「立即补充」键（#591）**：`Ctrl+Enter` 只有在终端能把「Ctrl+Enter」与普通 `Enter` 区分开时才可用——Windows 的 crossterm 走 `ReadConsoleInput` 能读到修饰位，而 macOS `Terminal.app` 按下时发出的就是 `\r`，Linux 常见终端默认也未开启 kitty 协议，提示行却一律写死 `Ctrl+Enter`，这些平台上用户按键毫无反应。现按 `target_os` 选择文案：Windows 仍提示 `Ctrl+Enter`，macOS 改提示 `⌥S`，Linux 改提示 `Alt+S`；删行键三平台都可区分，统一保留 `Ctrl+X`。
- **macOS 启动时清屏一次，修复 Terminal.app 画面残留（#582）**：Terminal.app 的 alternate screen buffer 跨程序保留，上一次 TUI 崩溃/被 kill 时的最后一帧会留在屏上，而 ratatui 首帧是 diff 模式（只写与空 buffer 不同的 cell），未覆盖处就透出旧画面，表现为启动后黑条/旧画面残留。现仅在 macOS 启动时清屏一次并重置内部 diff buffer，Windows/Linux 不参与编译，启动行为保持不变。

### Style

- **状态栏三行行首缩进统一为 2 空格（#584）**：三行行首缩进原本各为 1 个空格，视觉上与内容贴得过紧；现统一改为 2 空格，三行左边缘对齐更清晰，测试断言同步更新。

## v0.6.153 — 2026-10-16

### Fixes

- **TUI 用户可见文案接线到 i18n，FTL 零死 key（#578）**：i18n 框架本身完整（en/zh-CN 各 550+ key 一一对应、占位符零错配、代码引用的 key 全部有定义），但大量用户可见文案没走 `lc.tr()` 而是硬编码在 Rust 里，导致中文界面残留英文、英文界面出现中文；同时 FTL 中有 93 个 key 从未被任何代码引用。现将命令反馈（`/doctor`、`/rename`、`/effort`、`/model`、`/export`、`/channel` 等）、面板与弹层标题、状态栏、消息渲染等处的文案统一接线到 i18n（新增 70 个 key、补齐 8 处未翻译条目），删除 72 个死 key，FTL 中已不存在未被引用的 key。布局用空格（面板标题 padding、缩进）从 FTL 值移回代码，避免被 FTL 吞掉；`is_compact` 不再依赖中文动词文案，改读 `compact_manual` 显式标志。影响范围限于 TUI 文案，无行为逻辑变更。
- **配置「内联 Diff」打开后不生效，Write/Edit 内容不显示**：`diff_enabled` 此前只写进配置文件并初始化会话的 ui 字段，但真正消费开关的渲染线程出生时 `diff_visible` 写死为 false、Rebuild 事件又不携带标志，全仓唯一会发 `ToggleDiff` 事件的只有运行时切换动作——走配置这条门（配置面板或改 settings.json，含重启）开关永远到不了渲染线程，普通页面上 Write/Edit 的 diff 从不渲染，Write 的正文内容因此完全看不见（Ctrl+O 详细模式不受影响）。现补齐两处接线：`ChatSession::new` 在会话创建时把配置的初始标志以 Toggle 事件同步给渲染线程；配置面板保存后同步当前会话的 ui 状态并补发 `ToggleDiff`，改完立即生效。渲染线程新增契约测试：Toggle 事件先于首个 Rebuild 到达时 Write diff 正常渲染、无事件时保持隐藏（#580）。

## v0.6.152 — 2026-10-16

### Fixes

- **等待后台子 Agent 期间终端标题保持动画（#575）**：主 agent 一轮结束时 `ui.loading` 会被清掉，即使后台子 Agent 仍在跑（那种情况只设 `agent_done_pending_bg` 并保持通道存活），而 `current_title_status()` 只看 `ui.loading`，于是交棒瞬间标题就落到 `Done`（固定 ✴）或 `Idle`（无图标）、动画停住——「还在等子 Agent」与「已经结束」在标题上无法区分。现补一档：不 loading 但仍有活跃后台子 Agent 时判为 `Working`，与主视口 `✻ Waiting for N background agents to finish` 同判据（`has_running_subagents`）；`ActionRequired` 的最高优先级不变。

## v0.6.151 — 2026-10-16

### Features

- **后台 shell 完成通知改为运行中插入，不再等轮次结束（#571）**：agent 运行中后台化（`Ctrl+B` / 前台超时自动转后台）的 Bash 命令跑完后，完成通知此前一律积压在内存队列、只有轮次结束（`Done`）才被 drain 注入——延迟上限等于该任务剩余时长（实测被积压十几分钟），而 `Done` 出口本身也不可靠：轮末优先 flush 用户排队消息会整段跳过通知的 drain，`handle_interrupted` / `handle_error` 两条分支根本不消费该队列。现复用既有的 steering 插入通道，把注入时机前移到「通知产生时」：运行中异步发起 steer 并每帧回收回执，空闲时仍合并为一条消息，跨会话通知仍留给对应会话；消费回执的确认时机同时钉在「真正写入 state 之前」（`cc-agent` 侧把 steering 消费点从轮首移到 `before_model` 之后、compact 之后），因此 `-32001`（未入队）与 `-32002`（已入队未消费）都代表未送达、可安全回队重试。连接中断等无法判定的错误只保留原文并记 `tracing::warn!`、不自动重投（宁可不送也不重复）；中断/报错后不自动唤醒新一轮，滞留通知随用户下一次主动提交一并送出。

### Fixes

- **系统提示写入后立即重绘，未知命令不再等到下次输入才显示（#573）**：空闲态输入不存在的 slash 命令（如 `/dream`）回车后界面毫无反应——提示其实已经写进消息状态，但 TUI 消息区是事件驱动渲染，`App::push_system_note` 只写 `view_messages` 而不发渲染事件，调用方必须自己补一次 `request_rebuild()`，而未知命令提示与「运行中不可执行」提示都漏了这一步，于是要等用户再敲一次键才显示出来。现把重绘内置于 `App::push_system_note`（该方法的语义本就是「添加一条系统通知」，可见性该由它保证），并去掉因此重复的显式调用；同类路径（`/rewind` 无历史、排队消息 steer 失败、切换会话失败等提示）一并修复。

## v0.6.150 — 2026-10-16

### Features

- **`/history` 改为输入历史面板，会话浏览迁移到 `/resume`（#566）**：`history` 在 CLI 语境里默认指「你输入过的内容」（shell 的 `history` 就是列历史命令），但 peri 的 `/history` 打开的是历史会话列表——想查自己输入过什么只能靠 `Ctrl+↑/↓` 一条条回溯，看不到全貌；数据本身早在 `ui.input_history` 里（且跨会话持久化），只是没有接出去。新增 `InputHistoryPanel`：一次列出多条输入历史，数据源与 `Ctrl+↑/↓` 完全同一份，`↑`/`↓`/`j`/`k`/`PageUp`/`PageDown` 导航、`Enter` 只把选中项**回填输入框**（不代发，与回溯语义一致）、`Esc` 关闭、空态有提示；多行条目折叠为单行并按显示宽度截断，光标行带标记与强调色、滚动跟随光标。**`/history` 语义变更（破坏性）**：现在打开输入历史列表，原「历史会话浏览」整体迁到 `/resume`（它原本就是 `/history` 的别名）；i18n、`TUI-STYLE.md`、ACP `AvailableCommand` 同步更新。

### Fixes

- **状态栏系统提示至少停留 5 秒（#564）**：Jev 语义门判定服务不可用（429/超时等）时，HITL 会通过 `SystemNotice` 播报「安全判定服务不可用，已降级到兜底分类器」，但它的清除时机比显示时机还积极——提示在 `before_tool` 阶段发出，紧接着就是本次工具调用的 `ToolStart`，而 `ToolStart` / `AssistantChunk` / `Done` / `Error` 四条路径都会把它置空，用户只看到闪一下、读不到降级原因。安全能力降级是用户应当知情的事实，现按仓库已有的「最短可见时长」范式（`TOOL_MIN_VISIBLE_MS`）给提示也垫一档：`SystemNotice` 记录 `visible_until = 创建时刻 + 5s`，清除点从「直接置空」改为「到期才清」，真正的抹除由事件循环每轮空转时的到期检查完成并触发重绘；语义是「至少 5 秒」而非固定 5 秒（期间无新事件则一直显示到下个事件），切换 thread 仍无条件清除、不跨上下文残留。
- **多轮对话后工具资源不再累积，中间件工具与会话池的引用环拆开（#568）**：中间件工具在每轮执行时转换为共享对象，但包装器未析构内部 `Box`，工具持有的资源持续累积；延迟工具代理与子 Agent 模型工厂还反向持有注册表及会话池，阻止资源在所有者释放后回收。现为工具包装器补上唯一析构（最后一个 `Arc` 释放时才析构内部 `Box`，此前每轮收集的工具及其资源都会泄漏），`execute_tool` 改用弱引用访问共享注册表（仅在查找目标时临时升级，执行期间只持有目标工具），`builder` / `agent_pool` 将子 Agent 模型工厂对会话池的引用改为弱引用并保留存活会话的模型缓存复用。最后一个持有者释放后正常析构，已开始的工具调用可在注册表释放后继续完成，会话结束后后台工厂仍能直接创建模型。

## v0.6.149 — 2026-10-16

### Features

- **Agent Center 详情面板重排与预览 Markdown 化（#554）**：详情面板换行位置改为「短字段同行、长字段标签独占一行」——`Model:` / `Reasoning:` 标签与值同行，`Project` / `Branch` / `Last message` / `Prompt` 标签独占一行、值另起一行，块与块之间留空行分隔；标签统一 muted，值沿用状态栏配色（模型青、项目黄、分支青）。`Last message` / `Prompt` 预览改走消息区同款 markdown 渲染（`**粗体**`、行内代码、列表、链接正常呈现）并按显示列宽折行，长链接不再被 `…` 截断；高度分配改为除 `Prompt` 预留 3 行外全部给 `Last message`（原先两段对半分配且各封顶 3 行）。列表默认分页 `PAGE_SIZE` 10 → 20。

### Fixes

- **状态栏会话计数改 Ready 口径（#554）**：状态栏 `← {n} agents` 原先统计当前目录累计历史会话，长期使用的目录下可达数百条（实测 194 条），与用户在 `/agents` 里实际在用的会话数严重不符。改为与 Agent Center `Ready` 过滤同口径——只统计当前目录 24h 内有更新、且未进入 Needs you / Working 的根会话（实测 194 → 10）。pill 文案保持不变。
- **「内联 Diff」开关不再顺带展开整页（#558）**：该开关按设计只决定**普通页面**是否内联显示 Write/Edit 的 diff（不喜欢看的用户可关掉，需要时按 `Ctrl+O` 去详细页面看）。此前它与 `Ctrl+O` 详细模式状态被合并成同一个渲染标志，打开后会连带放大 shell 输出行数上限、强制展开所有工具（Read 除外）、取消工具参数折行、展开 reasoning 与粘贴内容。现改为两个标志分开传递：普通页面只多出 diff 块，其余展开行为保持折叠档；详细模式语义不变。
- **删除确认弹层底色（#554）**：原先误用 `theme::cur().background`——该字段在所有主题下都是品牌青绿色（暗色主题 `rgb(0,188,212)`、ansi 主题 `Cyan`），铺满整块弹层极为刺眼；改用弹层专用的 `popup_bg`（暗色主题黑、亮色主题白）。
- **Agent Center 过滤器提示文案（#554）**：`tab/⇧tab filter` → `tab/shift+tab filter`，与仓库其它位置（`welcome.rs` 的 `Shift+Tab`）及该页脚的小写全写风格统一。

## v0.6.148 — 2026-10-16

### Features

- **Bash 失败退出码置顶与正文整齐缩进（#551）**：在 TUI 终端渲染层优化命令失败体验。当 Bash 返回非零退出码时，将其提升为首行置顶的 `  ⎿ Error: Exit code {code}`（红色醒目展示），自动剥离底层追加在输出末尾的 `[Exit code: {code}]` 标签及多余空行，输出正文整体以 `    ` 4 列悬挂缩进对齐，彻底解决长输出时错误原因被淹没在屏外的问题。

### Refactor

- **`message_render` 目录级修饰器解耦（#551）**：重构 `cc-tui/src/ui/message_render.rs` 单文件（90KB+），升格为目录模块；提取独立的 `decorators/` 子模块（`bash`、`glob`、`read`、`ask_user`），将工具输出展示修饰与富文本换行、链接命中等纯排版算法解耦，并为各修饰器配齐纯逻辑单测。
- **全仓历史遗留测试命名全英文规范化（#549）**：清扫全仓早期遗留的 66 个中文及中英混排测试用例命名，统一重构为标准全英文 `snake_case`（`test_<被测对象>_<场景>`），代码标识符纯英文达标率 100%。

## v0.6.147 — 2026-10-16

### Features

- **跨项目 Agent Command Center（#542）**：`/agents` 打开全页根会话中心，按 Project / Status / Model 分组，提供 All / Needs you / Working / Ready / Inactive 五档过滤、10 条真分页与 Show more、标题搜索、重命名、永久删除二次确认、150ms 防抖详情（Model / Reasoning / Project / Branch / Last message / Prompt）。空草稿且无弹窗时按 `←` 打开，状态栏提示当前项目会话数；窄屏隐藏右栏，长标题和中文路径按终端列宽截断。
- **会话目录跟随恢复目标**：跨项目 Enter 与 `n` 使用目标会话目录，系统提示词按 ACP session 冻结，文件补全、相对路径、hooks、MCP、技能与分支缓存随目录切换；不改变进程 cwd。运行中任务、Shell、排队消息或审批未结束时拒绝切换，避免中断和结果串台；Enter 当前会话直接返回。`n` 创建空白草稿，首次发送前不落库；`o` 复用当前项目 `/history`。
- **会话状态与快照持久化**：根会话轮次持久化 active / done / cancelled / error，新增 model / reasoning_effort / branch 独立列并幂等迁移旧库。SQLite 先分页线程再 JOIN 当页消息统计，计数索引不读取消息；文件系统后端读取轻量索引、仅统计当页文件。过滤与搜索作用于已加载页，计数覆盖全部根会话。仅本进程实时显示 Working / Needs you，其它进程按保存状态和 24 小时阈值降级；历史 done / cancelled / error 为 Inactive。

### Fixes

- **会话中心并发分页**：外部更新或新增改变目录排序后，已加载列表重新对齐最新目录的连续前缀，防止旧 offset 与去重跳过未加载会话；页请求期间发生的更新也会重新对齐，保持选中会话。
- **Windows 旧库迁移与临时存储权限**：保护已有数据库及 WAL/SHM 的权限后再收紧父目录，避免旧库因继承权限重算而无法打开；Headless 测试和 TUI/Stdio 临时降级数据库改放专用子目录，避免收紧整个系统 Temp 目录并影响其它文件。

### Changed

- 原 agent 定义选择入口从 `/agents` 改为 **`/agent-design`**；`/tasks` 入口由会话中心替代，旧命令、双标签面板及接线已在独立清理 PR 中删除（#547），定时任务仍使用 `/cron`。`/history` 与 `--continue` 保持当前项目语义。

## v0.6.146 — 2026-10-15

### Chores

- **Windows CI 上 cc-tui 的 shell / 面板测试不再间歇失败（#538）**：`windows-latest` job 的 `cargo test --workspace` 长期偶发失败，而同一 commit 在 ubuntu / macos 全绿，失败形态统一是「等不到异步结果」（`Elapsed(())`、面板显示 `0 lines of 0.0 KB`）而非断言值不符。根因是这些用例用**固定绝对墙钟超时**（5s / 10s，另有一处 500ms 执行期限）等待真实子进程（`cmd` / git-bash / 嵌套 powershell）的输出或退出，libtest 默认多线程并发执行时多个用例同时抢进程与 IO，4 核 runner 上启动与调度延迟被放大到超出等待窗口；500ms 那处更是断言命令必须已打印 `started`，期限短于进程启动开销本身即不可靠。现新增 `#[cfg(test)] mod test_lock`：一把全局异步锁 `PROCESS_TEST_LOCK`（`tokio::sync::Mutex::const_new`，不引入新依赖）串行化真起进程的用例，消除「并发抢进程」这个放大器；5s / 10s 窗口统一为共享预算 `PROCESS_TEST_TIMEOUT`（30s）；`deadline_reports_timeout` 的执行期限 500ms → 3s（脚本 `sleep 3` → 15，保证超时先于命令自然结束触发），`preserves_root_exit` 的期限 1s → 1.5s、观察窗 1250ms → 1750ms。只做串行化与放宽窗口，不改变任何用例语义。**纯测试基础设施改动，无用户可见行为变化。**

## v0.6.145 — 2026-10-15

### Features

- **输入框内 `/command` 高亮对齐参考实现（#529）**：输入框由 tui-textarea 整块渲染且只设单一前景色，命令文本与正文同色，于是出现「从提示浮层补全命令后强调色丢失」的观感。现按 参考实现 `findSlashCommandPositions` 的同一规则扫描 `/command` token（`/` 前为行首或空白、其后首字符为 ASCII 字母、token 尾字符集 `[a-zA-Z0-9:-_]`），以 `custom_highlight` 上 suggestion 蓝（优先级低于光标与选区）；仅主输入框显示态生效，`!` shell 命令态跳过以免把 `/etc` 之类路径着色。规则与参考实现一致、不区分「已知命令」与路径，故行首的 `/usr/bin` 会把 `/usr` 着色。

### Fixes

- **Rewind 入口改为 `/rewind` 命令，移除双击 `Esc` 触发（#531）**：Rewind（对话回滚）此前只在 Agent 空闲时靠「2 秒内双击 `Esc`」触发，而 `Esc` 的通用语义是取消/中断——中断 Agent 后下意识连按 `Esc` 就会弹出回滚选择器；反过来想主动唤起时却无命令入口，TUI 命令表里没有 `rewind`，无参 `/rewind` 会被透传给 ACP 并以空参数报错。现 TUI registry 注册 `rewind`（别名 `undo`）承接无参入口并打开回滚选择器，用户在面板确认后仍向 ACP 提交带 JSON 参数的 `/rewind` 执行截断 history + 逆向恢复文件（ACP 侧行为不变）；双击 `Esc` 分支与仅服务它的 `rewind_pending_since` 字段一并移除，`Esc` 回归取消/中断语义。顺带订正了 `TUI-STYLE.md` 中「`Esc` 退出程序」的错误描述。TUI 命令表 30 → 31 个。
- **运行中敲命令不再被静默当成普通消息发给模型（#533）**：Agent 运行中按 `Enter` 时，输入在**任何命令判定之前**就进了排队队列，文本的命令身份随之丢失；出队时只有 ACP 层那 7 个命令会被重新识别，其余（`/theme`、`/model`、`/gc`、`/exit`、`/help` 等约 24 个 TUI 独有命令）连同未知命令、`!` shell 输入一起被当成普通 prompt 喂给模型——表现为 `/exit` 不退出、`/gc` 不回收内存、敲错命令反被模型一本正经地回答。现将「是命令还是消息、归谁执行」收敛到唯一判定入口 `CommandSystem::resolve`（`cc-tui/src/app/command_system.rs`），空闲派发（`App::route_slash_input`）与运行中分流（`App::handle_busy_input`）共用：普通消息 / Skill / ACP 命令 / 转发型本地命令入队延后执行，需要空闲 UI 的本地命令、`!` shell 与未知命令**拒绝并保留输入框内容**。`CommandRegistry` 拆出 `find` 供判定、`dispatch` 复用同一份匹配规则，消除判定与执行两套逻辑漂移的可能。
- **顺带修掉三处同源问题**：① `Command::blocked_while_busy` 成为「运行中能否延后」的显式声明（默认需空闲 UI，仅 `commit`/`review`/`recap`/`init`/`streaming` 为可延后），并加白名单回归测试锁死分类；② `/history` 里逐命令自写的「运行中拒绝」自查统一上收到入口判定，命令内不再各写一套；③ `/streaming` 此前只是 `submit_message` 内部的前缀特例，因此只能靠「排队后消费」触达、空闲时键入反报「未知命令」，现提升为正式命令（`blocked_while_busy = false`），`submit_message` 特例移除。
- **`Ctrl+Enter` 不能把命令插入正在执行的轮次**：`steer` 会把内容插入当前轮次，命令经此路径会退化成普通文本，现对命令拒绝并提示本轮结束后执行；普通消息与 Skill 仍可照常插入。
- **移除死代码 `rewind_busy_hint_until`** 及其状态栏渲染分支：该字段自引入起从未被赋值，「运行中提示」统一由 `push_system_note`（锚点机制，可跨轮次重建存活）承载。

## v0.6.144 — 2026-10-15

### Fixes

- **后台子 Agent 抽屉「正在做什么」列稳定显示助手文本（#526）**：该列此前在工具名（`Bash` / `Grep`）与助手文本之间来回跳，观感上一直在闪动。根因是**两个来源在争同一个字段**：服务端把 `ToolStart` 的工具名写进任务快照的 `current_activity`，经 ACP 的 `currentActivity` 载荷下发，TUI 的 `progress` 分支又用它覆盖本地从助手文本采集的同名字段。现服务端不再写入工具名（`cc-middlewares/src/subagent/background.rs`），TUI 也不再接受该载荷（`cc-tui/src/app/agent_ops/subagent.rs`），该列只由助手文本与状态文案驱动。
- **抽屉中间列增加 200ms 时间节流**：子 Agent 连续输出时，该列此前以事件到达速率刷新——`poll_agent` 只要有子 Agent 在跑就恒判定「需要渲染」（`has_running_subagents()`），而帧率限制只对主 Agent 的 loading 生效（非 loading 路径始终立即渲染），于是子 Agent 单独运行时反而完全没有帧率上限。现新增渲染快照 `activity_shown` 与 `sync_activity_display()`（`DRAWER_ACTIVITY_THROTTLE` = 200ms），最多每 200ms 刷新一次；**首次填充**与**子 Agent 结束**时立即同步，最后一句不会被节流窗口吞掉。节流只作用于渲染快照，`current_activity` 仍保持高频（子视口与日志可用）——**丢的是渲染帧，不是状态**。

## v0.6.143 — 2026-10-15

### Fixes

- **状态栏配色固定，不再跟随 `/theme` 调色板（#523）**：`/theme` 上线（#509）时顺带做了一次「颜色统一到调色板」扫描，把状态栏原本写死的颜色改成 `theme::cur()` 调色板字段——模型名 / cwd / git 分支从 ANSI 具名色（`Cyan` / `Yellow` / `Magenta`）变成固定 RGB，`✓` 从 `Green` 变成固定 RGB，上下文仪表从 `Red` / `Yellow` / `Green` 变成 `error` / `warning` / `success` 字段，结果状态栏观感随主题漂移，且并无工单要求改它。状态栏配色是打磨定稿的固定值，现新增固定配色模块 `sb`（沿用 #509 之前 `theme.rs` 的常量口径），`status_bar.rs` 中 52 处 `theme::cur().xxx` 改回原固定色（原本 ANSI 具名色的仍用具名色、原本写死 RGB 的仍用 RGB），并移除不再引用的 `ui::theme` 导入；状态栏不参与主题化，渲染结果与 #509 之前逐字节一致。

## v0.6.142 — 2026-10-15

### Fixes

- **主题面板补入 session 面板键盘路由（#521）**：`/theme` 打开的主题面板 scope 为 `Session`，但键盘与粘贴路由的白名单未包含 `PanelKind::Theme`，导致按键被穿透到后续 Stage 而非分发给面板——表现为 `↑`/`↓` 不移动光标、`Esc` 关不掉面板。现补齐 `panels.rs`（键盘）与 `event/mod.rs`（粘贴）两处路由，并新增 `test_theme_panel_consumes_arrow_and_esc_keys` 回归测试；主题面板恢复方向键选择与 `Esc` 关闭，其余面板路由行为不变。

## v0.6.141 — 2026-10-15

### Features

- **Spinner tips 调度对齐参考实现（#511）**：原 tip 是按渲染 tick 每约 3 秒无差别轮换 18 条文案，无 id、无冷却、无历史。现整体替换为 参考实现的调度模型：每条 tip 有稳定 id 与会话冷却（内置 18 条沿用既有中英双语文案，冷却 10 个会话），每轮开始挑选一条并**扣留**、轮结束时才发布展示（每轮最多一条、轮内不换），挑选在冷却已满足者中取「距上次展示间隔会话数最长」者；展示历史按会话计数持久化到 `~/.cc-code/spinner-tips.json`。本轮运行超过 30 分钟时，调度的 tip 被 /clear 时间覆盖 tip 顶替（文案与参考实现一致）。新增配置 `spinner_tips_enabled`（缺省启用）与 `spinner_tips_override`（自定义条目：字符串或 `{id, text, cooldownSessions, priority}` 对象 + `tipsFile` 外部文件 + 自定义 `label` 前缀，schema 与参考实现的 spinnerTipsOverride 对齐，同 id 只保留首条）。注：cc-code 无 `/btw` 命令，参考实现的 30 秒 btw 覆盖 tip 不移植。

### Fixes

- **MCP 协议库 rmcp 升级至 3.5.1（#519）**：适配 rmcp 3.x 的数据模型与接口变更，MCP 客户端连接、工具调用与消息处理迁移到新版 API。

## v0.6.140 — 2026-10-15

### Features

- **Spinner 变色对齐参考实现（#510）**：删除自研的「时间热度四档」配色（思考越久动词越黄）——经 REA 对 参考实现 2.1.300 二进制实证，参考实现并无热度分档。动词改走参考实现的成对流光机制：底色 `claude` + 流光色 `claudeShimmer`，流光为 ±1 列窄带、50ms 步进、周期 = 文本宽 + 20、自左向右扫过；compact 态底色沿用 thinking 紫、流光保持默认对。新增**停滞转红**：无新 token 超过 10s 后流光熄火，动词与字形整体向 error 色平滑插值（再 10s 渐满、每 50ms 向目标靠拢 10%、新 token 到达立即清零、工具执行期间不触发）。状态词文案阶梯保留，配色改为 参考实现的 thinkingIntensity（思考段超 10s 后自 inactive 向 warning 插值）。调色板同步删除 `spinner_heat_lv1..lv4` 扩展字段。

- **`/theme` 主题命令：7 套可切换配色，6 套与参考源码逐值一致**：此前 TUI 配色是编译期常量，无法切换。现将全部 UI 颜色抽成统一调色板（69 个与 参考实现 相同的语义字段 + cc-code 扩展字段），渲染层 900 余处引用改走当前调色板：`default` 即现行配色（升级后默认外观不变）；`dark` / `light` / `light-daltonized` / `dark-daltonized` / `light-ansi` / `dark-ansi` 六套的名称与配色与参考源码的 `src/utils/theme.ts` **逐值一致**，由一致性测试逐字段断言锁定防漂移。`/theme` 打开选择面板——光标移动实时预览、Enter 确认、Esc 还原，与 参考实现 的 ThemePicker 行为一致；`/theme <name>` 可直接切换；选择持久化到配置 `theme` 字段，重启自动恢复。cc-widgets 的 markdown / diff 渲染同步注入当前调色板，切主题时代码块与 diff 一并变色。补漏对齐：markdown 正文此前走 widgets 的静态默认主题、代码块语法高亮固定暗色 syntect 主题、输入框边框与状态栏图标（模型名/分支/上下文用量）、工具状态圆点等处仍是写死颜色——现已全部纳入调色板（语法高亮随主题明暗族在 base16-ocean 暗/亮之间切换，markdown 渲染缓存 key 含主题指纹、切换即失效），生产代码全量审计无写死颜色残留。

## v0.6.139 — 2026-10-14

### Features

- **自动记忆系统（Auto-Memory）对齐参考实现 规范（#507）**：模型获得跨会话持久记忆，**纯文件架构、零专有工具**——系统提示词向模型呈现项目记忆目录，模型用通用的 `Write`/`Edit` 直接维护带四类型 YAML frontmatter 的 Markdown 记忆文件，并在入口索引 `MEMORY.md` 登记单行指针。索引有界（≤200 行且 ≤25KB，超限安全截断并追加 warning），与既有 `~/.claude/projects/`、`~/.cc-code/projects/` 记忆资产**双向兼容**。安全门为自动记忆路径设 carve-out 豁免，模型可自主读写记忆目录而不被受保护目录规则拦截；会话创建时冻结索引快照并置于动态边界之后，保障 Prompt Cache 前缀稳定；记忆路径在 TUI 中脱敏渲染。
- **系统提示词静态段落对齐参考实现 的行为约束（#504）**：`01_intro` 新增「信息足够即行动」与 Corrections（只在会改变用户决策时纠正）；`03_doing_tasks` 新增 **Scope discipline**（不超出请求范围加功能/抽象、优先编辑现有文件、不为不可能场景加错误处理、删除无用代码而非留兼容垫片）；`04_actions` 新增授权与影响判定框架（破坏性/难逆/影响共享状态/上传第三方四类需确认，一次授权不跨上下文）；`06_tone_style` 明确「用户只看文本输出」与结果诚实性（声称完成须基于本次会话观察到的结果）。
- **主 Agent 可按 `task_id` 取消后台子 Agent（`Agent(action="stop")`）**：此前用户下达「取消厦门那个子agent」时，主 Agent 只能回复「我没有停止子 Agent 的能力，请你自己按 x」——把本该由 Agent 完成的协调动作推给了用户。现扩展 `Agent` 工具（**不新增独立工具**）新增 `action`（`spawn` 默认 / `stop`）与 `task_id`：`action=stop` 时按 `task_id` 精确停止，底层复用 `BackgroundTaskRegistry::cancel()`（触发执行器 `CancellationToken`，让执行器正常发终态、落库、清理，不 abort 任务）。**只接受精确 `task_id`，不做任务名/描述模糊匹配**——兄弟任务描述常高度相似（「查询广州天气」/「查询厦门天气」），模糊匹配会停错对象。停止结果回给模型可读确认（`Stopped background task bg-xxx (任务摘要).`），使其能复述「已取消负责查询厦门天气的子 Agent」。
- **`Agent` 工具 `prompt` 不再硬编码 required**：`action=stop` 时无需 `prompt`，若 schema 强制必填，模型会为通过校验而凭空编造一个 prompt。必填性下沉到 `invoke` 内按 `action` 分支校验（`spawn` 需 `prompt`，`stop` 需 `task_id`）。
- **停止终态独立成行并区分发起方**：时间线不再把「被停止」混入 `finished`/`failed`，改为 `● Agent "x" was stopped by main Agent`（用户按键停止则 `stopped by user`）。抽屉行同步改为**红色实心 `●`**（`theme::ERROR`）+ 红色 `stopped by user|main Agent`，取代原橙色 `✗ stopped`——红实心比橙 `✗` 更醒目，用户一眼确认已停。
- **等待态计数行 `✻ Waiting for N background agents to finish`**：主 Agent 一轮结束后若仍有后台任务在跑，主视口打印该行（单复数随数量变化），让用户明确「还差几个」；活跃数归零时自动移除，避免残留误导。

### Fixes

- **子 Agent 完成后的独立视口补齐完成总结行（#485）**：切入刚跑完的后台子 Agent 独立视口时，底部此前完全空白，缺少主视口那条常驻总结行（`✻ Brewed for 32s · done 16:30`）。根因在渲染层：第二段取值要求 `viewport_spinner().last_summary_elapsed_ms() > 0`，而该值只在「活跃态 → `Idle`」切换时被捕获，子 Agent 的完成路径既没在 `peri/subagent_lifecycle` 的 `"stopped"` 分支调用 `set_mode(Idle)`，`BackgroundAgentSession::handle_event` 的 `AgentEvent::Done` 又落进 `_ => {}`，摘要耗时恒为 0 → 退化为「不渲染任何行」。现于 `"stopped"` 分支补齐 spinner 结算（对齐主会话 `set_loading(false)`），并在 `handle_event` 增加 `AgentEvent::Done` 兜底（`set_mode` 幂等）；停止/失败等异常结束再 `clear_summary()`，避免失败任务显示成功文案。新增两个回归用例，其中一个在移除修复后必然失败，用于守住该缺陷。
- **统一界面指示符与行首圆点为公共常量 `SYMBOL_DOT`（#487）**：终端里同一类「行首状态圆点」此前一大一小——Bash 工具头与 AI 回复首行用 `●`（U+25CF），子 Agent 启动/完成/停止行却硬编码 `•`（U+2022），终端渲染后直径与位置肉眼可辨。现于 `cc-tui/src/ui/theme.rs` 提炼全局契约常量 `SYMBOL_DOT`（`●`）与 `SYMBOL_DOT_SPACED`（`● `），并明确红线「严禁使用 U+2022 等异形圆点」；`agent_events_bg.rs`、`agent_ops/subagent.rs`、`message_render.rs` 的硬编码圆点改为引用公共常量，渲染层解析改为**向后兼容历史数据中的 `•`、输出一律规范为 `SYMBOL_DOT_SPACED`**。
- **Windows 下默认静音 mimalloc 的底层 `stderr` 裸打（#483）**：Windows 长时间多轮会话或高负载子 Agent 期间，全局分配器 `mimalloc` 遇到虚拟内存提交耗尽（OS error 1455 / `ERROR_COMMITMENT_LIMIT`）时，会经 `_mi_warning_message` 直接向操作系统底层 `stderr` 打印 `mimalloc: warning: cannot commit OS memory ...`，**完全绕过 `tracing` 并击穿 Crossterm/Ratatui 的备用屏幕**，把当前渲染行（状态条、Todo 列表）打花撕裂。现于 `alloc_config/windows_tuning.rs` 的 `init()` 阶段用 `set_option` 将 `mi_option_show_errors` 与 `mi_option_verbose` 默认置 0（查证 mimalloc C 源码：两者为 0 时 `_mi_warning_message` 首行即 `return`），并注册 no-op 顶层钩子兜底。
- **修复 auto-compact 被误判为手动 compact、导致中途提前关闭 loading（#481）**：长会话触发 auto-compact 后底部 Tip 提示行与 spinner 行消失、Bash 卡片仍在运行。真因是 `ExecutorEvent::CompactStarted` 未携带触发来源，手动/自动共用同一事件，TUI 侧 `handle_compact_started` 无条件把 `compact_manual` 置 `true`，压缩结束即 `set_loading(false)`；而 auto-compact 后 agent 在服务端继续 resubmit 且不再 `set_loading(true)`，本回合剩余全程处于 `loading=false`，级联导致：Tip/spinner 行消失、Ctrl+C 与 Esc 无法中断、回车由「排队」反转为「直接并发提交」。现 `CompactStarted` 增加 `#[serde(default)] manual: bool` 从源头带上来源，TUI 按 `is_manual` 门控 `set_loading(false)`，auto-compact 保持 loading 直至 agent 最终结束。

- **主视口按 `Ctrl+O` 展开子 Agent 的 Prompt 卡片**：后台子任务启动摘要默认仍是极简树形（`• N background agents launched` + `├──`/`└──` 任务行），按 `Ctrl+O` 进入详细模式后切换为经典工具卡片——`● Agent(任务预览)` + `  └ Backgrounded agent` + `  └ Prompt:`（绿色加粗）+ 指令**全文**（6 列悬挂缩进折行），再次 `Ctrl+O` 收回，便于在主会话直接核验下发给各子 Agent 的指令。为此 `AgentEvent::SubagentStarted` 新增 `prompt` 字段携带指令原文（此前只有 `task_preview` 40 字摘要，全文在事件流中被丢弃），`BackgroundAgentSession.prompt` 持久该会话指令，`MessageViewModel::SystemNote` 新增 `detail_content`（参与 `PartialEq`/`Hash`，由 `detail_mode` 单选渲染）。卡片圆点统一为系统大实心圆点 `●`（`U+25CF`，与 `● Bash(...)` 同字形同大小），修复了此前误用小圆点 `•`（`U+2022`）导致「圆点比其他工具小一号」的观感差异；同时修掉逐行解析用字节下标切片（`&line[4..]`）在 `└` 多字节字形上 panic 的缺陷。

- **`AgentResult` 不再被推荐为可调用工具（#470）**：工具发现索引排除仅用于历史兼容的 `AgentResult`，延迟工具提示、关键词搜索与 `select:` 精确查询均不再返回它；描述首行在 160 字摘要内完整保留直接/间接调用禁令与自动通知指引。保留旧会话误调用的明确错误和后台结果的 `tool_use` / `tool_result` 自动回流，不改变通用摘要长度或跨轮提示词缓存机制。

## v0.6.138 — 2026-10-14

### Features

- **核心工具描述对齐参考实现官方措辞（边界句 / NOT 反向枚举 / Write NEVER 语义）**：参照参考实现的工具描述（v2.1.299 参考源码），仅搬运其中**无模板函数、不依赖我方缺失能力**的静态句子。① **Bash / WebFetch 改为 NOT 反向枚举**：Bash 原抽象句「优先用专用工具」展开为 6 条映射（读→`Read` NOT `cat`/`head`/`tail`；改→`Edit` NOT `sed`/`awk`；写→`Write` NOT `echo>`/`<<EOF`；内容检索→`Grep` NOT `grep`/`rg`；文件名检索→`Glob` NOT `find`/`ls`；回复用户→直接输出文本 NOT `echo`/`printf`）；WebFetch 新增「仅用于远程 http(s)，读本地用 `Read`、检索本地用 `Grep`/`Glob`、跑命令用 `Bash`，无点主机名（如 localhost）不支持」边界。② **补齐 `Grep`/`Read`/`TodoWrite`/`AskUserQuestion` 边界**：Grep 首行禁令「ALWAYS use Grep for content search. NEVER invoke `grep`/`rg` as a Bash command」（与 Bash 描述双向引导）；Read 补「只读文件不能列目录，列目录用 Glob、搜内容用 Grep」；TodoWrite 补「同一时刻只保留一个 `in_progress`，完成即标记而非批量更新」；AskUserQuestion 补「仅用于答案会改变后续动作的决策；存在约定默认值或可从代码库验证时，选显然项直接推进」。③ **`Write` 改为 参考实现的 NEVER 语义**：原「任务或项目约定需要时创建文档」与参考实现方向相反，改为「NEVER create documentation files (\*.md) or README files unless explicitly requested by the user」——**行为语义变更：默认不再主动创建 `.md`/README，仅用户明确要求时创建**（副作用：agent 不再主动落库 spec 文档，属对齐参考实现 的预期行为）。仅改描述文本，无代码逻辑变更。

### Fixes

- **ReAct 纠正提示并入 ToolResult 正文，修复熔断提示对模型不可见且导出丢失（#495）**：三类纠正提示（连续失败、Schema 校验熔断、动作循环）此前以独立 `BaseMessage::System` 注入，存在两处致命缺陷——① **模型侧不可见**：Anthropic/OpenAI 适配器把 System 消息抽取到请求顶层 `system` 字段，提示因此脱离对话流末端，自回归解码时看不到，熔断形同虚设（这正解释了实测中模型连续 5 次复读同一错误参数而未被拦截）；② **导出/快照丢失**：`StateSnapshot` 与 `/export` 均以 `!is_system()` 过滤，提示既不进 `origin_messages` 也不出现在导出中。现改为**并入其所属 `ToolResult` 的消息正文**：位置精确（贴着触发它的错误结果）、模型可见（留在对话流末端）、导出可见（`BaseMessage::Tool` 不受 system 过滤）、零 UI 污染（不新增消息/伪用户气泡）、多模态安全（结构化内容仅尾插文本 block）；动作循环提示为整步级信号，附于本轮末条结果，无工具结果时退化为追加人类消息（与 `STUCK_HINT` 既有约定一致）。新增 4 个回归测试（正文并入 / 无提示零侵入 / 多模态保留 / `is_system` 过滤后仍可见）。
- **`-p --output-format stream-json` 补齐 `tool_use` 真实参数**：该模式下输出工具调用事件时 `input` 字段被硬编码为 `null`，消费方（脚本、eval、CI 断言）只能拿到工具名、拿不到任何参数，无法校验参数正确性。根因是 `ToolStart` 事件本身已携带完整 `input: serde_json::Value`，但 `PrintCollector::handle_event` 的 StreamJson 分支在 match 时用 `..` 丢弃、序列化写死 `null`。现解构并原样序列化 `input`（其余字段与事件形态不变）。仅影响 stream-json 输出；`text` / `json` 格式与 TUI 路径不受影响，且此前 `input` 恒为 `null`、消费方本就无法依赖其值，向后兼容。新增 3 项测试（参数透传 / 空对象参数保持 `{}` / `tool_result` 结构回归）。

## v0.6.137 — 2026-10-14

### Fixes

- **后台 shell 完成通知按批次合并注入，消除多轮级联唤醒（#491）**：`Bash(run_in_background=true)` 任务完成后会强制唤醒 agent 开启新 turn；当一轮内积压多条通知时，旧逻辑在每次 `Done` 后**只从 pending 队列弹 1 条**（`pending.remove(index)`），导致 n 条通知 → n 轮 turn 级联雪崩（每轮 `Done` 再触发下一条），现场表现为连续无意义的「收到」。现新增统一注入入口 `App::inject_bg_shell_notifications`：**空闲态**把「本批通知 + 队列中同会话待注入通知」**一次性 drain 拼接为单条**消息提交（n 条压成 1 轮 turn），**推理中**全部入队、待 `Done` 后一次性 drain 合并；`agent_ops` 的 stall 警告与 `shell_command` 的 `!command` / agent shell 两条完成路径统一走该入口，删除三处重复的「首个 submit + 其余入队」分支。合并**仅在消息层拼接**（保留每条 `<background-task-completed>` XML，信息不丢失），其它会话（owner 不匹配）通知仍留在队列交由对应会话消费。配套把完成/等待输入通知的展示解析重构为按文档顺序逐块扫描，支持合并消息含多个块（甚至完成 + 等待输入**混合类型**）时不丢行、不串序。新增 6 项回归用例（空闲合并 / 队列 drain / 跨会话隔离 / `Done` 全量 drain；多条完成合并展示 / 混合类型保序）。

## v0.6.131 — 2026-10-13

### Fixes

- **`/rewind`（`/undo`）不再删掉归档的后台子 Agent 卡片（#468）**：v0.6.130 修「后台分组卡片漏回主时间线」时，把剔除逻辑放在 `apply_pipeline_action` 里对收到的整条 `tail_vms` 做，而 `/rewind` 用 `RebuildAll { prefix_len: 0, 全量历史 }` 表达「替换整条时间线」——剔除于是把用户正在看的归档卡片一并删掉，且没有任何后续事件能把它们放回来（底栏抽屉此时是空的，视觉上就是历史凭空少了几块）。现把剔除下移到「活跃轮次尾部」的唯一产地 `MessagePipeline::build_rebuild_all`，判据落在**动作语义**上而不是会话状态代理，v0.6.130 新增的 `ChatSession::bg_drawer_seen` 字段随之删除（它同样会过度剔除 `/rewind` 的历史重放）。回归用例 `test_bg_group_absent_from_live_rebuild_tail_when_pool_drained`（活跃尾部必须剔除）与 `test_rewind_keeps_archived_bg_cards`（全量重放必须保留）互为反面对照。

## v0.6.130 — 2026-10-13

### Features

- **后台子 Agent 抽屉与独立视口**：按实例 ID 隔离思考、正文、工具、Token、上下文与 Spinner；抽屉导航游标与当前视口分别显示，支持定向消息队列、独立输入草稿与滚动位置、结束任务只读查看。抽屉最多五行，超出后滚动选择，低于十八行的终端使用单行模式。
- **子 Agent 统一为「只有后台模式」**：`Agent` 工具移除 `run_in_background` 参数，子 Agent 一律后台执行——底栏抽屉是它们的唯一呈现，内部过程不再渲染进主 Agent 的消息区（前台同步执行路径已删除）。入参校验（缺 `prompt` / 缺 `subagent_type` / agent 定义不存在 / fork 缺父消息）全部前置，保证模型拿到可处理的错误；并发上限仍为 3；`timeout_secs` 现在显式声明在工具 schema 中（省略或 0 表示不设超时，超时熔断标为 `✗ timeout`）。旧会话里已落库的内嵌分组仍可正常回放。
- **fork 与普通子 Agent 合并为同一条构建路径**：`execute_fork` 的内联构建（约 100 行）删除，fork 复用 `build_agent_from_def`，只保留「注入父级消息 + 包 fork 指令 + 记录分叉点」三个特例；顺带补齐后台任务原先漏掉的 `SubagentStart` hook，`wants_llm_call_payload` 载荷委托改为按实际投递路径条件化（见下方 Fixes）。

### Fixes

- **独立审计复核发现的四处缺陷**：（1）抽屉承载的后台分组剔除判据原先用「`subagent_sessions` 是否为空」作代理，最后一个后台任务完成并被回收后池子归空 → 判据失效，冻结的 `◐ Agent(...)` 卡片会漏回主消息区（底栏抽屉同时是空的，自相矛盾），现改为粘性的 `bg_drawer_seen`（首次登记后台子 Agent 时置位、仅新会话/切 thread 复位，历史回放的归档卡片照旧保留）〔后续演进：该标志本身过度剔除 `/rewind` 的历史重放，已在 v0.6.131 改为在活跃轮次尾部产地剔除并删除此标志〕；（2）子会话回收原先挂在「被摘掉的那一行」上，而行可能已被 `poll_agent` 先摘掉（已停止且结束超过 3s 的行只摘行、留会话），导致会话永久不可达，现回收键回退到 `child_thread_id` 并要求会话已终态；（3）`started` 载荷缺 `isBackground` 时原先默认按前台处理，会把子 Agent 内部过程二次投递进主消息区，现默认按后台；（4）`BackgroundEventHandler` 的 `wants_llm_call_payload` 无条件转述父 handler 声明，而事件实际走会话独立通道时父 handler 根本收不到，导致子 Agent 每次 LLM 调用白拷贝整份历史（下游丢弃 `LlmCallStart`），现仅在事件真的会走 `fallback` 时转述。
- **正在查看的子 Agent 结束时不再抽走视口**：此前完成事件会无条件清空聚焦并摘掉抽屉行，用户正在阅读的内容会「闪走」。现在若用户正在该视口内，视口与抽屉行原地保留（行内 `✓ completed`、圆点与完成标记转绿），按 `Esc`/`Enter` 离开时才回收会话句柄与抽屉行。同时修掉「两个 id 都为 `None` 被误判为正在查看」的幽灵行隐患。
- **抽屉与启动摘要排版配色定稿**：抽屉收敛为「亮白（游标行）+ 灰（其余）」两档前景色，**禁止任何行底色**与终端反色（原先 ↑/↓ 选中行带底色，看起来像已进入视口），青色游标下线；抽屉右侧 token 指标改为跟随流向的**单箭头**（`↓` 取最近一次调用的 output、`↑` 取 input），不再用 `↓ {输入+输出}` 合计冒充单向；启动摘要与完成行不再被注入 `· ` 前缀（原先渲染成 `· • 2 background agents launched …`、`·   ├── …`），改为对齐的 `  ├── 任务` / `  └── 任务` 树形块。
- **`peri/subagent_lifecycle` 通知显式登记**：该通知不带 `notifications/` 前缀，客户端原先按前缀匹配 → 掉进未知通知被丢弃，导致抽屉整块静默失效（服务端一直在发、界面永远为空）。现按方法名显式登记并有回归用例守住。
- **子任务标题与分组标签修正**：标题优先取 `Agent` 工具的 `description`（缺失时才退回 prompt 并跳过 `【…】`/`[…]` 纯指令行），不再把注入给子 Agent 的语言约束当成任务名；分组标签只在真 fork 时写 `fork`，漏参失败调用写 `unknown`，报错分组的指示器改为 `✗` + 红色，不再出现「绿勾 + 红错误行」。同时修正子 Agent 完成后返回给模型的提示：不再指引模型调用并不存在的 `Agent(action="status"|"cancel", task_id=…)` 参数，而是说明抽屉里的管理方式。
- ACP 统一透传来源 ID，生命周期通知单通道发射，主任务结束后继续处理后台事件与审批；子任务完成后回流结果供主任务综合。子任务使用独立持久化线程，会话恢复默认不挂载历史抽屉；并发文件修改检测冲突。

## v0.6.129 — 2026-10-13

### Fixes

- **`@` 文件候选面板立即显示并限制列表规模（#463）**：输入单独的 `@` 即打开面板，默认只枚举当前目录，目录优先、名称排序，最多保留 15 项，不递归扫描整个项目。继续输入关键词可搜索子目录及默认列表外的文件，200ms 防抖保留最后一次输入；被截断的候选及进入新目录前的结果不作为完整过滤缓存。面板最多显示 10 行，按输入框上方可用高度缩小并保持选中项可见，标题显示可见范围；新增搜索中、空目录、无匹配的中英提示。搜索期间清空旧候选并阻止 Enter 误提交，保留方向键选择、Tab/Enter 补全和 Esc 关闭。30 项局部测试覆盖 500 文件上限、中文提示、小终端、快速输入、缓存及键盘链路。

## v0.6.128 — 2026-10-13

### Fixes

- **修复 Windows 下 `cc-code update` 在运行中被误报为 UTF-8 错误（#453）**：`cc-code` 正在运行时执行 `cc-code update` 会失败并报 `stream did not contain valid UTF-8`，实为两层问题叠加：其一，`scripts/install.ps1` 用 `Copy-Item -Force` 覆盖便捷副本 `~/.cc-code/cc-code.exe`，而该 exe 正在运行时被 Windows 文件锁占用 → `IOException`，配合脚本 `$ErrorActionPreference = "Stop"` 直接中止，导致 `current-version.txt` 与便捷副本都未更新；其二，该失败抛出的是中文本地化错误（GBK 字节），而 `update.rs::stream_output` 用严格 UTF-8 的 `BufReader::lines()` 读取子进程输出 → 解码失败，把真实错误整个盖住。现 `update.rs` 改为容错解码逐行读取（`String::from_utf8_lossy`）并在 Windows 子命令前置强制 `[Console]::OutputEncoding = UTF8`；`install.ps1` 便捷副本更新改为锁安全：先复制，失败则把被占用的旧 exe 重命名到 `*.old.<时间戳>` 再复制（对齐 `npm/install.js` 的 `replaceBinary`），仍失败只告警不中止，保证 `current-version.txt` 正常写入。
- **「回到最新」浮层按钮改为按输入框白条居中（#458）**：此按钮原先按「消息区宽度减去最右 1 列（滚动条预留）」居中，相对输入框上方那条整宽白条会整体左偏约 1 列，用户反馈「看着不居中」。现改为以输入框矩形（白条整宽）为居中基准，左右留白对称（80 列下 x=28，左右各 28）；仅视觉调整，显隐、命中区与滚动状态不变。

## v0.6.127 — 2026-10-12

### Features

- **新增「回到最新」浮层按钮（#448）**：鼠标/键盘滚动离开消息区底部且内容溢出时，在消息区最后一行居中显示「↓ 回到最新」浮层按钮；点击按钮或按 `End`（输入框为空）回到底部后按钮自动消失，离开底部期间有新内容（新消息或流式输出）时文案切换为「↓ 有新活动」。按钮为覆盖式浮层，复用既有 `scroll_follow` / `scrollbar_max_offset` 滚动状态，不改变消息区布局与滚动位置；面板/弹窗激活时隐藏且不拦截指针。

### Fixes

- **补齐语言检测、TUI 与 CLI 国际化（#314、#315、#316）**：已保存的 `config.language` 优先；未保存时按 `LC_ALL` → `LANGUAGE` 偏好列表 → `LC_MESSAGES` → `LANG` 选择支持的 `en` / `zh-CN`，`C/POSIX` 消息 locale 忽略 `LANGUAGE` 并保持英文，未知语言回退英文。`/help` 标题、别名、Skills 与快捷键、命令错误、shell 输入提示、空历史 rewind、状态面板和 `/gc` 诊断输出接入 Fluent；命令 dispatch 时刷新描述缓存，修复语言切换后的旧描述。CLI 根命令及嵌套子命令的短/长帮助、格式/范围解析错误、settings 警告和插件文字输出使用同一套语言资源，JSON 字段与执行行为保持原契约。新增语言优先级、双语 CLI 帮助、界面反馈及语言切换回归测试。

## v0.6.124 — 2026-10-12

### Fixes

- **npm postinstall 支持 Windows 进程运行中热替换二进制与历史备份清理（#430、#431）**：在 Windows 环境下，当 `cc-code` 处于运行中时（如在会话内更新或有其它会话未退出），可执行文件具有内核文件锁，npm 安装时的 `node install.js` 直接调用 `unlinkSync` 会抛出 `EBUSY`/`EPERM`，造成全局安装失败回滚。现引入 `replaceBinary` 文件锁退避策略：常规删除失败时，自动将旧二进制重命名为 `${finalPath}.old.<timestamp>` 腾出路径并放入新解压的二进制，实现平滑热替换；同时新增 `cleanOldBinaries` 在安装时顺便尝试清理历史已退出释放的 `.old.*` 备份文件。
- **Jev 规则磁盘缓存单文件归一化、人性化目录命名并解耦模型签名（#433、#434、#436、#437）**：Jev 规则磁盘缓存此前采用「索引 + 内容」两级冗余文件且目录名为 64 位无序哈希，排查困难且切换模型时会强制重新提炼。现彻底重构为一体化架构：其一，落盘彻底废除 `*.index.json`，元数据（生成时间、项目路径、模型名、来源文件指纹）与规则全文一体化写入单文件 `{signature}.json`；其二，目录名优化为人性化的 `{项目名}-{8位短哈希}`（如 `my_project-a1b2c3d4`），直观可辨；其三，缓存签名计算剥离 `provider` 与 `model`，纯由规则文件内容与提示词决定，实现强模型提炼的优质规则跨模型全复用，用户想重新提炼直接删除对应单文件即可。

---

## v0.6.123 — 2026-10-12

### Fixes

- **Bash 运行状态行显示模型请求的 `timeout`，而非硬执行上限（#428）**：`Running… (Xs)    (timeout Nm)` 中的 `timeout` 此前取自 `execution_timeout`（硬执行上限，默认 10m），而模型传的是 `timeout` 参数（前台等待期限，默认 2m）——传 `timeout=300000`（5 分钟）时状态行仍显示 `10m`，标签与展示字段不是同一个，容易误判为「参数没生效」。现将 `timeout_ms` 贯通 `AgentShellRegistration`/`AgentShellSlot`，`MessageViewModel::ToolBlock` 与 `ShellRuntime` 的 `execution_timeout_ms` 字段重命名为 `timeout_ms`，状态行改为取模型传入的 `timeout`（按分钟展示 `2m`/`5m`）。执行与超时语义完全不变。

### Docs

- **README 把 JEV 语义门升格为 Auto 模式重点宣传（#426）**：README（中英）对默认 Auto 权限模式原先只有一行泛称 `auto-classifier`，既未出现 JEV 之名，也未说明它是独立的 LLM 判定服务（默认模型 `openrouter/typesafe/jev-1.13`，走独立端点/密钥）。现新增独立小节「Auto Mode: The JEV Semantic Gate」/「Auto 模式：JEV 语义门」并前置到 Core Capabilities 之前，同时在「Why cc-code?」对比表新增「Safety Gate」一行、Core Capabilities 的 HITL 行改写、顶部导航加锚点，中英一一对应。

## v0.6.121 — 2026-10-12

### Performance

- **diff 缓存加字节预算，`/gc` 补统计渲染缓存与 diff 缓存（#420、#421）**：`/gc` 的「已知合计」此前只有 ~5.9 MB，而 `mimalloc allocated` ~50 MB，存在约 44 MB「未识别」。排查发现两处盲区：其一，`DIFF_CACHE`（`cc-widgets/src/diff/mod.rs`）与 `RENDER_CACHE`（`cc-widgets/src/diff/renderer.rs`）只按条数限流（64 条），但单条可携带接近 `MAX_DIFF_SIZE_BYTES`（1 MB）的文本，实际上限不可控（理论 ~64 MB／每缓存），且完全不在 `/gc` 统计内；其二，渲染线程 `RenderCache`（整段对话渲染行 `lines` + `wrap_map` 逐行纯文本副本与字符宽度）同样未被统计。现新增 `ByteBudgetCache`（条数 + 字节双重上限的 LRU），两个 diff 缓存各设 **8 MB 字节预算**，超预算按 LRU 淘汰（未命中重算，行为不变）；`/gc` 新增 `estimate_render_cache_heap` 与 `diff_cache_stats()` / `render_cache_stats()`，把渲染缓存与两个 diff 缓存计入「已知合计」。剩余「未识别」收窄到语法高亮引擎（SyntaxSet/ThemeSet）、tokio、tracing 与分配器元数据。顺带修复 `renderer.rs` 一处既有注释乱码。

## v0.6.120 — 2026-10-10

### Fixes

- **Windows 传统 CMD 控制码刷屏与星形缺字修复（#415）**：传统 CMD 控制台（conhost）启动后 stdout 的 VT（虚拟终端）模式可能丢失，导致 crossterm 缓存的 ANSI 能力与实际模式不一致——输出退化为控制码刷屏、星形 spinner 缺字（缺字仍占一列却无法被现有列宽探针识别）。现于输出前补齐 VT 必要位并记录恢复、清屏重绘（保留其他控制台模式），`terminal_title_ops`/`terminal_title`/`panel_memory` 保护标题输出与编辑器返回路径，`terminal_backend` 区分原生控制台与 ConPTY 使用不同 ASCII 动画帧并保持逻辑帧原文。同批修复无控制台/重定向环境（如 CI）下 VT 恢复失败提前返回、导致 `last_terminal_title` 缓存未记录与单元测试断言失败的问题（改为先记录缓存状态再执行平台相关 VT 恢复）。（#415）

### Docs

- **活文档与代码漂移校准（#417）**：对照最新代码校准 TUI 命令数（29）、系统提示词段落文件数（14）、核心工具数（11）、cc-widgets 通用组件数（15）与 ReAct 迭代上限（核心默认 10 / 构建 500）；修复 `docs/README.md` 中 7 处指向不存在文件的断链，并在 README 仓库结构树补齐 `TUI-STYLE.md`、`DEVLOG.md`（中英对齐）。（#417）

## v0.6.119 — 2026-10-10

### Fixes

- **手动 `/compact` 摘要补齐 `<system-reminder>` 包裹，界面恢复折叠（#413）**：手动 `/compact` 与自动 compact 各自复制了一份摘要格式化逻辑，手动路径漏掉了 `<system-reminder>` 包裹。而 TUI 依赖该标签决定渲染方式——有标签时摘要折叠成一行「📋 上下文已压缩」，无标签时则被当作普通用户消息把整段摘要铺在界面上；该消息持久化后，load/resume 同样以未折叠形态重现。现将摘要构造抽取为公共函数 `build_compacted_messages`（统一负责 `<system-reminder>` 包裹 + Human 消息构造 + 拼接 re_inject 消息），自动路径（`cc-middlewares/src/compact_middleware.rs`）与手动路径（`cc-acp/src/session/command/compact.rs`）共用同一实现，消除两条路径的格式漂移，并修正「与 auto-compact 路径对齐」的误导性注释。补测试断言两条路径产出的摘要消息结构一致。

## v0.6.118 — 2026-10-10

### Fixes

- **Jev 规则磁盘缓存改为多行 JSON 输出，提升可读性（#412）**：Jev 安全规则的磁盘持久化缓存（`~/.cc-code/jev/peri-<项目哈希>/<规则哈希>.json`）此前用 `serde_json::to_vec` 落盘为**紧凑单行** JSON——规则正文动辄数千字符全挤在一行，用户直接打开查看规则时几乎无法阅读。现将 `write()` 的序列化改为 `serde_json::to_vec_pretty`（2 空格缩进），规则正文文件与 `<签名>.index.json` 索引同步美化为多行。内容哈希对**落盘字节**计算（`digest(&bytes)`），格式化前后各自自洽，缓存仍能正常命中；存量旧缓存因文件名（哈希）与格式化后不一致会 miss 一次并重新提炼，无功能影响。仅影响磁盘落盘格式，内存缓存与 Jev 判定逻辑不变。

## v0.6.117 — 2026-10-10

### Fixes

- **Windows 全局入口直起 exe，修复 npm 安装下 Ctrl+C 直接退出 TUI（#410、#411）**：Windows Terminal（ConPTY）下敲 `cc-code`，npm 全局 wrapper（`<prefix>/cc-code.cmd|.ps1`）由 npm 依据 `package.json` 的 bin（指向 node 脚本 `bin/cc-code`）自动生成，再经 node 以 `execFileSync` 拉起真正的 `cc-code.exe`。Ctrl+C 的 `CTRL_C_EVENT` 会广播给整个控制台进程组（node + `cc-code.exe`），`cc-code.exe` 内部虽用 `SetConsoleCtrlHandler` 拦截了信号（返回 1 阻止默认终止，注入 KeyEvent 走应用层中断 / 空闲双击退出），但 node 父进程没有 handler、按默认行为被直接终止，`execFileSync` 的同步等待随之崩断，把 `cc-code.exe` 一并拖死——表现为 agent 任意状态下按 Ctrl+C 都直接退出，日志在 streaming 中戛然而止、无任何清理记录。现于 `install.js` 的 Windows postinstall 阶段新增 `overwriteNpmGlobalWrapper()`，把 npm 全局入口改写为**直起 `bin/cc-code.exe`**（相对 prefix 根引用，避免硬编码绝对路径），去掉 node 中间层后进程组内只剩 `cc-code.exe`，`SetConsoleCtrlHandler` 正常生效。改写为防御性实现：仅在 exe 存在且能定位到 npm 全局 wrapper 时才覆盖，任何失败都不阻塞安装（此时 exe 同目录 `bin/cc-code.cmd|.ps1` 仍可直起）；`bin/cc-code` node 脚本与非 Windows 路径行为不变。已实机验证：全局入口改为直起 exe 后 Ctrl+C 不再直接退出，TUI 恢复「Ctrl+C 中断 agent / 空闲双击退出」的设计行为。

## v0.6.116 — 2026-10-10

### Fixes

- **Schema 熔断改为滑动窗口计数，修复交替错配逃逸（#404、#408）**：v0.6.110 引入的 Schema 熔断器在**真实失败模式**下从不触发——模型常在多个工具之间交替把参数配错（配错一次 `WebSearch`、配错一次 `WebFetch`、再配错一次 `WebSearch`），且失败之间夹杂成功调用。原因有二：其一，计数口径是「连续失败」，而 `reset()` 在**任意工具**成功时都会清空跨工具聚合计数，聚合阈值 3 因此永远凑不满，单工具阈值 2 也因工具交替而停在 1；其二，`TOOL_SIGNATURE_HINTS` 只有单向条目（表内没有任何一项指向 `WebSearch`），导致把 `query`/`num_results` 打给别的工具时静默无提示，模型在一侧收到「改用 WebFetch」、在另一侧却收不到任何反馈，被提示表**来回推入震荡**。现熔断计数改为**滑动窗口**口径（窗口容量 6，单工具与跨工具计数均自窗口派生，不再单独维护计数器）：`reset()` 只复位该工具的退避状态、**不再清空窗口**，成功调用同样占用窗口位以推动旧失败自然淘汰；同时补全反向条目（`query`/`num_results` → `WebSearch`、`old_string`+`new_string` → `Edit`、`content`+`file_path` → `Write`）。实测以真实 trace 的原始调用序列逐条喂入熔断器，此前 3 次 schema 失败注入 0 次提示，修复后触发 `PerTool { tool_name: "WebSearch", count: 2 }`。

## v0.6.115 — 2026-10-10

### Fixes

- **Jev 规则提炼超时按阶梯重试并改用低思考档，修复磁盘缓存从未落盘（#405、#406）**：v0.6.114 引入的规则提炼持久化缓存（#398、#399）在真实环境里**从未生效**——`~/.cc-code/jev/` 目录始终不存在。三个根因叠加，使提炼结果恒为「不完整」而永远进不了「仅持久化完整非空结果」的分支：其一，提炼调用继承了会话的扩展思考档（`effort=xhigh`），实测单块耗时被拖到 18–73 秒；其二，超时被当作「块太大」去做**对半递归拆分**，而超时的成因是网关慢、并非输入过大，切小只是拿同一时限再赌一次，还把一次等待放大成 7 次（实测单个加载器的一次 `ensure_loaded` 内触发 14 次调用，突变测试测得旧逻辑实际 28 次）；其三，提炼时限默认 15 秒低于实测单块耗时。现提炼改用独立低思考档（`effort=low`、`budget_tokens=1024`，不继承会话配置），实测单块耗时降至 10–15 秒、输出 token 由 6k 级压到 2.5k 级且方差收敛；超时改为**时限阶梯**——首试时限后放宽 2 倍再试一次（默认 15s → 30s），并新增失败原因区分，**超时不再进入对半递归**，该能力仅保留给「回复不可解析 / 为空」这类切小确实有效的失败。提炼时限默认值同步上调至 30 秒。若将来把提炼思考档改为可配置，**必须**将其纳入缓存签名，否则会命中旧档位算出的结果（代码内已留注记）。

## v0.6.114 — 2026-10-10

### Features

- **Jev 安全规则提炼磁盘持久化缓存（#398、#399）**：Auto 模式首次门控将项目、个人、全局规则与 hook 的提炼结果按完整来源签名进行 SHA-256 内容寻址持久化缓存，存储至 `~/.cc-code/jev/peri-<项目哈希>/<规则哈希>.json`，应用重启后跨会话命中缓存即可直接跳过耗时的规则提炼 LLM 请求；来源签名严格覆盖规范化项目路径、展开引用后的完整规则正文、模型 provider/id 与提示词参数；采用文件系统原子写入与所有者权限保护，读取校验版本与内容哈希，损坏自动优雅降级重新提炼。
- **排队消息快捷键优化为 Ctrl+Enter 发送与 Ctrl+X 删除（#400、#401）**：排队消息的操作快捷键优化为 `Ctrl+Enter` 立即发送、`Ctrl+X` 移除排队消息，解除与其他输入态快捷键的潜在冲突，提供更顺畅的输入流水线交互。

### Fixes

- **用户全局指引多候选回退与 Jev 数据源归一（#402、#403）**：修复此前 System Prompt 指引注入中用户全局层硬编码单一文件 `~/.cc-code/AGENTS.md`，导致配置在 `~/.claude/CLAUDE.md` 的个人全局规则无法注入上下文的缺陷；引入有序候选回退列表（`~/.cc-code/AGENTS.md` -> `~/.cc-code/CLAUDE.md` -> `~/.claude/CLAUDE.md` -> `~/.claude/AGENTS.md`），空文件不遮蔽后续候选，自动穿透至有效规则；抽象统一方法 `load_user_global_instruction`，使 Prompt 指引注入与 Jev 安全门规则提炼（`read_global_content()`）彻底对齐同一加载管线。

## v0.6.113 — 2026-10-10

### Fixes

- **交互弹窗 Ctrl+C 中断保护与审批取消及时响应（#396、#397）**：修复提问（Questions）和工具审批（Approval）弹窗此前单次按下 `Ctrl+C` 直接退出 TUI 的问题，改为向 Agent 发送取消中断（`session/cancel`）并解除 transport 等待，保留 TUI 会话且清空退出确认状态；修复配置向导退出缺少防抖的问题，复用普通模式 100ms~2s 双击退出逻辑；在批量 `before_tool` 工具等待中增加取消优先分支，使长时间工具审批在用户中断时可立即响应，保持工具延迟写入约束；后续或迟到的交互请求自动标记取消，避免二次弹出孤立弹窗。
- **PHP 语法高亮内存缩减与空闲工作线程堆内存自动回收（#394、#395）**：将 syntect 代码高亮引擎从 `default-fancy` 切换为静态编译的 `default-onig`（Oniguruma），解决 PHP 等语法正则在 fancy 引擎下引发的大量常驻内存开销（独立测试中单段 PHP RSS 从 89.6 MiB 降至 15.6 MiB，整段会话文本从 118.4 MiB 降至 17.5 MiB）；在 Windows 平台通过 `mi_option_set` 注入有效的 mimalloc purge 参数，并在 Tokio runtime 的 `on_thread_park` 回调中接入工作线程空闲堆回收机制（每线程至多 1s 回收一次）；修正 `/gc` 命令与内存诊断在 resident、metadata、RSS 差额及消息数统计上的口径。

## v0.6.112 — 2026-10-10

### Features

- **消息区底部 Todo 列表默认最多展示 5 项并折叠溢出统计（#392、#393）**：在消息区底部 Spinner 关联的 Todo 列表区域引入 `MAX_VISIBLE_TODOS = 5` 上限。当存在大量待办任务（例如 8~10 个）时，不再全量平铺占满垂直视口，仅渲染前 5 项，超出部分折叠为一行优雅统计（例如 `    ... +3 pending`），并自适应统计 `pending` / `completed` 数量；同步重构 `spinner_extra_count` 及 `todo_render_line_count`，使多任务时的行数计算从无界增长收敛为最多 6 行（5 任务 + 1 统计行），保障视口裁剪、滚动条与实际渲染行数精确对齐。

## v0.6.111 — 2026-10-09

### Features

- **状态栏第二行改为「最近工具」实时摘要（#390）**：原来第二行的运行中工具段只在执行期间存在，且受三个限制——`poll_agent` 每帧把 ACP 通知一次 drain 干净，Read/Glob 这类毫秒级工具的 ToolStart + ToolEnd 常落在同一帧，`◐ Read : x.rs` **一帧都渲染不到**；摘要来源是 11 个工具的白名单，Agent / TodoWrite / AskUserQuestion / MCP 只有裸名字；顺序是「老在左」，最新开始的排在最右。现改为由 `AgentComm.recent_tools` 驱动的一行流水：最新在最左、最多留 2 条（第 3 条挤掉最老的），条目显示时长取 `max(实际执行时长, 300ms)`——快工具垫到 300ms 后消失，慢工具执行结束即刻消失，工具结束只让右侧聚合计数 `✓ Name ×N` +1、不再生成带摘要的完成条目。摘要覆盖扩展到全部工具（AskUserQuestion 取首个问题、Agent 取 description、TodoWrite 显示任务数、其余取第一个非空字符串字段），字符上限由 20 提到 30（首版值），截断仍保持路径语义；`◐`/`✓`/工具名/摘要配色统一、不跟工具身份色。第二行强制单行不折行，整行超宽时按显示列宽（unicode-width）在行尾 `…` 收口，不再被 `Paragraph` 静默裁掉。

## v0.6.110 — 2026-10-09

### Fixes

- **Schema 熔断器跨工具聚合与连续失败按错误类型聚合（#379）**：修复模型在不同工具间轮换猜错参数时单工具计数永远达不到阈值（2 次）导致的熔断逃逸缺陷，新增跨工具聚合连续失败追踪（阈值 3 次）与指数退避机制；修复连续失败检测按完整错误文本做 key 导致参数名差异稀释计数的缺陷，引入类型化 `ToolErrorKind` 枚举并将 key 优化为 `(tool_name, error_kind)`；弃用脆弱的字符串嗅探，在参数校验失败点精准抛出 `AgentError::ToolSchemaValidationFailed` 并结构化传递；调整告警写入时序，确保所有 `ToolResult` 紧随 `AiMessage` 写入后再追加 `System` 提示，杜绝孤立工具结果风险。

## v0.6.109 — 2026-10-09

### Features

- **动词流光动效与纯时间驱动思考状态词色温阶梯（#387、#388）**：参考 Codex CLI 物理余弦衰减模型，在 `cc-widgets` 实现动词独立流光（Shimmer），以 5.0s 为周期舒缓掠过 1.6s 抛光流光（同色系提亮 45%，绝不产生刺眼纯白反差），作为长任务与长 Bash 执行期间的生命体征心跳信号，防止进程假死焦虑；思考状态词与动词动静解耦，状态词完全不闪烁，纯按时间流逝从浅灰逐步加温至琥珀金（0~2.5s 浅灰 `#999999` ➔ 2.5~5s 柔白中间色 `#D0D0D0` ➔ 5~15s 动词暖橙 `#EB9F7F` ➔ 15~60s still thinking 浅金 `#FFD966` ➔ >=60s deep in thought 琥珀金 `RGB 255,152,0`），长 Bash 场景维持 8.0s 极低频独立流光守候，状态词定格显示已结束的思考耗时（置灰静止不抢戏）。

### Fixes

- **ASCII 降级表补 `⎿`（U+23BF）（#386）**：解决在异常列宽终端上工具行前缀因缺少映射降级为问号的问题。

## v0.6.108 — 2026-10-09

### Performance

- **`LlmCallStart` 载荷按需构造，无订阅者不再全量克隆消息历史（#369）**：`llm_step.rs` 在每轮 LLM 调用前无条件 `state.messages().to_vec()`，把整个消息历史（含工具结果正文、图片 base64）深拷贝一份，仅用于构造 `LlmCallStart` 事件的 `messages` 字段。该克隆发生在 `emit()` 的订阅者判断**之前**——Langfuse 未启用时照常执行，长会话下每轮 MB 级、再乘以 ReAct 迭代次数，为无人读取的数据付 O(轮数 × 历史大小) 的分配成本；#306 只修掉了 tracer 侧的第二次深拷贝。由于 `LlmCallStart.messages/tools` 的唯一真实消费者是 Langfuse tracer（TUI 与 ACP mapper 均丢弃该事件），现按「按需快照」实施：`AgentEventHandler` 新增 `wants_llm_call_payload()`（默认 `false`），executor 据此决定是否构造载荷——`false` 时发空载荷、跳过全量拷贝。`cc-acp` 的 `FnEventHandler` 闭包替换为 `PumpHandler`，以「Langfuse 是否启用」声明需求；`cc-middlewares` 的 `SourceAgentIdHandler`（子 Agent 事件包装器）委托 inner 的声明，避免子 Agent 的 Langfuse 输入快照丢失。

### Fixes

- **用户 `!` 命令块渲染对齐工具结果行（#384）**：TUI 中用户直接执行的 `!` shell 命令块与工具结果行的缩进/前缀风格不一致，现统一对齐，消除同一输出区域的视觉割裂。

## v0.6.107 — 2026-10-09

### Features

- **紧凑审批面板与完整参数展示（#368）**：审批面板此前将 Bash 参数单行截断、批量工具重复展示选项与快捷键，长脚本难以核对。现按内容收紧布局、完整换行展示参数（Bash 保留换行/缩进与中文显示列宽，Edit 展示上下文与增删对比），批量显示当前位置与三类计数，没有内部滚动区、超高内容优先当前工具并明确提示剩余未显示行数，快捷键固定在底部；仅改 UI/文案/测试，权限判定、父子 Agent 限制、会话审批记忆、ACP 返回与键盘处理不变。

## v0.6.106 — 2026-10-09

### Features

- **指引文件分层合并，加载模型对齐 dsh（#357）**：项目同时存在 `AGENTS.md`、`CLAUDE.md` 或多级目录指引时，原实现会**漏载规则**。现按项目根 → 工作目录逐层收集同层候选依次加载，记录 provenance（来源路径），同目录按内容去重，并在 `session/new` 时冻结结果（`frozen_instructions`）。用户全局层由旧的 `~/.claude/AGENTS.md` 迁移至 `~/.cc-code/AGENTS.md`。空文件跳过、换行归一；大文件有界读取（单文件默认 1 MiB、最终注入默认 256 KiB），中文切边安全；递归 `@import` 共享输出预算，缺失/不可读/循环引用保留占位符。审计修复：空指引也保存冻结快照；正确解析含 `..` 的 cwd 并保留发现路径供 excludes 使用；候选先内容去重再登记路径，避免别名挡住后续目录的规则（另见 `spec/global/domains/agent-instructions.md`）。
- **子 Agent 继承父权限，消除委派绕过审批（#357）**：Auto 模式下，普通、后台与 fork 子 Agent 现在**共享父级权限模式、Jev 门、规则加载器、分类器及会话审批记忆**，修复了「委派给子 Agent 即可绕过工具审批」的问题。父保留允许 / 拒绝 / 询问三态；子只有允许 / 拒绝，不确定或服务失败默认拒绝，规则提炼失败、不完整或取消也可被识别。检查覆盖真实工具名、间接工具目标（`ExecuteExtraTool` 解包）、工具限制及实际执行目录，并禁止递归委派。
- **HITL 审批界面同时提供三档选择（#357）**：审批弹窗同时显示「同意本次 / 本次会话同意 / 拒绝」，上下键选择、Enter 提交、Tab / Shift+Tab 切换工具、Esc 全部拒绝；滚动保留当前工具的三项选择，参数按终端列宽截断，中英文同步。会话记忆按工具类型细化：本次批准不记忆；文件按工具与路径，Bash 按完整命令 + 执行目录 + 分支，其他工具按完整参数；明确禁止规则优先于记忆。

### Fixes

- **`/export` 导出不再截断工具调用信息（#363）**：导出的 Markdown/PlainText 中，工具调用参数被 `chars().take(200)` 一刀切——真实日志中 210 次 Bash 调用有 **156 次（74%）被切在正好 200 字符**，JSON 未闭合、命令从中间断掉；`Write.content`、`Edit` 的 `old_string`/`new_string` 同样受影响。现去掉截断、完整输出参数 JSON；同时加固 `ContentBlock::ToolResult` 分支（原只写行数统计，改为输出完整正文并标注 `is_error`），并按正文最长连续反引号自适应围栏长度，防止 heredoc 脚本内容破坏 Markdown 结构。（详见 [#362](https://github.com/cc-claws/cc-code/issues/362)）

## v0.6.105 — 2026-10-08

### Fixes

- **日志文件打不开不再 panic，降级到 stderr（#354）**：启动 `cc-code` 时若 `~/.cc-code/logs/{service}.log` 因 ACL 被写坏（空 DACL）而无法打开，`subscriber.rs` 的 `.expect("cannot open log file")` 会**直接 panic 掉整个进程**——日志只是诊断设施，不该是启动硬依赖。现抽 `resolve_log_writer(log_path) -> BoxMakeWriter`：打开失败时 `eprintln!` 警告并退回 `std::io::stderr`（json / 非 json 两条分支共用同一 writer 类型）；`ensure_utf8_bom()` 失败静默忽略（BOM 仅为显示优化）；`set_global_default` 失败降级为提示。修复后日志文件 ACL 坏了也能正常启动。

### Refactoring

- **统一英文内置指令并优化任务执行约束（#356）**：统一 14 个主模板、4 个内置 Agent、核心工具与参数说明、Skills、ACP 命令、压缩/回顾及审批模型的英文指令。清理「四行/一词回复」「编辑后停止」等固定限制，明确授权范围、持续执行、完成结果与验证证据，规定审批与拒绝不得被工具切换绕过。工具说明与实现对齐：Read 默认分页、32 MiB 文件上限、未实现的 PDF 页码；Write/Edit 不再宣称强制先读校验；Bash 使用实际 shell/timeout 契约；Agent 区分独立上下文与继承快照、不承诺 worktree 隔离。Deferred 工具目录按名称排序、每项只保留首个非空描述行（≤160 Unicode 字符），完整描述与 schema 按需经 `SearchExtraTools` 获取。同时修复 HITL 提示段落的开关复用运行时 `is_yolo_mode`（此前默认审批开启却未注入审批说明）。模型可见文本量：核心工具描述 −40.9%、内置 Agent 定义 −31.9%。



### Features

- **Markdown 缓存内存统计（#351）**：`/gc` 此前只显示 Markdown 缓存**条数**（`markdown_cache: 1024/1024 条`），无法判断其字节占用，不足以评估内存节省空间。现新增 `MarkdownCache::stats()`（单次加锁快照，**不克隆解析产物、不提升 LRU 次序、不改缓存策略**），按 `Text.lines` / `Line.spans` / 链接数组及**自有字符串 `capacity()`** 估算堆占用，输出总量、平均/最大条目、渲染行数与 Span 数，并把估算纳入 `/gc` 的「已知合计」；口径明确标注「不含 LRU / 分配器开销，非 RSS」。同时把「未识别」注解由「非泄漏」改为更严谨的「**余量来源待定位，不能据此判断是否泄漏**」，并把原始字节字段经 tracing 输出。**注**：本版仅补统计，**未**实施字节预算 / 容量下调（另见 `spec/issues/2026-10-08-markdown-cache-memory-accounting.md`）。

### Refactoring

- **移除 `~/.peri` 兼容，应用数据统一 `~/.cc-code`（#349，破坏性）**：项目已是 cc-code，不再兼容改名前的旧主目录。此前 #289 为「老用户数据不丢失」保留了「新优先、旧回退」的**逐文件**回退，且具粘性——只要某文件只在 `~/.peri` 就一直使用旧路径（实测 `input-history.json` / `oauth_tokens.json` 长期落 `~/.peri`）。现删除 `cc-agent/src/app_home.rs` 的 `legacy_app_home_dir(_in)`，`app_data_path_in` / `app_data_dir_in` 一律返回 `~/.cc-code/...`；`cc-tui/src/main.rs::inject_env_from_settings` 只读 `~/.cc-code/settings.json`；并清理各处陈旧注释与用户可见报错文案（含 `acp_stdio.rs` 的 provider 缺失提示）。**破坏性变更**：只在 `~/.peri` 存在的数据文件不再被读取（用户需自行迁移）；新写入一律走 `~/.cc-code`。`hitl/jev/policy.rs` 敏感目录名单中的 `.peri` 予以保留（若用户机仍存在该目录，继续阻止工具读取，属安全而非兼容）。

## v0.6.103 — 2026-10-08

### Fixes

- **详细模式运行中工具头前缀不再随指示器闪烁左移（#343）**：详细模式（Ctrl+O）下查看运行中的超长命令时，工具头前缀 `● Bash(` 会随运行指示器**闪烁而左右抖动**——亮帧显示 `● Bash(...`，熄灭帧开头 `● ` 消失、整行左移（观感为「看不到工具名前缀」）。根因三处叠加：`format_indicator()` 让运行中指示器在 `●` 与 `" "` 间闪烁；详细模式 header 走 `wrap_full` 折行；`wrap_line_spans_rich()` 会 **trim 每段行首空白**——熄灭帧首段是空格被 trim，`指示器 + 分隔空格` 前缀整体丢失。现为折行核心增加「保留首段行首空白」路径（`trim_first_lead` 仅控制首段，续行行为不变），工具头 `wrap_full` 分支改用 `push_wrapped_line_keep_first_lead`，其它折行路径行为完全不变。
- **`/gc` RSS 变化符号颠倒 + allocated 差值文案方向修正（#346）**：`/gc` 输出的 `RSS: 197.9 MB → 196.6 MB (+1.3 MB)` 方向是反的——**下降**被显示成 `+`。根因是 `delta = before - after` 却只在 `>= 0` 时加 `+`，使「减少」带上了 `+`（`OS RSS` 同病）；`/gc` 的设计目标正是「消除误导指标」，符号反了等于制造新误导。现统一方向语义为 `after - before`（增加为正），新增 `fmt_signed_delta()` 输出 `+N` / `-N` / `±0` 供两处共用；`allocated - RSS` 改为带符号输出并按方向分支文案。
- **排队消息快捷键 `Ctrl+S` / `Ctrl+X` 迁移为 `Alt+S` / `Alt+X`（#347）**：Windows conhost 会把 `Ctrl+S` 当作终端**流控键**截走，按键根本到不了应用，导致「立即发送」失效。迁移为 `Alt+S`（立即发送）/ `Alt+X`（删除排队消息）。

## v0.6.102 — 2026-10-08

### Chores

- **补全版权署名与 Cargo 包元数据**：LICENSE 在上游 `Copyright 2026 KonghaYao` 之下追加本衍生作品署名 `Copyright 2026 cc-claws (modifications to the Derivative Work)`（上游版权行为 Apache-2.0 §4c 强制保留义务，未删改）；`[workspace.package]` 新增 `authors = ["cc-claws"]` 与 `license = "Apache-2.0"` 作为全仓单一数据源；7 个 workspace crate（cc-agent / cc-middlewares / cc-tui / cc-acp / cc-widgets / cc-lsp / langfuse-client）统一改为 `license.workspace` / `authors.workspace` 继承——此前仅 cc-agent / cc-middlewares 硬编码 license，其余 5 个缺 `license`，全部缺 `authors`。
- **合并 `CORE_VERIFY.md` 到 `human/TESTING.md`**：根目录 8 行的手写冒烟清单（hello 对话 / `/clear` / `/history` / 工具调用完整性 / 多轮失忆 / Ctrl+C 中断 / ask_user）零引用、未收录文档地图，易被忽略。现整理为 `human/TESTING.md` 的「核心功能冒烟清单（发布前人工走查）」段并删除原文件，内容一字未丢。
- **删除 `prompts.md`**：根目录 4 条 `/loop` 命令自用模板，零引用、未收录文档地图，且模板内容引用了并不存在的 `progress.md`。
- **`lefthook.yml` 对齐 CI**：pre-commit 的 clippy 由 `cargo clippy --all-targets -- -W clippy::all` 改为与 CI 一致的 `cargo clippy --workspace --all-targets -- -D warnings`（`-W` 只告警不拦截，是「本地 lefthook 通过、CI 变红」的根因，如 PR #339）；`check` 补 `--workspace`；移除永远空转的 `typos` 命令（`typos --ignore-hidden 2>/dev/null || true`，无配置文件且 `|| true` 保证永不失败）。

### Docs

- **修正 README 与代码不符的陈旧描述**：删除 RISC-V 支持声明（`README.md` 头部、安装平台段及 `npm/README.md` 平台表）——发布的 5 个平台均不含 riscv64（唯一构建 riscv64 的 `release-agent.yml` 因 `agent-v*` tag 从未触发）；`side-projects/` 描述由「llm-gateway 等」更正为实际的 `peri-sync`；仓库结构树把不存在的 `spec/prd/` 更正为 `spec/archive/` 并补上实际存在的 `docs/`、`human/`；Typical Workflow 中不存在的 skill `grill-me`/`improve-codebase-architecture` 更正为真实存在的 `brainstorming`；特性表「更早版本」边界由 v0.6.76 修正为 v0.6.79。
- **维护 v0.6.100 / v0.6.101 文档 + 清理当前状态文档中的 `peri-*` 残留**：CHANGELOG 补 v0.6.100 / v0.6.101 条目；README 中英特性表各 +2 条（一一对应、保持最新 10 条）；`spec/global/domains/tui.md`、`features.md`、`index.md` 同步；新增 `spec/issues/2026-10-08-detail-mode-long-cmd-running-status-overwrites-header.md` 根因分析。另修正 v0.6.95（#333）crate 改名 `peri-*` → `cc-*` 时遗漏的当前状态文档（`spec/global/`、`docs/`、crate 侧 README/CLAUDE.md 等 60 个文件）；历史快照目录（`spec/archive*`、`spec/reviews`、`docs/superpowers/*`、CHANGELOG/DEVLOG 历史条目）按规则保留不改。

## v0.6.101 — 2026-10-08

### Fixes

- **详细模式超长命令运行时，状态刷新不再覆盖 header 续行（#341）**：详细模式（Ctrl+O）下 Bash 命令超长时，ToolBlock header 会折成多行（#264 引入）。渲染线程的 tick 增量刷新仍按「header 恒 1 行」的旧假设处理状态行，导致两处故障：场景 B 写死 `lines.get_mut(1)` 更新 `Running… (Xs)` 秒数，多行 header 下命中的是命令续行——命令文本被就地改写为 `Running…` 并残留右括号，真正的状态行（下标 ≥2）因不在下标 1 而被冻结、秒数不再前进，屏幕上呈现为「两处 `Running…` 且时间不一致」；场景 A 用固定行数 `cached_line_count < 3` 判断「状态行尚未渲染」，多行 header 下行数早已 ≥ 3，判定恒为假，首次跨越 2 秒阈值时状态行永远不会出现。现改为**按内容定位状态行**（新增 `message_render::is_shell_running_status_line()`，与子 Agent 路径已有的内容定位做法一致），两个场景都不再依赖固定下标 / 固定行数。注：本问题由 #264 引入，与 #287 无关（#287 仅调整折行时的词边界回退，反而让长 token 场景更易折成多行、更易触发）。仅影响「详细模式 + 超长命令折行 + 运行中（>2s）」，非详细/短命令路径行为不变。

## v0.6.100 — 2026-10-08

### Fixes

- **`/gc` 内存诊断修正：消除误导指标 + 纳入 `view_messages` 估算（#339）**：`/gc` 输出的内存诊断存在误导性数字。P0 —— `active`/`mapped`/`retained` 语义**分平台**（jemalloc：真实活跃页 / 映射量 / 保留未归还 OS；mimalloc：`page_committed` 历史触及高水位 / `reserved` 虚拟地址 / 虚拟地址空间），旧代码用统一标签，Windows 上 `active=1392 MB` 与派生的「碎片=1332 MB」完全无用（真实 `resident` 仅 100 MB、无碎片问题）。现按 `alloc_name` 条件化标注，并给「碎片」行加忽略提示。P1 —— `estimate_messages_heap` 只统计 `origin_messages` + `completed`，漏掉 `view_messages`（含每块内嵌 `Text<'static>`），正是「未识别 59 MB」的主因。现新增 `estimate_view_messages_heap()` 遍历 `MessageViewModel` 全部变体，「已知合计」改为「消息 X + VM Y」三元展示，`origin vs completed` 完全相同标注为「设计冗余，非泄漏」，并追加注脚说明「未识别」构成（markdown 缓存 / ACP 缓冲 / tokio / tracing），明确非泄漏。附带修正 `estimate_links_heap` 的 clippy `manual_slice_size_calculation` 告警（改用 `std::mem::size_of_val`），该告警曾致 CI 三平台全红。

### Chores

- **移除 ARM32 部署包与构建链路（#340）**：删除 `deploy/peri-arm32-v0.2.0/` 与 `scripts/build-arm32.sh`——ARM32 未纳入 CI / npm 发布链路，属 peri 时代遗留。

---

## v0.6.99 — 2026-10-07

### Fixes

- **后台 shell 通知展示文案接入 i18n（#338）**：`shell_notification_display_text` 把「后台 shell 已完成/超时终止/已取消/已终止/等待输入」硬编码为中文，即使用户语言为英文仍显示中文。根因是该函数处于静态构造路径（`MessageViewModel::user/system/from_base_message*` 内部调用），拿不到 `App`/`ServiceRegistry` 上下文。现新增 6 个 `shell-notify-*` FTL key（en + zh-CN），展示文案改走 `LcRegistry::tr()`；新增进程级语言注册表（`i18n::init_global`/`global`，启动与 `/lang` 切换时同步），供静态构造路径读取当前语言；`FluentBundle` 换用 concurrent 变体使 `LcRegistry` 满足 `Sync`，可跨线程（渲染线程）安全读取。

---

## v0.6.98 — 2026-10-07

### Fixes

- **排队快捷键提示对比度提升（#335, #336）**：排队消息行尾的 `Ctrl+S send now · Ctrl+X delete` 提示用了 MUTED + DIM，在 USER_BG 背景上几乎看不清。改为 TEXT_SOFT 高亮。

---

## v0.6.95 — 2026-10-01

### Breaking

- **crate 改名 peri-* → cc-***：与上游彻底切割，6 个 workspace crate 重命名（peri-agent→cc-agent、peri-middlewares→cc-middlewares、peri-tui→cc-tui、peri-acp→cc-acp、peri-widgets→cc-widgets、peri-lsp→cc-lsp）。二进制名 `cc-code` 不变，npm 用户无感；Rust 侧依赖 peri-* 的需改名。
- **清理无用 side-projects**：删除 git-graph、agent-defect-analyzer、daytona、git-stats、llm-gateway、pty-server（保留 peri-sync，`cc-code sync` 在用）。

### Fixes

- **面板打开时 Ctrl+C 先关面板**：此前 `handle_panels` 无条件把 Ctrl+C 穿透到双击退出逻辑，面板开着时双击/长按 Ctrl+C 会直接退出整个 TUI（2026-06-24 修"面板开着退不出"时摆过来的钟摆）。现改为空闲时先关闭顶层面板（session/global），这次按键不计入双击退出；agent 运行中仍穿透中断。另过滤按住 Ctrl+C 的键盘重复事件，一次物理按下只算一次，避免长按被误判为双击退出。

## v0.6.94 — 2026-10-01

### Fixes

- **后台任务输出文件创建加重试**：`DiskOutput::spawn_writer` 建目录/建文件失败时直接静默退出，导致 `exit_signal` 触发后输出文件不存在（Windows CI 偶发 NotFound flake，如 `test_executor_hard_deadline_survives_every_background_mode`；与 #323 同一家族的 runner 文件系统问题）。现改为最多重试 5 次（100ms 递增退避）再放弃；对应测试的读盘断言改为缺失视为无输出（该测试验证的是硬期限行为）。
- **Windows CI 加 Defender 扫描排除（#323）**：ci.yml 给 `.cargo` / `target` / `TEMP` 加 Defender 扫描排除，治文件锁 flake；测试失败时上传日志 artifact 方便诊断。

### Security Fixes

- **ACP stdio 权限审批转发给客户端**：`cc-code acp` 的 `StdioBroker` 之前直接放行所有工具审批请求（且默认 `PermissionMode::Bypass`），ACP 客户端永远收不到 `session/request_permission`，HITL 名存实亡。现改为 `AcpPermissionBroker`：敏感操作以 `session/request_permission` 交给 IDE 客户端审批（allow-once / allow-always / reject-once / reject-always；allow-always 复用会话级审批记忆），客户端不支持/调用失败/未知选项一律按拒绝处理（fail-closed）；stdio 默认权限模式改为 `AutoMode`，无人值守场景仍可用 `session/set_mode` 显式切到 bypass。

---

## v0.6.93 — 2026-10-01

### Security Fixes

- **HITL 预审批不再执行 rtk 二进制（#288）**：`gate_effective_call()` 为判断改写效果会在审批前执行外部 `rtk`（`verify_rtk_executable` 只校验 `--version` 退出码，PATH/RTK_PATH 劫持可致审批前代码执行）。现以纯字符串预测 `process::predict_rtk_rewrite()` 替代，零子进程；存在性检查 `rtk_rewrite_likely()` 替代 `--version` 探测；审批后的真实执行路径不变。另 `YOLO_MODE=""` 视同未设置。
- **配置目录统一到 `~/.cc-code`（#289）**：新增 `peri-agent::app_home`，新目录优先、仅旧目录存在时回退 `~/.peri`、全新安装用 `~/.cc-code`；迁移 MCP 全局配置、OAuth、threads、skills、历史、sync 共 10 处调用点；Jev `PROTECTED_DIR_SEGMENTS` 补上 `.cc-code`，新配置目录保持写保护。
- **npm 安装包校验 + 迁移确认（#290）**：`verifyChecksum()` 对下载的 tarball 做 sha256 校验（对照 release `checksums.txt`），缺失/不匹配直接失败；参考实现 迁移改为确认制：`CC_CODE_NO_MIGRATE=1` / `--no-migrate` 跳过，非 TTY 跳过并提示手动迁移，TTY 下 `[y/N]` 默认否。
- **项目 hooks 需显式信任（#18）**：`.claude/settings.local.json` 的 hooks 不再自动加载执行（防 clone 即 RCE，PoC 已验证可利用）。需 `CC_CODE_TRUST_PROJECT_HOOKS=1` 或项目列入 `~/.cc-code/trusted_projects`。
- **插件 hooks 需信任（#17）**：未信任插件的 hooks 被过滤，不再自动执行。
- **Sync KDF 改用随机 salt（#21）**：`derive_key(pair_code, salt)`，salt 经协议传输，防预计算攻击。
- **Sync relay 警告（#22）**：sender 显示警告，提示 relay 可解密同步内容（含 API keys）。
- **自更新脚本 SHA256 校验（#19）**：下载后验 hash 才执行，防篡改。

### Fixes

- **内存 Arc 循环引用修复（#306）**：tracer.rs 内存占用从 2.00x 降至 1.00x（100% 确认压测）。
- **消息硬上限 10 万（#307）**：`MAX_MESSAGES = 100_000`，超限 degraded_prune，稳定 500MB 左右。
- **跨平台修复（#308-#311）**：Windows 密钥文件 DACL、多行命令 hard-error、Unix 杀进程组、SIGTERM 恢复终端。
- **Robustness 修复（#317-#319）**：settings.json 非对象 JSON 不再 panic、双 SQLite 失败降级内存模式、配置面板保存失败 UI 报错。

---

## v0.6.92 — 2026-09-30

### Fixes

- **详细模式超长无空格命令的头行折行不再孤立 `●`（#287）**

---

## v0.6.91 — 2026-09-30

### Features

- **Windows 启用 mimalloc 全局分配器（#285）**：`peri-tui` 在 Windows 下启用 mimalloc，顺带修复 `/gc` 诊断。

---

## v0.6.90 — 2026-09-30

### Security Fixes

- **默认启用审批、门控评估实际执行命令（#284）**：`YOLO_MODE` 未设置不再默认免审批（fail-closed），`-y/--yolo` 正确接线；HITL 门控评估 rtk 改写后的实际执行命令；`git clone` 加 `--` 防参数注入；`scripts/install.sh/ps1` 修正改名后的仓库地址与二进制名。

### Features

- **排队消息支持 Ctrl+S / Ctrl+X（#282）**：不用鼠标也能补充/删除排队消息。

### Fixes

- **Thought 归并吸收前置只读计数（#280）**：消除重复或断层的动作摘要。

---

## v0.6.89 — 2026-09-30

### Fixes

- **git 分支探测异步化（#278）**：Agent 工作期间状态栏分支名不再陈旧。

---

## v0.6.88 — 2026-09-30

### Fixes

- **markdown 水平线按可用宽度渲染（#273）**：替代硬编码 60 字符。
- **Edit 工具报错文案改英文（#272）**：消除中英混排。

---

## v0.6.87 — 2026-09-30

### Features

- **前台 `!` 命令结果回流 Agent 上下文（#270）**

### Fixes

- **后台任务面板长命令截断 + 补齐 i18n（#271）**

---

## v0.6.86 — 2026-09-30

### Fixes

- **工具名配色统一（#269）**：状态语义只由 `●` 表达。
- **折行末段可整体容纳时不再多拆一刀（#267）**
- **非详细模式 Bash 命令宽度比例调整为 16/19（#265）**
- **Bash 命令超长改为限制宽度截断（#264）**：详细模式完整折行对齐。

---

## v0.6.85 — 2026-09-29

### Features

- **ACP 协议一致性批次 1（#259）**：补齐错误响应、历史回放、ResourceLink、图片能力。

### Fixes

- **跨平台 Hook 命令路由统一（#263）**：命令路由与后台任务生命周期统一，稳定跨平台 Hook 命令测试，修复跨平台 Clippy 导入。

---

## v0.6.84 — 2026-09-29

### Features

- **HITL 审批弹窗支持三选：一次性 / 本次会话 / 拒绝（#261）**：此前只能二选（批准/拒绝）且逐次生效，而语义门（jev）无状态、每次独立判定——模型对绝对路径的 `local_scope` 条件打分在阈值附近抖动（实测 0.07~0.16），同一文件反复编辑会被反复弹窗。现弹窗提供三档：`allow_once`（仅本次）、`allow_always`（写入**会话级审批记忆**，同 `(工具, 路径)` 本次会话内免问）、`reject_once`；`Space` 循环切换、`Enter` 提交、`Esc` 全部拒绝。

### 说明

- 审批记忆为**路径级 + 会话作用域**：键为 `(工具名, 词法规范化路径)`，随会话销毁丢弃；Bash 等无路径的命令类工具不参与记忆。

---

## v0.6.83 — 2026-09-29

### Fixes

- **卡住检测误判空白 thinking（#256）**：`check_stuck` 的指纹判空仅挡字节空串，模型在工具调用轮常返回 `"\n"` / `" "`，被当作有效指纹入窗后逐轮完全相同，第 3 轮即误报「重复的思考循环」。改为 **trim 后判空**，空白指纹直接跳过检测。
- **卡住检测换策略提示改用英文（#256）**：agent 层无 i18n（`LcRegistry` 在 peri-tui，不可反向依赖），且同文件其余注入提示（连续失败 / schema 熔断 / 动作循环）均为英文，本条硬编码中文是唯一异类。文案提为 `STUCK_HINT` 常量，用户侧语言由 system prompt 保证。
- **spinner 状态词 `· thought for Ns` 配色修正（#252, #254）**：该字段属思考完成态，原随耗时升温变色；按设计应始终 MUTED 灰——仅 `thinking` / `still thinking` / `thinking more` 三个进行中状态词随热度变色。

---

## v0.6.82 — 2026-09-29

### Features

- **Thinking 状态行 + 工具动作汇总，对齐参考实现 非详细模式（#248, #249）**：运行中 spinner 行新增第三字段四态状态机——`· thinking` / `· thought for Ns` / `· still thinking` / `· thinking more`（英文固定输出，`still thinking` 优先于 `thinking more`，10s 阈值可调）；verb 整轮固定不再随工具逐段换词；配色随时间四档升温（5s/15s/30s，仅 verb + 状态词变色，其余 MUTED）。
- **消息区思考行改为秒数 + 动作计数（#248, #249）**：`∴ Thought for N chars` → `Thought for Ns[, read N files] (ctrl+o to expand)`。秒数在 LLM 流式层计时并随消息持久化（`ContentBlock::Reasoning.duration_ms`），历史恢复后仍可用；连续多轮「思考 + 只读工具」合并为一行（秒数/计数累加，跨 Bash 不断开仅不计数）；只读工具折叠为计数文案（含单复数）；纯动作行（无 reasoning 的只读工具组）折叠显示。
- **Bash 非详细模式展示输出摘要（#248, #249）**：显示输出前 3 行 + 截断提示 `... (N more lines) (ctrl+o to expand)`，失败必显（判定依据 `is_error` 标记而非内容前缀）。

### Fixes

- **失败 Bash 输出行颜色口径统一（#250, #251）**：非零退出（`bash_failed`）时圆点/状态已标红 Failed，但输出行与 `⎿` 前缀仍灰白——`result_color`/`border_color` 用 `*is_error` 判定漏了 bash_failed 场景。改为 `state.is_error`，与 header 指示器一致，附 2 个回归测试。

### 说明

- **测试命名规范定死并清理 98 处风格债（#250, #251）**：`CLAUDE.md` 明确测试函数/helper 命名必须全英文 `test_<被测对象>_<场景>` snake_case（禁止中英混排），14 个文件 98 处存量中文命名一次性改为英文，注释与断言消息保持中文不变。
- 设计文档、四轮代码审计记录与渲染效果稿见 `docs/designs/2026-09-29-*`。

---

## v0.6.81 — 2026-09-28

### Features

- **权限模式收敛为 `auto` / `bypass` 两档，默认 Auto（#246, #247）**：实测用户不使用其余模式——`Default`/`DontAsk`/`AcceptEdit` 要么每次弹窗、要么半自动，体验差且不智能。`Shift+Tab` 循环变为 `Auto ↔ Bypass`；TUI 启动默认 Auto，`-p` 默认仍为 Bypass。`PermissionMode::from(u8)` 的**未知取值一律回退 Auto**，绝不因陈旧/异常值意外滑进 Bypass。`--permission-mode` 只认 `bypass`（其余回退 auto），`-a/--approve` 等同 `--permission-mode auto`。
- **规则来源扩展至 `.claude/hooks/*.sh`，并带来源标注**：很多项目的"铁律"并不写在 CLAUDE.md 里，而是直接做成可执行 hook；那些脚本里的 guard 条件与 `BLOCKED` 消息本身就是自然语言规则。采集顺序为个人 `CLAUDE.local.md` → 项目 `CLAUDE.md`/`AGENTS.md` → 项目 hooks → 全局 `~/.claude/CLAUDE.md`，拦截时按来源文件分组展示，用户可直接定位到该改哪个文件。

### Fixes

- **补齐硬黑名单：下载执行（`curl|bash`）及其全部常见变体（#246, #247）**：此前 `curl|bash` 与 `sudo`/`env`/`xargs` 包装、`/bin/bash` 路径前缀、`bash <(curl …)`、`sh -c "$(curl …)"` 等 **8/8 变体全部漏拦**，只挂在"升级语义判定"上——等于用概率墙守最经典的 RCE。现补齐包装命令、进程替换、命令替换三类形态，并覆盖解释器家族 `eval` / `python -c` / `node -e` / `xargs`（实测 5/7 漏拦）。
- **修复写路径穿越可跳过整道门（#246, #247）**：`path.starts_with(cwd)` 为纯词法比较，`cwd/../../etc/passwd` 会被判成"项目内非受保护路径"直接放行，**写保护与策略检查全都没发生**。改为先 `normalize_lexical` 再比较，并配反向对照（真正的项目内路径仍走快车道）。
- **硬黑名单不再误伤日常命令（#246, #247）**：普通 glob（`* ? [] {}`）此前被当作"目标静态不可解析"，导致 `rm -rf build/*`、`rm -rf node_modules/*` 落入**不可申诉**的硬拦。"不可解析"收窄为 `$(…)`/`${…}`/`$VAR`/反引号/`~user`；同时**补上**根目录 glob（`rm -rf /*`）与 Windows 盘符根，防止削弱。
- **判定不可用时不再堵死整个会话（#246, #247）**：原 fail-closed 在端点 503/超时时会把**所有工具调用**拦下（实测）。按上游语义改为**回到人工确认**：网络失败、超时、错误响应、不可读响应体、越界分数一律视为 unknown，多问一次而不是拒绝执行，更不是把 agent 一棍子打死。
- **缺失/越界分数不再被当作"明确违规"（#246, #247）**：此前缺失分数按 `0` 处理 → 判为"安全条件被明确违反" → 硬拦，把"网关响应不完整"伪装成"用户违规"，错误且无从排查。现标记为 `unknown` 并回到人工确认；仅**明确违规**才拦。
- **规则提炼不再静默丢规则或静默失效（#246, #247）**：规则较多的大 CLAUDE.md 会撞输出上限导致**整块产出为空**（本仓库自身实测 0 条）。新增分块提炼、截断抢救（尽力捞回已生成的完整规则对象）、失败自适应对半切分；提炼失败不再与"来源本来就为空"混为一谈，改为可观测并明确告警"规则当前没有被执行"。
- **不再设置 `max_tokens` 进行规则提炼（#246, #247）**：推理模型的**思考同样消耗输出预算**，此前的 4096/8192 会被思考吃光 → `content` 为空 → 一块规则全丢；改为继承 provider 配置（默认 32000）。
- **提炼口径改为「操作级禁令」（#246, #247）**：原口径"面向 AI 编码助手的禁止/约束"把工程规范一并捞入（本仓库提出 33 条，几乎都不是安全门能拦的），稀释判定注意力。现只提取"约束即将执行的操作"且"仅凭本次工具调用参数即可判断"的规则。
- **确定性防线与语义判定解耦（#246, #247）**：此前门只在配置了 API key 时构造，未配 key 时 Auto 模式连硬黑名单一并丢失（零确定性防护）。现门始终构造，Auto 模式改为**先跑确定性层 → 有凭据才走语义 → 否则落回分类器**。关闭语义判定不再等于关闭确定性防线。

### 说明

- 拦截文案按读者拆分：**用户段**为白话、不含内部术语，**agent 段**为结构化说明（`decision` / `rule` / `source` / `retryable`）并明确给出可行路径与"禁止绕过"的指令。
- 审计日志补充判定请求 `id`、`cost`、三态结论与每个条件的 `(概率, 是否未知)`；上下文补充当前 git 分支等事实，使"禁止在 main 上提交"这类**带条件**的规则可被判定。
- 实测留档：**规则数稀释实验**（1/10/40 条规则均正确拦下同一条清晰违规）→ 据此**不做**逐规则判定/预筛的架构改动。

---

## v0.6.80 — 2026-09-28

### Fixes

- **`-c`/`-r` 恢复会话时丢失 recap 与任务完成总结行（#244, #245）**：`✻ Cooked for 25s · done 14:26` 与 `※ recap: ...` 两行原为纯内存展示态、不进 message history 也未持久化，重启恢复即消失。`ThreadMeta` 新增 `latest_recap` 与 `last_task_summary`（`TaskSummary { verb, elapsed_ms, done_at }`）字段并落库（SQLite `threads` 表幂等 `ALTER TABLE` 迁移，旧 `meta.json` 靠 `#[serde(default)]` 兼容）；`ThreadStore` 新增 `update_latest_recap` / `update_last_task_summary` 窄更新接口，SQLite override 为单列 `UPDATE`，避免每轮重写 ~1MB 的 `cached_context`。`handle_recap_completed` 与 `cleanup_agent_state` 分别写回两字段，`open_thread()` 读 meta 回填并无条件覆盖，顺带修复切换 thread 时 recap 残留串台。

---

## v0.6.76 — 2026-09-24

### Features

- **新增 `/recap` 会话回顾命令与终端失焦自动回顾（#237, #238）**：`/recap`（别名 `/away`、`/catchup`）生成一句话回顾——「高层目标 + 当前任务 → 下一步」，单轮禁用工具、不写 history、支持 Ctrl+C 取消；TUI 新增 `AutoRecapState` 调度状态机，终端失焦 + 已完成轮次 ≥3 + 60s 静默后自动触发（两次回顾间至少新增 2 轮，聚焦取消、失败 30s 重试、in-flight 结果按 revision 失效）；`/config` 新增「会话回顾」开关（`config.auto_recap`，默认开），环境变量 `PERI_AUTO_RECAP_DELAY`、`PERI_AUTO_RECAP_MIN_TURNS` 可覆盖。
- **非流式 Anthropic 响应自适应兼容反向代理 OpenAI 格式（#238）**：部分代理网关在非流式请求下返回 OpenAI 格式 JSON（`choices`/`message`/`tool_calls`/`usage.prompt_tokens`），新增 `parse_anthropic_json_response` 统一解析入口，缺少 `content` 字段时回退解析 OpenAI 结构并合成 Anthropic block。

### Fixes

- **recap 模型来源与 compact 解耦（#237, #238）**：原实现复用 `compact_model`，用户关闭「自动压缩」（或设 `DISABLE_COMPACT` / `DISABLE_AUTO_COMPACT`）后 `/recap` 与自动回顾会永久失效；改为独立 `aux_model`，不受 compact 开关影响。
- **recap 渲染接入 i18n 并移除死代码（#238）**：后缀提示原本从 LLM 摘要文本 `rfind`（摘要本身不含该后缀，生产环境永不显示）且硬编码英文，改为 i18n key `app-recap-hint`；删除无任何代码路径触发的 `※ recap:` 特殊渲染分支。

## v0.6.75 — 2026-09-24

### Features

- **工具参数 Schema 校验可读性优化与启发式诊断（#234, #235）**：重构 `validate_against_schema`，对齐参考实现 `formatZodValidationError` 风格，结构化分项输出缺失参数、意外未定义参数与类型不符；基于参数特征指纹对 `WebFetch`（误传 `url`+`prompt`）、`Bash`（误传 `command`）、`Agent`（缺失子 agent 类型且未设 `fork`）提供启发式纠偏建议；新增同一工具连续 2 次参数校验失败熔断拦截（Circuit Breaker），防止模型陷入盲目重试死循环。

### Fixes

- **引入独立输入泵以安全启用鼠标悬停并修复消息区滚动条交互（#232, #236）**：通过独立后台输入泵（`InputPump`）隔离 Windows 控制台下的重入与阻塞风险，安全消费 `MouseEventKind::Moved` 鼠标悬停事件；精确计算消息区滚动条滑块交互范围与相对拖拽位移，消除滚动条点击漂移与量化跳跃。

---

## v0.6.74 — 2026-09-23

### Fixes

- **RTK git status 噪音过滤与移除毒性通用折叠（#207, #214, #233）**：针对 RTK 格式的 `clean — nothing to commit` 增加专门匹配清洗；移除通用多行重复块折叠（避免代码上下文被意外吞并），恢复兜底分支原始输出。

---

## v0.6.73 — 2026-09-23

### Fixes

- **Windows 下执行外部子进程触发全屏黑白闪屏（#229, #231）**：解决在 Windows 平台下执行 PHP 等子进程时未隔离控制台，导致外部运行时修改控制台代码页（936 与 65001 切换）触发宿主终端自愈物理清屏（`terminal.clear()`）的问题；在 Windows shell 创建时增加 `CREATE_NO_WINDOW (0x08000000)` 标志实现控制台完全隔离，子进程代码页变动不再干扰父 TUI 会话。

### Performance

- **长内容下高频鼠标滚轮防抖批处理与滑块平滑拖拽（#230, #231）**：引入有界事件批处理机制（`EventReader`），合并高频连续滚轮事件，大幅减少排队重绘导致的掉帧与迟滞；从真实帧缓冲区读取滚动条滑块区域并以初始按下位置为锚点做相对计算，消除滑块点击漂移与量化跳跃。

---

## v0.6.72 — 2026-09-23

### Features

- **消息区 Markdown 超链接点击打开默认浏览器（#225, #228）**：解决此前渲染层丢弃 `dest_url` 导致 Markdown 超链接 `[text](url)` 无法点击、终端无法探测的问题；在 `peri-widgets` 和 `peri-tui` 链路保留链接目标与字符级命中区，消息区单次点击链接即可跨平台唤起系统默认浏览器（Windows / macOS / Linux），并与文本选区、多行折行、引用块、列表项完整对齐。

---

## v0.6.71 — 2026-09-23

### Changes

- **禁用 sticky header 顶部固定消息条（#218, #219）**：消息区顶部最近用户消息固定条信息重复、占用布局高度且过长时截断，整体禁用渲染，布局高度归还消息区；关联 headless 测试统一标记 `#[ignore]`，恢复功能时删除标记即可。

### Fixes

- **附件栏标题与 Del 提示接入 i18n 多语言（#222）**：修复英文环境下「待发送附件」栏标题与 Del 删除提示仍显示硬编码中文的问题，文案接入 `lc.tr()` i18n 链路并补齐中英 locales，附件栏文案跟随语言设置切换。

---

## v0.6.70 — 2026-09-23

### Fixes

- **TUI 状态栏模型已切换但网关请求仍用旧模型（#169, #215）**：解除 ACP Client 在无会话时对配置同步的静默丢弃，`session/new` 与 `session/load` 消费 `model` 参数，修复发送首条消息前切换模型 100% 不生效的缺陷；`/history` 恢复历史会话传参规范化并加服务端全名反查兜底，防止恢复后回退默认模型。
- **快捷键调整与 Tips/文档收口（#169, #215）**：废弃 `Ctrl+T`/`Alt+M` 模型循环快捷键（模型切换统一走命令面板），新增 `Alt+P` 等价打开命令面板（`Ctrl+P`/`Alt+P`）；纠正 tips 中"长按 Ctrl+V"、"Ctrl+N/P 切换 Session"等与代码不符的描述，补齐 PageUp/Down 等快捷键的触发条件；同步清理 CLAUDE.md、README、注释中的 `Ctrl+T` 残留并修正"禁止 PageUp/PageDown"的过时规范。

---

## v0.6.69 — 2026-09-23

### Fixes

- **工具调用可靠性：边界提示词、字段级参数校验与动作循环检测（#200, #211）**：系统提示词新增工具边界互斥与参数错误处置规则；工具参数调用前按 JSON Schema 预校验，报错包含缺失字段名、期望类型与实际收到的 keys；新增动作签名循环检测，连续 3 轮相同工具动作时注入纠正消息，防止无效重复动作。
- **多行命令 stdout 截断修复（#212, #211）**：Windows 上含字面换行符的多行命令改走 Git Bash 执行，不再被 `cmd /C` 截断为首行输出，`node -e` 等多行脚本可完整返回全部 stdout。
- **命令输出通用重复行/块折叠（#214, #211）**：`filter_command_output` 兜底分支新增通用折叠——首行相同的多行块或连续相同行出现 ≥3 次时保留前 2 个样例并附折叠摘要，高重复度构建警告不再原样刷入上下文。

---

## v0.6.68 — 2026-09-21

### Fixes

- **移除 Git Bash fallback 重试标记混入 LLM 上下文（#209, #210）**：在 Windows 下 Bash 工具 cmd /C 执行失败后使用 Git Bash 重试时，不再将 `[Retried with Git Bash]` 机制性元信息追加到输出末尾，避免干扰 LLM 上下文。
- **Read 工具图片魔数校验与伪图片防御（#207, #208）**：在读取图片前先验证文件头部魔数字节（Magic Bytes），防止文本或损坏文件被误传为图片导致模型报错。
- **消息气泡长段落续行悬挂缩进对齐修复（#205, #206）**：修复 TUI 渲染长消息气泡时段落续行的悬挂缩进对齐问题。
- **修复 Windows 8.3 短文件名波浪号拦截与测试时序（#203, #204）**：修复剪贴板在 Windows 8.3 格式短文件名中包含 `~` 时的错误拦截，并增强 headless 测试时序稳定性。

---

## v0.6.66 — 2026-09-21

### Features & Improvements

- **执行中消息队列与按轮次 steering**：Agent 执行期间输入的消息进入待发队列，按轮次以增量 StateSnapshot 注入执行循环，不再打断当前执行或丢失历史。
- **粘贴本机图片路径自动转为附件**：粘贴 `file://` URL 或引号包裹的绝对路径时直接识别为图片附件，避免把路径文字当图片发送。

### Fixes

- **修正 headless 多轮消息快照回归测试（#201, #202）**：按增量 steering 协议补齐 `begin_round` 并发送第二轮增量消息，仅修正测试建模，不改变生产逻辑。

---

## v0.6.64 — 2026-09-21

### Features & Improvements

- **清洗 RTK 外部宿主 stderr 提示噪音（#184, #185）**：过滤 RTK 外部宿主写入 stderr 的提示噪音，避免误导 Agent 判断。

---

## v0.6.63 — 2026-09-20

### Features & Improvements

- **对齐本地命令块渲染样式（#182, #183）**：
  - 将用户 `!` 本机命令展示重构为与 参考实现 一致的命令块布局；
  - 标题行使用整行背景与粉色 `!` 前缀，输出内容以 `  └ ` 引导的树状缩进对齐呈现；
  - 隐藏命令块标题中冗余的 exit code 与 cwd 信息，无输出时以 `(No output)` 占位提示；
  - 保留完整底层执行、ANSI 解析、超长折叠截断与后台化控制逻辑。

---

## v0.6.62 — 2026-09-20

### Features & Improvements

- **状态栏新增 Prompt Cache 命中率指标**：以常驻百分比替换瞬时 CPU 指标，并根据命中率分级显示颜色，继续保留 MEM 指标。
- **移除消息区冗余的低命中率警告气泡**：低于 80% 时仅保留 tracing 告警，缓存状态统一由状态栏展示，避免打断正常阅读。

---

## v0.6.60 — 2026-09-20

### Features & Improvements

- **对齐 OpenAI Codex 规范的动态终端标题（Status Surface）体系（#162, #177）**：
  - 参考 OpenAI Codex CLI (`codex-rs`) 官方规范，将终端标题提升为标准的状态表面抽象；
  - **双轨制会话主题提炼**：首轮 Prompt 发送后，轨 1 本地确定性提取器 0ms 即时渲染标题；轨 2 在后台异步派发超轻量 LLM 总结任务精准提炼主题并更新（支持 `PERI_DISABLE_TITLE_GENERATION` 环境变量关闭），具备会话属主校验与防覆盖手动 `/rename` 机制；
  - **动态生命周期状态感知**：任务执行期间点阵/菊花帧帧动态旋转；回复完成后展示标志性橙色菊花 `✴`；HITL 审批与提问交互等待时提升为 `[ ! ] Action Required` 呼吸闪烁；
  - **底层安全清洗与写出去重**：过滤控制字符与 Trojan Source / Bidi 隐形字符，字形簇截断保护，OSC 0 内容变动才写出，消除 Idle 态无谓 I/O 抖动；
  - **宿主终端保护**：进入/退出 AlternateScreen 时通过 XTerm title stack（`\x1b[22;0t` push / `\x1b[23;0t` pop）保护并 100% 还原宿主原有标题。

---

## v0.6.59 — 2026-09-20

### Features & Improvements

- **支持 Alt+V 快捷键粘贴图片附件并对齐分支规范（#165, #166）**：
  - 针对 Windows Terminal / PowerShell / VS Code 等现代终端在宿主层拦截 `Ctrl+V` 用于纯文本粘贴、导致系统剪贴板中的图片无法传入 TUI 的问题，新增 `Alt+V` 专用快捷键（兼容大写 `V` 及 macOS `Option+V` 字符 `√`），实现稳定穿透终端宿主触发剪贴板图片提取并挂载为待发送附件；
  - 文本粘贴回退统一走 `paste_text_into_textarea` 管道，保障文件路径归一化与多行文本折叠占位符行为一致；
  - `CLAUDE.md` 明确本仓库分支规范为最高优先级，禁用 `#` 命名以保护 GitHub Actions PR CI 链路，并补充现代终端粘贴快捷键实战避坑指南。

---

## v0.6.58 — 2026-09-20

### Bug Fixes

- **修复 Windows 传统控制台歧义字符残影与 Markdown 表格视口溢出缺陷（#158, #159, #163）**：
  - 新增 `WidthSafeBackend` 终端适配层与 `ConsoleWidthProbe` 物理列宽探针，在 Windows 绘制输出边界动态探测物理光标偏移，针对不匹配的东亚歧义字符（`∴`、`●`）以及特殊符号（制表框 `+`、对勾 `v`、叉号 `x`、进度条 `#`/`-` 等）提供等宽平替，彻底解决 Windows CMD/conhost（新宋体 CP936）下光标偏移与行尾幽灵残影问题；
  - 终端生命周期集成 `TuiBackend`，在 `draw_app` 中感知字体、字号与代码页指纹变化自适应重绘与清理缓存；
  - Markdown 表格渲染引入视口硬约束和多列溢出防御削减，彻底杜绝表格宽度超出视口触发操作系统级硬折行；优化长路径断词，优先在路径分隔符（`/`、`\`、`-`、`_`）处断行，避免扩展名孤立；
  - 消息气泡渲染时预先扣除前缀缩进（2 字符），避免内容满宽后加前缀触发折行；
  - 修复 CI 在 Ubuntu 下的类型复杂度警告与 macOS 平台异步钩子测试超时。

---

## v0.6.57 — 2026-09-20

### Bug Fixes

- **修复工具包装器丢失多模态图片内容导致 Read 识图失败的缺陷（#157）**：
  - `ToolWrapper`、`ArcToolWrapper` 及 `peri-middlewares` 中的 Arc 包装器三个 `BaseTool` 包装器补齐 `invoke_content` 透传委托，此前包装器未转发该方法，结构化多模态内容（图片 Base64）在包装层被丢弃，图片无法进入模型上下文；
  - 新增 `read_multimodal_test.rs` 回归测试（8 项），覆盖图片内容经包装器完整传递的链路。

---

## v0.6.56 — 2026-09-20

### Features & Improvements

- **Read 工具支持多模态图片读取（#153, #154）**：
  - 在 `BaseTool` trait 中新增 `invoke_content` 方法和 `ToolContent` 结构体，支持工具返回结构化多模态内容（如图片 Base64），同时保持 `invoke` 纯文本接口 100% 向后兼容，所有现有工具无需任何修改；
  - `ToolResult` 增加 `content: Option<MessageContent>` 字段，调度链路优先使用结构化内容写入 state，打通工具→LLM 的多模态通道；
  - `ReadFileTool` 从二进制扩展名列表中移除 PNG/JPG/JPEG/GIF/WebP/BMP，新增图片识别→字节读取→Base64 编码→`ContentBlock::Image` 返回的完整链路，含 20MB 大小保护；
  - 搭配多模态模型（如 Claude 3.5/3.7 Sonnet、GPT-4o 等）时，Agent 可通过 `Read("image.png")` 直接读取本地图片进行视觉分析。

---

## v0.6.55 — 2026-09-18

### Bug Fixes

- **修复常驻子进程导致后台 shell 任务无限停留 running 的缺陷（#149, #150）**：
  - 为 `run_streaming_child` 和 `execute_shell_command_with_stdin` 引入管道超时保护机制（`PIPE_DRAIN_TIMEOUT = 2s`），在主进程退出后若常驻子进程（如 `Start-Process` 或脚本脱离启动的常驻服务）继承了管道写端句柄，超时后自动中止读取等待，彻底解决 reader task 永远等不到 EOF 导致后台任务永久停留在 `running` 状态且无法派发完成通知的问题；
  - 累积输出移入线程安全的共享缓冲区，即使触发管道超时，主进程退出前产生的所有标准输出和错误日志仍 100% 完整保留，杜绝输出丢失；
  - 使用 `tokio::join!` 并发等待 stdout 与 stderr 读取任务，保证最差等待耗时严格控制在 2 秒以内。

---

## v0.6.54 — 2026-09-18

### Bug Fixes

- **消除 agent Bash 运行提示与生命周期切换时的终端清屏闪烁（#145, #146）**：
  - 移除 `register_agent_shell`、`background_agent_foreground`、`poll_agent_shells` 对 `request_terminal_clear_redraw()` 的调用，依赖 Ratatui 原生单元格 Diff 驱动平滑重绘，消除物理清屏 `terminal.clear()` 带来的瞬间黑屏/白屏闪烁；
  - 重构 `render_thread.rs` 中的秒数刷新逻辑，移除粗暴的 `message_hashes.clear()`；首次跨越 2s 阈值时仅增量失效当前消息 hash，超过 2s 持续运行时仅增量更新秒数行与动画帧，100% 复用历史消息缓存，避免高频全量重绘抖动。

---

## v0.6.53 — 2026-09-18

### Features & Improvements

- **工具行 Header 超长改为单行省略号截断（#141）**：
  - 移除此前工具调用 Header 的多行折行与 8 列缩进，恢复并保证严格单行展示，不再挤占视口垂直高度；
  - 新增 `truncate_to_display_width`，结合 `unicode-width` 按显示列宽动态计算与截断，并在末尾优雅追加 `…` 闭合括号；
  - 支持中英文长参数与长路径自适应截断，聚合工具组同步对齐，彻底杜绝换行。

### Bug Fixes

- **对齐 Spinner 完成态总结行与生命周期修复（#139）**：
  - 对齐参考实现 风格的过去式总结行动词与时刻展示（`✻ {verb} for {elapsed} · done {HH:MM}`）；
  - 移除 loading 态多余前导空格对齐 column 0，消除任务完成瞬间的水平抖动；
  - 重构中断（Ctrl+C）与报错生命周期清理，防止异常状态误展示成功动词。

---

## v0.6.52 — 2026-09-17

### Bug Fixes

- **状态栏运行耗时秒数补零与 Emoji 宽度对齐**：修复状态栏耗时未补零导致的字符残影和抖动，以及变体选择器导致的 Emoji 列宽错位
  - 秒数与分钟统一增加 `{:02}` 补零（如 `31m06s`），固定字符串渲染宽度，消除由 59 秒进入个位数秒时少 1 个字符造成的残影
  - 替换含 `U+FE0F` 的 `⏱️` 为标准单字符 `⏱`，消除不同终端下光标列宽计算偏移造成的字符错位叠加

---

## v0.6.51 — 2026-09-17

### Bug Fixes

- **Anthropic 适配器支持自适应解析 SSE 流式响应**：修复非流式请求（如后台 SubAgent 任务）收到反向代理网关强制返回的 SSE 流时，因直接调用 `serde_json::from_str` 导致反序列化崩溃的问题
  - 在非流式请求体构建中显式声明 `"stream": false`
  - 在 `handle_anthropic_response` 中自适应捕获 SSE 文本，复用 `SseParser` 还原为标准的 Anthropic 消息 JSON 结构，无损向下兼容各种代理/网关环境
  - 增加针对文本、工具调用（tool_use）、错误事件的 3 组完整回归测试用例

---

## v0.6.50 — 2026-09-17

### Bug Fixes

- **Markdown 终端宽度变化重复渲染**：修复终端宽度变化时，因未清空旧行缓存导致增量追加模式错误触发、内容翻倍重复渲染的问题
  - 宽度变化时显式清空 `rendered.lines`，彻底重置渲染流状态
  - 增加宽度变更防重复渲染的单元测试锁定正确行为

---

## v0.6.49 — 2026-09-17

### Refactor

- **移除 FolderOperation 工具**：
  - 彻底移除 `FolderOperationsTool` 及其全部单元测试，将文件系统工具集收敛为标准的 5 个工具（`Read`, `Write`, `Edit`, `Glob`, `Grep`）
  - 核心工具白名单（Core Tools）由 12 个收敛为 11 个
  - 清理 HITL 审批白名单、ACP 协议映射（`infer_tool_kind`）与 TUI 展示层中的冗余映射逻辑
  - 同步更新系统提示词和相关架构规范文档

---

## v0.6.48 — 2026-09-17

### Bug Fixes

- **Markdown 表格渲染挤压与空列**：宽终端下 AI 消息中的表格按固定 80 列渲染导致列被压成每行 2-3 个中文字、右侧留白，且表格尾部多出空白列
  - 表格渲染宽度改为跟随真实终端宽度，resize 时自动重解析
  - 修复 TableBuilder 行尾重复 push_cell 导致的多余空列
  - 列宽分配改为累积比例，空列不再吞掉剩余宽度
- **Clippy 兼容 Rust 1.98**：修复 `manual_slice_fill`、`drain_collect`、`chunks_exact_to_as_chunks` 三类新 lint
- **Windows CI 测试稳定性**：长前台命令测试改用 ping 模拟 sleep，消除 PowerShell 冷启动超时

---

## v0.6.47 — 2026-07-15

### Bug Fixes

- **provider_type 大小写不敏感**：settings.json 中 `type` 字段写成 `Anthropic`/`ANTHROPIC` 等大小写形式不再错误 fallback 到 OpenAI
- **Clippy 兼容 Rust 1.97**：修复 `input_field.rs` 的 `useless_borrows_in_formatting` 和 `markdown/mod.rs` 的 `manual_clear`

---

## v0.6.46 — 2026-07-09

### Bug Fixes

- **npm install 配置迁移字段格式修复**：`migrateFromClaudeCode` 输出改为 Rust 配置期望的 camelCase 字段（`type`、`apiKey`、`baseUrl`），修复新用户从 参考实现 迁移后配置无法识别的问题
- **AgentShellSlot 计时器冻结**：任务结束后 `elapsed()` 不再持续增长，行为对齐 `BackgroundShell`

### Docs

- **README 默认英文**：`README.md` 切换为英文，`README_ZH.md` 保留中文版

---

## v0.6.45 — 2026-07-09

### Refactor

- **状态栏重构为 codebuddy-hud 风格**：动态 2-3 行布局，支持多工具并发跟踪、Git dirty 状态标记、上下文进度条优化

### Bug Fixes

- **clippy items-after-test-module**：将 `status_bar.rs` 测试模块移到文件末尾
- **tip-6 快捷键描述修正**：Ctrl+U/D → PageUp/Down（Ctrl+U 是删除到行首，Ctrl+D 是关闭 shell stdin）

---

## v0.6.44 — 2026-07-03

### Features

- **agent Bash 超时自动后台化**：BashTool 超时时不再无条件杀进程，支持通过 `auto_background_tx` 通知 TUI 将仍在运行的前台任务自动转后台继续运行
- **Windows cmd /C 引号修复**：移除 `has_cmd_special_chars` + `/S /C` 包裹，改用 `raw_arg` 传递命令文本，修复 `python "D:/x.py"` 引号泄漏到 argv 的问题
- **Ctrl+B 交互优化**：后台化后先聚焦底部 shell 入口，Enter 才打开面板，避免遮挡主视图

### Bug Fixes

- **clippy unused import + needless_borrow**：修复 `terminal.rs` 中 `timeout` 导入和 `&command` 引用的 clippy 错误

---

## v0.6.43 — 2026-07-02

### Refactor

- **状态栏工具名映射统一**：删除 `status_bar.rs` 中重复的 `format_tool_display_name` 函数，复用 `tool_display::format_tool_name`，修复 `FolderOperations` 在状态栏未简写为 "Folder" 的问题

---

## v0.6.42 — 2026-07-02

### Bug Fixes

- **后台面板输出自适应终端高度**（#110）：后台任务面板 output 区域根据终端高度动态调整，避免内容溢出
- **Ctrl+B 显示已运行时间**（#110）：后台 shell 任务在面板中展示已运行时长
- **Bash Ctrl+B 提示计时修正**：`Ctrl+B` 提示计时起始点修正，message pipeline 新增 transform/reconcile 阶段支持后台状态注入

---

## v0.6.41 — 2026-07-02

### Bug Fixes

- **MultiplexBroker 竞速跳过全 Reject**：ChannelBroker 无授权时不再抢先返回 Reject，MultiplexBroker 继续等待 TUI broker 的 Approve，消除「no authorized channels」误报
- **Ctrl+B 竞态**：`background_agent_foreground` 入口处 drain pending agent shell 注册，避免延迟注册未到达时 Ctrl+B 找不到前台 shell
- **/model 命令动态 alias**：改为从当前 provider 动态收集非空 alias 匹配，替代硬编码 opus/sonnet/haiku
- **Command 模式光标偏移**：draw_bar_cursor 改用 display_textarea 作为光标源，修正 ! 前缀移除后的位置偏移
- **tip 文案同步**：tip-2 改为「当前 Provider 的可用模型间切换」，tip-6 改为 Ctrl+U/D 滚动

---

## v0.6.40 — 2026-07-02

### Features

- **状态栏权限模式 cycle 提示**：权限模式标签后追加 `(Shift+Tab to cycle)` 灰色提示，方便用户发现快捷键

---

## v0.6.39 — 2026-07-02

### Features

- **跨 provider 模型切换**（#107）：model selection 值使用 `provider_id::alias` 格式，支持同名 alias 跨 provider 正确切换；模型列表展示所有 provider 的可用模型

### Bug Fixes

- **状态栏工具历史行对齐**（#105）：修复第二行在无内容时缺少前导空格导致与其他行左对齐不一致
- **Bash 输出预览窗口缩小**（#109）：Bash 输出截断阈值从 2000 行/100KB 降为 50 行/20KB，完整内容落盘供 Read 按需查看，避免大输出撑爆 context window

---

## v0.6.38 — 2026-07-01

### Bug Fixes

- **模型名上下文窗口标记过滤**：配置中 `mimo-v2.5-pro[1M]` 等含 `[...]` 后缀的模型名，传 API 时自动过滤为 `mimo-v2.5-pro`

---

## v0.6.37 — 2026-07-01

### Bug Fixes

- **状态栏第二行占位恢复**：修复工具执行前默认占位丢失的问题

---

## v0.6.36 — 2026-07-01

### Bug Fixes

- **状态栏第二行快捷键调整**：默认 hints 从 `Tab ::切换模式` 改为 `Ctrl+O ::详情`；详细模式新增 `● Verbose` 标识 + `Ctrl+O ::退出详细`；format_hints 支持空描述跳过

---

## v0.6.35 — 2026-07-01

### Features

- **PermissionMode 循环跳过 DontAsk**：Shift+Tab 循环切换权限模式时跳过 DontAsk，顺序变为 Default → AcceptEdit → AutoMode → Bypass
- **shell_command_with_shell 新增**：支持显式指定 shell（powershell/pwsh/bash），Hook executor 现在正确传递 shell 参数

### Bug Fixes

- **status_bar DontAsk 渲染修复**：补回 DontAsk match 分支防止 non-exhaustive 编译错误，删除残留 hint 引用

---

## v0.6.34 — 2026-07-01

### Features

- **滚动条和状态栏优化**（#104）：优化 TUI 滚动条和状态栏的渲染效果

### Bug Fixes

- **Windows CI 流式输出测试超时**：修复 Windows CI 环境下 Python 流式输出测试超时的问题
- **滚动条测试修复**：修复滚动条相关测试用例

### Documentation

- 完善项目所有 crate 的文档

---

## v0.6.33 — 2026-06-30

### Bug Fixes

- **控制字符渲染异常修复**（#102）：修复控制字符和 ANSI 转义序列导致 TUI 渲染异常的问题
- **Clippy 警告修复**：`map_or(true, ...)` 改为 `is_none_or(...)`，适配 Rust 1.95 新增的 `unnecessary_map_or` lint

---

## v0.6.32 — 2026-06-29

### Bug Fixes

- **后台 shell 通知显示优化**（#100）：后台 shell 完成/等待输入的 XML 通知在 TUI 聊天区显示为可读的中文提示（SystemNote），而非原始 XML 标签。前台小命令快速结束不再打断对话流，仅后台化（Ctrl+B）命令注入通知
- **`/review` skill fallback 测试修复**：mock skill 名称从 `review` 改为 `deploy`，避免与内置 `/review` 命令冲突
- **`Stdio` import 条件编译**：`peri-middlewares/terminal.rs` 的 `std::process::Stdio` 加 `#[cfg(windows)]` 修复非 Windows 平台 Clippy unused-import 错误

---

## v0.6.29 — 2026-06-28

### Features

- **Ctrl+B 后台 Shell**（#99）：Shell 命令支持 Ctrl+B 转为后台运行，输出写入磁盘，支持后台任务面板查看
- **`/commit` 命令**（#93）：一键 git commit，自动生成 commit message
- **`/review` 命令**（#95）：PR 代码审查
- **`/export` 命令**（#95）：对话导出
- **Read 工具行范围显示**（#91）：Read tool header 显示 offset/limit 行范围
- **全局屏幕选区（ScreenSelection）**（#94）：新增基于渲染 Buffer 的全局选区，覆盖面板、状态栏、sticky header、bg agent bar、空白区域。与消息区域现有 TextSelection 跨区域衔接，松开鼠标自动复制到剪贴板，蓝色高亮显示。详见 [spec/features/screen-selection-prd.md](spec/features/screen-selection-prd.md)
- **消息区域 TextSelection 内容锚定**：选区以消息内容为锚（而非屏幕坐标），滚动后选区跟随内容，复制纯文本不受 buffer 渲染影响
- **双击选整行**：消息区双击用 TextSelection 选整行（纯文本），其他非 textarea 区域双击用 ScreenSelection 选整屏行
- **spinner / 总结行可选可复制**：`✻ Brewed for...` + 进度条等位于 messages_area 底部但不在 wrap_map 内的行，现可通过 ScreenSelection 选中复制
- **选区 auto-scroll 改进**：auto-scroll 仅在鼠标移出消息区域外时触发，区域内首末行可正常选中（修复"最后 1 行难选中"）
- **复制 toast UX**：复制成功后状态栏显示 "已复制 N 个字符" toast

### Bug Fixes

- **拖选溢出 panic**：`visual_row + scroll_offset` 计算改用 `saturating_add`，修复 `scroll_offset=usize::MAX`（初始/提交/scroll_to_bottom 状态）时拖选导致 exit code 101 的崩溃
- **安装脚本 tag 前缀**：`install.sh` / `install.ps1` 匹配 `npm-v*` release tag 前缀
- **Clippy warnings**：`ShellCommandPool` Default derive + `map_or` → `is_none_or`

---

## v0.6.22 — 2026-06-27

### Security

- **MCP OAuth CSRF 防御**（#82）：回调服务器注入 rmcp 生成的 state 参数，纵深防御 CSRF 攻击
- **Session UUID 校验**（#74）：`session/load` + `session/resume` 增加 UUID 格式校验和存在性校验，防止路径穿越
- **文件权限加固**（#81）：history_persistence 文件权限 0600，grandparent 目录权限校验
- **At-mention 目录注入防护**（#77）：防止 `@path` 引用越权访问
- **工具输出截断加固**（#80）：防止超长输出绕过截断机制

### Bug Fixes

- **输入框鼠标乱码**（#88）：移除 `?1003h`（any-event tracking），防止 ConPTY 缓冲区溢出导致 SGR 鼠标转义序列泄漏为文本
- **Windows Ctrl+C 双击退出**（#86）：100ms debounce 防止 ConPTY 重复事件
- **AskUser 弹窗高度**（#76）：修复弹窗高度计算错误
- **Tab 缩进编辑**（#76）：修复 tab 缩进文件的 Edit 工具匹配问题
- **Grep offset 测试**（#86）：兼容 `persist_truncated_output` 附加行

### Chore

- npm 版本 bump 到 0.6.22

---

## v0.6.21 — 2026-06-27

### Features

- **Windows Git Bash fallback**：`cmd /C` 执行 Linux 命令（`grep`/`ls`/`find` 等）失败时自动 fallback 到 Git Bash，Agent 无需自行重试
  - 多语言 stderr 匹配（English/中文/法语/德语）+ 兜底模式
  - `GIT_BASH_PATH` 环境变量支持，`bash --version` 验证
  - `MSYS_NO_PATHCONV=1` 防止 MSYS 路径转换
  - 剩余超时继承（总超时 - cmd 耗时，至少 10s）
  - `git commit -m` 重写与 fallback 的 temp 文件清理时序修复

---

## v0.6.19 — 2026-06-26

### Bug Fixes

- **Windows GBK 编码修复**：`shell_exec.rs`（TUI `!command`）和 `executor.rs`（hook）的 subprocess stdout/stderr 在 Windows 中文环境下正确解码 GBK→UTF-8，不再显示乱码
- 共享 `decode_output_bytes()` 提取到 `peri-agent/encoding.rs`，消除重复代码
- `shell_exec.rs` 中文 anyhow context 消息改为英文

---

## v0.6.18 — 2026-06-26

### i18n

- **peri-lsp 硬编码中文改英文**：error.rs 12 处、transport.rs 8 处、client.rs 4 处、pool.rs 8 处，共 32 处 `#[error()]` / tracing / 错误字符串
- **peri-agent 硬编码中文改英文**：sqlite_store.rs 2 处、filesystem.rs 4 处，共 6 处 anyhow context 消息

---

## v0.6.17 — 2026-06-26

### i18n

- **spinner 和 thinking 块跟随语言设置**：peri-widgets 新增 `set_mode_with_label()` / `pick_verb_from()` 接口，TUI 调用方通过 `lc.tr()` 传入翻译后的 label。用户 `/lang en` 后 spinner 显示 "Thinking…"，`/lang zh-CN` 显示 "思考中…"
- 新增 `spinner-thinking` / `spinner-tool-use` / `spinner-responding` / `spinner-thinking-header` 翻译 key（en + zh-CN）

---

## v0.6.15 — 2026-06-25

### Bug Fixes

- **TUI 模型切换快捷键收敛**：删 Ctrl+Shift+T / Alt+Shift+M（与 Ctrl+P 命令面板重叠），统一 Ctrl+P 作为 Provider/Model/Effort 完整选择入口
- **Ctrl+T 硬编码 alias bug**：原硬编码 `[opus, sonnet, haiku]` 三选一，未按当前 Provider 实际配置过滤——切到只配 1 个 alias 的 Provider 时无法切换。改为从激活 Provider 的 `ProviderModels` 动态收集非空 alias

### Documentation

- CLAUDE.md 新增「PR / Issue 流程」+「分支命名规则」段落
- 分支名禁用 `#` 字符（会让 GitHub Actions `pull_request` trigger 静默失效）
- spec/issues/ 补模型切换快捷键收敛 issue 详细分析文档

### Chore

- 清理误传的 `.claude/CLAUDE.md`（adim 钉钉/PowerShell/PHP 那套无关内容），加入 `.gitignore`

---

## v0.6.13 — 2026-06-25

### npm 包

- npm 包二进制命名统一为 `cc-code-*`（原 `peri-*`），与 CI workflow 对齐
- `install.js` 下载文件名、解压目标、Windows wrapper 全部改为 `cc-code`
- `bin/cc-code` wrapper 查找 `cc-code-bin` / `cc-code.exe`
- `npm/README.md` 命令示例更新为 `cc-code`
- 删除 `mimo-code-vs-peri-analysis.md`

---

## v0.99.14 — 2026-06-02

### Performance

- 全局分配器从 mimalloc 切换到 jemalloc，碎片管理更优
- tokio worker_threads 限制为 4，18 核机器节省约 56 MB 栈空间
- list_threads 排除 cached_context 大字段，每线程内存从约 1 MB 降至约 1 KB
- LlmCallStart.messages 改为 Arc\<Vec\>，消除每次 LLM 调用的全量 clone
- history_for_cancel 用 Option\<MessageId\> 替代完整消息 clone

### Features

- **Rewind 对话回滚**：双击 ESC 弹窗选择回滚点，支持 /rewind 命令
- **/gc 命令**：手动内存回收 + RSS/jemalloc breakdown 诊断

### Bug Fixes

- PermissionRequest hook 在 Bypass/AutoMode 下不应触发
- 从 ~/.claude/settings.json 加载全局 hooks + TUI 退出时 fire SessionEnd
- /clear 时关闭旧 session 防内存泄漏
- 过滤 ACP 下发命令中与本地注册表重复的条目
- AgentResult invoke 消息优化，防止 LLM 轮询循环

### Refactoring

- CLAUDE.md 拆分为子模块文件
- 提取 ACP 共享逻辑，消除 TUI/Stdio 重复代码
- 移除 /split 命令
