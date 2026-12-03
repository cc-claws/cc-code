<div align="center">

[English](README.md) | **中文**

# cc-code

**用开源模型跑 Agent Loop — Rust 写的终端编程助手，兼容 `.claude/` 生态全家桶**

DeepSeek-V4-Pro + Mimo-2.5Pro + GLM-5.1 驱动，`.claude/` 配置零迁移。

[![npm](https://img.shields.io/npm/v/@cc-claw/code)](https://www.npmjs.com/package/@cc-claw/code)
[![GitHub stars](https://img.shields.io/github/stars/cc-claws/cc-code?style=social)](https://github.com/cc-claws/cc-code/stargazers)
[![License](https://img.shields.io/badge/license-Apache%202.0-blue?style=flat-square)](LICENSE)
[![Website](https://img.shields.io/badge/website-cc--claw.com-orange?style=flat-square)](https://www.cc-claw.com)
[![GitHub last commit](https://img.shields.io/github/last-commit/cc-claws/cc-code?style=flat-square)](https://github.com/cc-claws/cc-code/commits/main)

<p align="center"><code>npm install -g @cc-claw/code</code></p>

### 🌐 官网：**[cc-claw.com](https://www.cc-claw.com)**

[为什么选 cc-code](#为什么选-cc-code) · [Auto 模式](#auto-模式jev-语义门) · [核心能力](#核心能力) · [安装](#安装) · [Nobody Coding](#我们怎么用-nobody-coding-造-cc-code) · [致谢](#致谢)

</div>

## ❤️ Sponsor

> [想出现在这里？](mailto:wismyzhizi2018@gmail.com)

<details open>
<summary>Click to collapse</summary>

[![Kimi K2.6](assets/partners/logos/kimi.png)](https://platform.moonshot.cn/console?aff=4D2GLR)

Kimi K2.6 是 Moonshot AI 开源的原生多模态 Agent 模型，专为长程编程、编程驱动设计和群组任务编排而生。支持前端、DevOps、性能优化、全栈工程等复杂端到端工作流。邀请码：4D2GLR。[点击注册](https://platform.moonshot.cn/console?aff=4D2GLR)

---

<table>
<tr>
<td width="180"><a href="https://platform.xiaomimimo.com?ref=JBEYTF"><img src="assets/partners/logos/mimo.png" alt="Xiaomi MiMo" width="150"></a></td>
<td>小米顶尖模型 MiMo V2.5，通过邀请码注册：双方各得 ¥10 API 体验金 + 首单 9 折。邀请码：JBEYTF。<a href="https://platform.xiaomimimo.com?ref=JBEYTF">点击注册</a>（注册后自动填入 · 体验金 40 天有效）</td>
</tr>

<tr>
<td width="180"><a href="https://www.bigmodel.cn/glm-coding?ic=MR7BVITFAY"><img src="assets/partners/logos/glm.png" alt="GLM" width="150"></a></td>
<td>智谱 GLM Coding Plan — 国内顶流编程大模型，20+ 主流工具全适配，性价比拉满。<a href="https://www.bigmodel.cn/glm-coding?ic=MR7BVITFAY">立即参与「拼好模」</a></td>
</tr>
</table>

</details>

---

## 为什么选 cc-code？

| 对比项 | 其他终端 Agent | cc-code |
|--------|---------------|------|
| **Peri 专用子代理在 T3 Code 显示为独立任务卡** | v0.6.312 | T3 Code 的通用 ACP 客户端可经 `model_config` 把 Peri 代理选择传给委派线程，但此前这个选择无处落地，专用代理与普通子代理在客户端看来毫无区别。现新增 ACP 会话配置项 `cc_code_subagent_profile`，以 `agent:<id>` 形式下发；`profile_value` 对 id 做三重校验（`is_safe_agent_id`、首段必须为 `Component::Normal`、禁止控制字符）以防路径穿越。委派请求携带所选 profile，并在任务正文写入 `[cc-code subagent profile]` 头，服务端据此校验 T3 转发的正文与已选代理一致，防止串档。`cc-tui/src/acp_stdio.rs` 通过握手与会话选项管理代理配置，将选择限定在目标会话。`cc-middlewares` 共享代理定义解析与执行器构建，原生权限判定与生命周期 hook 保持不变。上下文分叉、显式目录或模型覆盖、超时与专用代理的 worktree 仍按原生方式执行（#1136）。 |
| **接入 T3 Code 子 agent 委派与结果回传** | v0.6.311 | T3 Code 的通用 ACP 接入会遗漏 Peri 子 agent 的任务过程，父回合结束后也可能收不到结论。现 ACP 握手及会话生命周期接入 T3 的会话级 MCP，常规子 agent 通过 `delegate_task` 创建可展开子任务；`child_session.rs`、`event_sink.rs` 按客户端能力发送子会话正文、工具关联与结束状态，补齐成功、失败、取消三种回传。`cc-middlewares` 以原样的可执行文件路径与参数启动 MCP，并为无子会话能力的客户端在原工具调用中回传最终结果。T3 Code 中原生子任务独立展示工具过程与完成状态，并在完成时唤醒主线程；Peri 专用角色与执行选项仍由原执行器处理（#1135）。 |
| **stdio 会话接线 cwd 句柄，失败回合不再被记成成功** | v0.6.310 | T3 Code 经 `acp` 子命令（stdio）接入时有两个协议层缺口。其一，`EnterWorktree` 切换的会话目录没有共享给 `AgentPool`，下一轮构建 agent 时会退回 `session/new` 时的初始目录；现 `SessionInfo` 增加 `session_cwd` 句柄，每轮从句柄取当前 cwd 写入 `AgentPool`。其二，agent 内部失败（LLM / 工具链异常）仍以 `end_turn` 返回，客户端只能把这一轮显示成「完成」；现 `turn_completion` 失败返回 `TurnCompletion::Failed`，`PromptResult` 携带失败原因，prompt 响应对 Failed 回 JSON-RPC `internal_error`（-32603）。仅影响 stdio ACP 会话，TUI 内嵌路径（`acp_server`）行为不变；取消与迭代上限仍走各自的 `StopReason`（#1134）。 |
| **后台 bash 显示可读摘要并标记为 monitor** | v0.6.309 | `run_in_background` 返回的是写给模型看的协议文本（`<background-task-started><task-id>..</task-id><command>..</command>..`），ACP 客户端照原样渲染，用户在界面上看到的是一长串标签，且这条命令被当成「已结束的命令」而非「仍在运行的后台任务」。T3 的后台面板由 flavor 钩子驱动，生产代码里没有任何实现，属预留接口、agent 侧无法注册；但面板 kind 的判定依赖 agent 可控字段——`case "command_execution": kind: item.monitor === true ? "monitor" : "command"`，而 `monitor` 来自 `rawInput.variant`。现后台 bash 注入 `variant="monitor"`，启动 XML 摘要成可读文本（命令 / 任务 id / 输出路径）并**保持字符串形态**——任务只是刚启动，谎报 `exitCode` 是错的；前台 bash 仍转成 `{type:"bash", output, exitCode}`。改动仅在 stdio 出站路径（`normalize_tool_payload`），TUI 走 `session_update_payload` 不经归一，且 TUI 自身要解析这段 XML 渲染后台任务卡片，故以 `test_tui_path_keeps_raw_background_xml` 锁死（#1132）。 |
| **审批失败时保留客户端错误载荷** | v0.6.308 | 客户端把真实成因放在 ACP error 的 `data` 字段里（T3 的 handler 内部抛错会被包成 `internalError`，cause/detail 都在 `data`），而 `AcpError` 的 `Display` 只输出 code 和 message，broker 又只打印 `Display`，于是「ACP request handler failed」之后最关键的那条线索被静默丢弃，排障只能靠猜。现 `describe_acp_error` 把 code + message + data（截断）拼成一行；transport 错误分支同时带上 `session_id` / `tool_call_id` / `tool_name`，便于把失败请求与具体工具调用对上；响应解析失败时一并打印原始响应；拒绝理由也使用同一份描述，让模型能看到失败原因。`truncate_for_log` 改为按字符边界截断——`&s[..n]` 对 CJK 会 panic（#1131）。 |
| **工具调用补发程序名 `name`，修复 T3 无法识别子 agent** | v0.6.307 | T3 判定子 agent 用的是 `tool.data.name`（`extractClaudeSubagentUpdate` 中非 `"Agent"` / `"Task"` 直接 return），而非 title；`name` 是 ACP spec 的 UNSTABLE 可选字段，`agent-client-protocol-schema` 0.12 里没有它，序列化时根本不会出现（实测只有 kind/rawInput/sessionUpdate/status/title/toolCallId 六个字段）。后果是 `extractSubagentUpdate` 恒返回 `undefined`，Agent 退化成普通卡片，v0.6.306 的 `subagent_update` 没有归属对象。现对 `tool_call` / `tool_call_update` 补发 `name`（取 title，不覆盖已有值），`Agent`/`Task` 去掉 `kind: Execute` 以免不认识 name 的客户端渲染成空命令卡片，审批判定不受影响。同批修正 Grep（上下文行 `path:12-: text` 让 `parseGrepOutput` 整段放弃、退化成纯文本，出站抹掉分隔符归一为 `path:12: text`）、Bash（`rawOutput` 转 `{type:"bash", output, exitCode}`，退出码从 `[Exit code: N]` 解析，失败命令才有退出码徽标）、WebSearch（kind 由 `fetch` 改为 `search` 并补 `rawInput.variant="web_search"`，否则 `fetch` 分支把 query 当结果 URL 画出伪链接）。Glob 曾改 Other 但因撞上自 #333 锁定的 `Glob => Search` 约定而回退。形状归一化拆到 `client_session_update_payload`，仅由 `StdioEventSink` 调用，TUI 拿到的 Bash `rawOutput` 仍是字符串（#1130）。 |
| **子 agent 暴露为标准 ACP 子会话** | v0.6.306 | T3 / Zed 只有收到带 `childSessionId` 的 `subagent_update` 通知才会为子 agent 建立可展开的独立会话，而此前子 agent 内容只走 `peri/*` 私有通道，标准客户端无从归属。现新增 `ChildSessionRegistry`：`instance_id` 到子会话 id 的稳定映射，id 由父会话派生（`<parent>-sub-<instance>`），终态释放，重复宣告折叠为一次；生命周期 `started`/`stopped` 翻译为 `subagent_update`（running/completed/failed），客户端按未知 `sessionUpdate` 兜底解码，无需能力协商。`TransportEventSink`（TUI）与 `StdioEventSink`（cc-code acp / T3）两条路径都实时以子会话 `sessionId` 下发子 agent 的 `agent_message_chunk`，`StdioEventSink` 的 `ChildStreamBuffer` 聚合缓冲随之删除——它存在只是因为客户端无法归属来源。`_peri.sourceAgentId` 保留，本地 TUI 路由不受影响。另 `infer_tool_kind` 给 `Agent`/`Task` 映射 `Execute`，子 agent 会执行任务并可能改文件，缺 kind 时客户端回落 `other`，审批策略无法区分只读与执行（#1129）。 |
| **ACP 工具结果改用标准 diff 内容** | v0.6.304 | 用 T3 Code 经 ACP 打开文件改动的差异时，只显示「不支持的差异格式，正在显示原始补丁」加一行 `Added 1 line to ...` 摘要。客户端渲染代码差异依赖两处标准 ACP 字段，而此前都未下发：`ToolCall.locations`（把调用归属到文件）与 `ToolCallUpdate.content: [{type:"diff", path, oldText, newText}]`（改动本体）。缺字段时客户端只能从 `rawOutput` 摘要里解析补丁，失败即退回原始文本。现 `cc-acp/src/event/mapper.rs` 在 `ToolStart` 对 `Write/Edit/MultiEdit` 下发 `locations`，并按 `toolCallId` 记录执行前快照与入参（事件泵顺序处理，Start 必先于 End）；`ToolEnd` 据此组装 `ToolContent::Diff`——`oldText` 只取快照（未知不猜），`newText` 优先入参 `content`、其次读落盘结果，新旧一致时不下发以免出现空补丁。既有 `_meta.peri.fileSnapshot` 保持不变，TUI 行为不受影响。权限请求同时补上 `toolCall.kind` 与 `locations`，提问 id 统一 trim、去重并在回填时还原（#1126）。 |
| 运行时 | Node.js / Bun，动辄吃 1GB 内存 | Rust 原生，启动快，~50MB 内存 |
| 模型绑定 | 锁死一家 LLM | 随便换：Anthropic、OpenAI 兼容、DeepSeek、GLM |
| Prompt 缓存 | 每轮重算，token 白烧 | 冻结 system prompt，95-99% 缓存命中率 |
| 工具加载 | 全量塞进每轮请求 | 核心工具常驻，其余 Tool Search 按需懒加载 |
| IDE 集成 | 只有终端 | ACP 协议，Zed 等 IDE 直连 |
| `.claude/` 生态 | 不兼容 | 直接用 `.claude/` 配置、agents、skills、hooks、MCP |
| 安全判定 | 每条危险命令都要你确认 | JEV 语义门 —— 独立 LLM 判定，只在判不准时才弹窗 |

---

## Auto 模式：JEV 语义门

`Auto` 是默认权限模式（fail-closed）。它不逐条问你，而是分两层决策：

- **确定性层** —— 你自己写的规则、内置硬黑名单、只读快车道。零成本，不依赖任何凭据。
- **JEV 语义门** —— 独立的 LLM 判定服务（`JEV_MODEL`，默认 `openrouter/typesafe/jev-1.13`），走自己的端点（`JEV_ENDPOINT`）和密钥（`JEV_API_KEY`）。它按条件集给这次调用打分，**只有落进不确定区间时才弹一次确认窗**。

没配判定凭据时，确定性层照常生效，再由 LLM 分类器兜底；没有确认通道时（子 agent、`-p`）一律拒绝。判定全程不占用会话模型 —— 安全校验不花你的上下文 token。`Shift+Tab` 在 `Auto` 与 `Bypass` 间切换。

> 更多底层架构、兜底分类器工作原理与故障排查详见 [Auto 模式与权限把关指南](docs/auto-mode-guide.md)。

---

## 核心能力

| 能力 | 说明 |
|------|------|
| **Rust 原生** | 快启动、低内存、零运行时开销 |
| **Context 优化** | system prompt 冻结 + 动态内容隔离，token 不浪费 |
| **多 LLM 支持** | Anthropic / OpenAI 兼容 API，DeepSeek、GLM 随便切 |
| **`.claude/` 生态兼容** | `.claude/` 配置、agents、skills、hooks、MCP、子 agent 直接复用 |
| **流式 Markdown** | 代码块、表格、diff 实时渲染 |
| **ACP 协议** | 接入 Zed 等 IDE，也支持自建 "Cloud Code" 平台 |
| **Auto Compact** | 长会话自动压缩，保持响应快且省 token |
| **Sub-Agent 并发** | 后台子 agent 并行执行，支持 fork 和 background 模式 |
| **Git Worktree** | `--worktree` 在隔离 checkout 中启动会话，`EnterWorktree` / `ExitWorktree` 让 Agent 进出独立工作目录，后续 shell 与文件工具调用立即使用新目录；子 Agent 可用 `isolation: "worktree"` 获得独立 checkout |
| **HITL 审批** | 敏感操作由 JEV 语义门拦截 —— 独立 LLM 判定，只在判不准时才弹窗 |
| **双引擎文件搜索** | Grep/Glob 优先使用外部 ripgrep 二进制，回退到内置 Rust 引擎 |
| **Monitor / Sleep 工具** | 等待条件用 `Monitor`（后台起任务 + 输出文件）、单纯等待用 `Sleep`（不占 shell 进程），前台裸 `sleep N` 会被拦截并给出指引 |

### v0.6.x 新增功能

**不再把 `<system-reminder>` 原文漏给 hook 与界面（v0.6.285）：** hook 收到的用户提示词里，此前会带上 `cc-tui` 拼接后台任务通知用的 `<system-reminder>` 标签原文，桌面宠物 clawd 等外部组件会直接显示 XML。现在 `cc-middlewares` 在调用 `UserPromptSubmit` 前按区间切掉整段提醒；界面侧按「开标签前有无用户正文」区分形态——拼接在用户输入之后的提醒连同正文一并切除（通知本就由系统提示行单独呈现），整条被标签包住的 compact 摘要只剥标记、保留正文。详见 [CHANGELOG](./CHANGELOG.md)。

**前台裸 `sleep` 改为引导使用 Monitor / Sleep（v0.6.285）：** 模型写 `sleep 30` 干等时会占住整个 shell，期间无法中断也看不到输出。现在前台 `Bash` 以 `sleep N`（N ≥ 2 秒）开头会直接拒绝，并提示改用 `Monitor` 等待条件、或用 `Sleep` 单纯等待（后者不占 shell 进程、可 Ctrl+C 打断）；不足 2 秒的限流写法与后台执行照常放行。详见 [CHANGELOG](./CHANGELOG.md)。

**审批弹窗补描述行与文件级 diff 预览（v0.6.206）：** 工具入参带 `description` 时，弹窗在标题下方单独显示说明行；`Write`/`Edit` 审批改为文件级全文 diff 预览（新建文件走带行号与语法高亮的代码预览），文件读不到、超限或片段定位不到时回退片段 diff。弹窗布局与配色对齐参考实现：顶部满宽实线、内容区上下虚线、编号选项、底部固定快捷键提示，diff 主题随 `/theme` 切换生效。详见 [CHANGELOG](./CHANGELOG.md)。

**Grep / Glob 对齐参考实现最新规范（v0.6.202）：** `Grep` 描述强调与权限审查 UI、可点击文件链接（`file_path:line_number`）集成，补 ripgrep 语法转义与跨行模式说明，参数新增 `context` 别名（等价 `-C`）并支持解析；`Glob` 明确按修改时间倒序、返回 cwd 相对路径，禁止传 `"undefined"` / `"null"` 字面量，无匹配统一返回 `No files found`、截断改用标准提示文案。ripgrep 引擎与纯 Rust 引擎两条路径都做了路径相对化，系统提示词同步强化 Grep/Glob 优先，不再在 Shell 里裸调 `grep`/`rg`/`find`。详见 [CHANGELOG](./CHANGELOG.md)。

**项目 hooks 与用户/插件 agent 定义（v0.6.199）：** 项目 `.claude/settings.json` 的 hooks 现在真正加载（此前只读全局 hooks、项目 hooks 静默失效），用 `cc-code trust-project`（或 `CC_CODE_TRUST_PROJECT_HOOKS=1`）显式信任后执行。Agent 定义除项目级外，也在用户级（`~/.claude/agents/`）和插件中查找，顺序为项目 > 用户 > 插件 > 内置。详见 [CHANGELOG](./CHANGELOG.md)。

**滚动与输入响应优化（v0.6.201）：** 后台准备布局时继续处理输入；稳定滚动复用已确认宽度，用户交互、流式输出与后台更新采用统一绘制节奏。全屏切换、窗口缩放和选区复制保持必要的帧顺序。详见 [CHANGELOG](./CHANGELOG.md)。

**只读 Bash 并入工具折叠组（v0.6.197）：** 文件查询类 Bash（`ls`、`cat`、`grep`、`rg`、`find`、`head`、`awk` 等）现在与 `Read` / `Grep` / `Glob` 并入同一个只读组，折叠摘要显示 `ran N shell commands`，与 `read`、`searched` 并列。判定改为**前端命令词法**——模型不再传 `file_inspect`（已从工具 schema 删除），`2>/dev/null` / `2>&1` 与引号内的分隔符、`>` 不再被误判成写盘。思考行收敛为一行摘要：运行中 `∴ Thinking for Ns…`、冻结后 `  Thought for Ns`，正文走 `Ctrl+O`。自动 compact 不再清空消息区，卡住检测也不再误伤连续编辑。详见 [CHANGELOG](./CHANGELOG.md)。

**文件查询类 Bash 折叠（v0.6.195）：** 只读查看文件的 Bash 调用现在可以并入只读工具组。模型通过可选参数 `file_inspect` 标记（单条命令同样适用），折叠摘要显示 `ran N shell commands`，与 `read`、`searched` 并列；失败的命令在折叠态仍保留退出码与 stderr，`Ctrl+O` 展开完整命令与输出。运行中、已转后台、模型显式设了 `timeout` 的命令不会折叠，实时输出与 `Ctrl+B` 提示不受影响。详见 [CHANGELOG](./CHANGELOG.md)。

**图片附件链接（v0.6.192）：** 每张已发送图片在用户正文下显示一行 `  ⎿  [Image #N]`。有保存路径且 OSC 8 开启时，引用保持自身柔和配色、无人工下划线，可在支持的终端中打开本地图片；`DISABLE_HYPERLINKS=1` 或缺路径时显示不可点击的普通文本，写盘失败不阻断发送。图片写入系统临时目录，恢复会话不保证链接可用。Phase 1 不向模型发送本地路径。完整范围见 [CHANGELOG](./CHANGELOG.md)。

**Skill 工作流（v0.6.191）：** 匹配任务通过核心 `Skill` 工具加载，`/skill-name args` 直接展开指令。专属卡片折叠展示加载结果，`context: fork` 等待隔离子代理完成，激活指令在压缩后恢复。详见 [技能机制](./spec/global/domains/skill-trigger.md)。

**界面语言：** TUI 和 CLI 帮助支持英文与简体中文。使用 `/lang en` 或 `/lang zh-CN` 保存偏好；未保存语言时，启动检测 `LC_ALL`、`LANGUAGE`、`LC_MESSAGES` 和 `LANG`，不支持的 locale 回退英文。未发布改动见 [CHANGELOG](./CHANGELOG.md)。

**输入交互对齐参考实现（v0.6.166）：** Agent 运行中斜杠命令 / Skills / @ 文件候选浮层可交互——方向键/Tab 导航，Enter 仅补全已选中候选，Esc 先关浮层、再按才中断 Agent；「立即补充」遇前台命令时给 2 秒宽限期，超时自动转后台；状态栏权限模式标签新增 `⏵⏵` 前缀。详见 [CHANGELOG](./CHANGELOG.md)。

**子 Agent 取消（v0.6.139）：** 用自然语言让主 Agent 停掉某个子任务即可——模型走 `Agent(action="stop", task_id="bg-…")` 按 `task_id` 精确取消（**不做模糊匹配**，避免停错描述相似的兄弟任务），停止结果回给模型含任务摘要的确认，时间线打印 `• Agent "x" was stopped by main Agent`，抽屉行转为**红色实心 `●`** + `stopped by main Agent`（用户按键停止则显示 `stopped by user`）。等待期间主视口显示 `✻ Waiting for N background agents to finish`。

**子 Agent Prompt 卡片（v0.6.139）：** 主视口按 `Ctrl+O` 进入详细模式后，后台子任务的启动摘要由极简树形切换为经典工具卡片——`● Agent(任务预览)` + `  └ Backgrounded agent` + `  └ Prompt:` + 指令**全文**（6 列悬挂缩进折行），再次 `Ctrl+O` 收回，无需进入子视口即可核验下发给各子 Agent 的指令。未发布改动见 [CHANGELOG](./CHANGELOG.md)。

| 功能 | 版本 | 说明 |
|------|------|------|
| **stdio 路径聚合子 Agent 流式输出** | v0.6.303 | ACP stdio 客户端里，子 Agent 的流式正文会与主 Agent 的消息互相穿插——一句话被切成碎片、顺序错乱；子 Agent 在 turn 结束后继续输出时，客户端还会反复发起续接轮次，时间线读起来断断续续。`StdioEventSink` 此前把每个子 Agent 的 `agent_message_chunk` 原样下发，来源身份只放在私有字段 `_peri.sourceAgentId`：TUI 据此路由到独立子视口，stdio 客户端直接忽略，所有流汇成一条。现新增 `ChildStreamBuffer` 按 `sourceAgentId` 聚合正文，`push_event` 不再转发任何带 `source_agent_id` 的事件（子 Agent 的思考与工具调用一并丢弃），该子 Agent 上报 `stopped` 时整段作为一条消息发出，`push_done` 清理取消路径的残留。仅影响 stdio，TUI 走 `TransportEventSink` 行为不变；子 Agent 过程不再实时可见，改为收尾时一条消息（#1123, #1124）。 |
| **修复 Windows ACP 会话启动卡住** | v0.6.302 | Git Bash 和 Python 版本探测统一使用空 stdin，避免继承 ACP 正在读取的输入管道；增加 2 秒探测超时，超时后终止、回收检测进程树，避免 `session/new` 一直等待。 |
| **`tools` 白名单支持前缀通配** | v0.6.301 | `agent.md` 的 `tools` 只认整表 `*` 和精确名，`mcp__nt-query-mcp__*` 被当作字面量与 `mcp__nt-query-mcp__nt-order-query` 精确比较、永不相等，该 server 下全部 MCP 工具被 `filter_tools` 剔除。子 agent 因此拿不到任何 MCP 工具，实际退回用 `Bash` + `curl` 手工走 `initialize` / `tools/list` / `tools/call`——白名单本应是最小权限边界，结果既没生效也没被察觉。同一套「空 / 唯一 `*` / 精确匹配」判定散落在三处（`subagent/fork.rs` 的 `filter_tools`、`subagent/tool/mod.rs` 的 `tool_is_visible`、`subagent/tool/permission.rs` 的 `resolve_call`），只改其一会造成「filter 放行、permission 拒绝」。现抽出 `pattern_matches` / `allowed_matches` / `disallowed_matches` 共用，accept 尾部 `*` 前缀通配：通配去掉 `*` 后按前缀比较，`mcp__srv__*` 不会命中裸名 `mcp__srv`；`disallowedTools` 优先级不变，仍可按精确名禁用被通配放行的工具；精确名、整表 `*` 与大小写不敏感行为均保持。顺带修掉相邻缺陷：`filter_tools` 用原始名 `name == "Agent"` 排除递归，而 `tool_is_visible` 用规范名忽略大小写比较，小写 `agent` 实测能漏过（`FILTERED: ["Read", "agent"]`）让子 agent 拿到 Agent 工具继续派生，现统一为 `eq_ignore_ascii_case`（#1117, #1118）。 |
| **支持 OpenCode Go 网关的会话头与鉴权** | v0.6.300 | 把 provider 的 base URL 配置为 OpenCode Go（`opencode.ai`）推理端点后，请求会被网关以 400（`Request is missing x-opencode-session and cannot be routed efficiently`）拒绝——网关按会话路由并聚合 prompt cache，缺少稳定的会话头端点就实际不可用，Anthropic 端点还要求 Bearer 鉴权。`apply_opencode_session_header()`（`cc-agent/src/llm/mod.rs`）按 ACP 会话 ID 注入 `x-opencode-session`（跨轮次稳定）；该头刻意不按 host 过滤——base URL 可能经自建中转指向 OpenCode，不识别该头的 provider 只会忽略这个额外请求头，与既有无过滤的 `x-session-id` 透传策略一致。`is_opencode_endpoint()`（`url_util.rs`）按 host 判定 `opencode.ai` / `*.opencode.ai`（含 `opencode.ai.evil.com` 伪造反例测试）；Anthropic 端点改用 `bearer_auth` 同时保留 `x-api-key`，OpenAI 非流式与流式路径均注入会话头。`build_reqwest_client()` 同时声明 `User-Agent: cc-code/<版本>`，避免被网关判定为通用 SDK 流量（#1110, #1111，贡献者 ywsy）。 |
| **屏幕选区随消息区位移，弹窗撑开时不再盖进弹窗** | v0.6.298 | 拖选一段内容后不动鼠标，agent 此时弹出提问/审批弹窗，底部面板被撑高、消息区整体上移若干行；`ScreenSelection` 存的是绝对屏幕坐标且只在鼠标事件时重算，于是高亮仍画在旧行号上——压在弹窗之上，复制出来的也还是旧行号所在的内容（即弹窗底下的文字）。现新增 `ScreenSelection::shift_rows(rows, remap)`：在 `cc-tui/src/ui/main_ui/mod.rs` 每帧 `Layout::split` 之后、任何绘制之前，按消息区上下边 `y` 的差值把选区两端一起平移；`remap` 返回 `None`（该行被遮挡/裁掉）时整段选区作废（`clear`），因为只留半截高亮会让复制内容与高亮对不上。消息行内的 `TextSelection` 走内容锚点（`anchor_start`/`anchor_end`）逐帧重算，不受影响（#1108）。 |
| **补齐结果正文的 text_soft，重写后台 sleep 拦截提示** | v0.6.297, v0.6.298 | 接续同屏两档灰的修复：`render_group_bash_body` 的 `(No output)` 兜底、`ToolBlock` 的 `(No output)` / `Done`、以及详细模式下 `ToolCallGroup` 中 Search 命中这类通用结果正文，此前仍是 `inactive`，现一并改为 `text_soft`；`⎿` 折角配色与判定条件保持原样（仍按 `entry.is_error` 取 `error`/`inactive`），只有正文改色。`cc-tools/src/bash/mod.rs` 的 `blocked_sleep_message` 重写为完整说明，明确这是 `return Err` 拒绝执行而非警告，不再引导 until-loop / `run_in_background` / 拆短 sleep（这些要么被别处拦掉，要么不由提示决定）；该文案面向模型，按惯例固定英文（`cc-tools` 是叶子 crate，取不到 `cc-tui-core::i18n`）（#1105, #1107）。 |
| **工具摘要行与正文同色（text_soft）** | v0.6.297 | Read 工具折叠后的摘要 `⎿ Read 32 lines` 与 Glob 摘要此前取 `inactive`（默认主题 `#999999`），而相邻的 Bash 输出正文取 `text_soft`（`#D0D0D0`），一屏之内出现两档不同的灰，看着像渲染不一致。现 `cc-tui/src/ui/message_render/mod.rs` 三处摘要统一改为 `text_soft`：助手气泡折叠态的 Read 摘要、`ToolCallGroup` 组内的 Read 摘要、组内 Glob 摘要与其内容行。`⎿` 折角前缀仍为 `inactive`，「前缀暗、内容亮」的层级不变；展开后的正文、Bash 输出配色与主题调色板均未改动，其他使用 `inactive` 的位置（状态栏、占位符、分隔线、折叠提示）不受影响（#1105）。 |
| **思考摘要标题行与状态栏提示行同色（MUTED）** | v0.6.295 | 消息流的 `Thought for 15s, read 2 files, ran 4 shell commands (ctrl+o to expand)` 摘要行此前取 `theme::thinking_body()`（`inactive` 向 `subtle` 插值 0.7，默认主题得 `#666666`），而状态栏底部同一语义层级的提示行取 `MUTED`（`#999999`）；一档明暗之差让标题看着比状态栏更沉。现在两处摘要行——助手气泡的 `Reasoning` 分支与 `ToolCallGroup` 的 `thinking` 分支——改用 `theme::cur().inactive`：默认主题精确为 `#999999`，与 `MUTED` 一致，其余主题各随自身调色板。思考正文不动，仍是更暗的 `theme::thinking_body()`，标题与其下的内容保持一档差，`dim_markdown_lines` / `push_thinking_body` 的配色也未改（#1101, #1102）。 |
| **长日志滚动不再构造整条消息的渲染成品** | v0.6.294 | 虚拟渲染此前把「测量」和「发布」耦在一起——滚进长消息中部时先按整条消息构造一份渲染成品（渲染行、换行映射、链接）再丢掉，真正发布视口时又整条复制一次；跨多条消息快速翻页还会把已装载的分段一路累积，直到发布阶段才开始淘汰，进程工作集随之抬升。现在两者解耦：`render_layout` 新增 `measure_viewport`，只做相对滚动定位与高度测量，不复制渲染行；`render` 才按视口范围发布成品，每个分段只发布可见行加两侧各一屏的已测量缓冲——40 行视口滚进 10,001 行日志中部时只发布 120 行，与整条渲染逐行等价（布局测试比对参考渲染的同一区段），滚动锚点与链接命中保持精确。分段驻留改用 `lru` crate 的 `LruCache`（工作区依赖），每次装载分段即按字节淘汰，普通分段共享 16 MiB 估算预算，超预算的单个分段可独占缓存；原先的 `evict` 只在发布末尾跑，且用 `used_at` 时间戳自选受害者。`/gc` 的渲染内存合计把虚拟驻留分段计入，已发布窗口仍单独估算，避免重复计数。`RenderWorker` 缓存 `has_live_sources`，不再每轮扫描全部源消息判断是否有活跃工具（#1098, #1099）。 |
> 更早版本见 [CHANGELOG](./CHANGELOG.md)。

---

## 安装

支持 macOS (x86_64 / Apple Silicon)、Linux (x86_64 / aarch64)、Windows (x86_64)。

### npm（推荐）

```bash
npm install -g @cc-claw/code
```

安装过程不执行任何脚本：二进制放在平台专属的可选依赖包（`@cc-claw/code-<平台>-<架构>`）里，npm 按操作系统与架构自动选中其中一个。因此普通安装、`--ignore-scripts`、pnpm、bun 都能用，安装期也不需要访问 GitHub。

> [!NOTE]
> 用 `--omit=optional` / `--no-optional` 安装会导致二进制缺失，此时运行 `cc-code` 会打印明确的补救说明，而不是 `ENOENT`。

Windows on ARM 暂无原生构建，可显式安装 x64 版本：`npm install -g --arch=x64 @cc-claw/code`。

### 升级

```bash
npm update -g @cc-claw/code
```

### macOS / Linux（脚本安装）

```bash
curl -fsSL https://raw.githubusercontent.com/cc-claws/cc-code/main/scripts/install.sh | bash
```

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/cc-claws/cc-code/main/scripts/install.ps1 | iex
```

---

## 我们怎么用 Nobody Coding 造 cc-code

**Nobody Coding** 字面意思：没有人类写过一行 cc-code 代码 — 架构、TUI、harness tuning 全是 AI 干的。人决定 *做什么*，AI 想 *怎么做*。你不是在结对编程，你是在管一个不睡觉的工程师。cc-code 99% 的代码都是这么来的。

> 最近的 commit 几乎全是 DeepSeek、Mimo 和 GLM 的产出。Claude 只在最初参与过。

### 典型工作流

| 你要做的事 | 流水线 |
|-----------|--------|
| 发现 bug 或技术债 | `issue-create` → `systematic-debugging` → `writing-plans` → `subagent-driven-development` → `issue-archive` → 改进 CLAUDE.md |
| 开新功能 | `brainstorming` → `writing-plans` → `subagent-driven-development` |
| 代码库变乱了 | `slop-cleaner` → `writing-plans` → `subagent-driven-development` |
| 需要理解架构 | `teacher` → 分配任务 → `teacher` |

---

## 仓库结构

```text
cc-code/
├── cc-agent/                # 核心：Agent loop、工具系统、持久化、遥测
│   └── README.md              # Agent 框架使用指南
├── cc-tools/                # 叶子工具 crate：无状态核心工具与跨平台进程包装
│   └── README.md              # 工具清单与契约
├── cc-terminal/             # 跨平台终端底层：终端后端、视口、剪贴板、ConPTY
│   └── README.md              # 终端后端与能力说明
├── cc-middlewares/           # 中间件：HITL、SubAgent、Skills、MCP、Hooks（文件/终端工具已下沉至 cc-tools / cc-terminal）
│   ├── README.md              # 中间件概览
│   └── CLAUDE.md              # 开发指南和陷阱记录
├── cc-tui-core/             # 会话核心与展示模型：i18n、主题、markdown 解析、MessageViewModel
│   └── README.md              # 展示模型与核心状态
├── cc-tui/                  # TUI 应用 (Ratatui)
│   ├── README.md              # TUI 使用指南
│   └── CLAUDE.md              # 开发指南和陷阱记录
├── cc-acp/                  # ACP 服务层：桥接 TUI/IDE 与 Agent
│   └── README.md              # ACP 架构和数据流
├── cc-widgets/              # Widget 组件库
│   └── README.md              # 组件列表和使用示例
├── cc-compress/            # 叶子 crate：CLI 输出压缩过滤器（ANSI 剥离、token 守卫、相邻行去重）
│   └── README.md              # 压缩过滤器与契约
├── cc-lsp/                  # LSP 客户端库
│   └── README.md              # LSP 操作和配置
├── langfuse-client/           # Langfuse 遥测客户端
│   └── README.md              # 遥测配置和使用
├── npm/                       # npm 包：平台可选依赖 + bin 启动器
│   └── README.md              # npm 包说明
├── scripts/
│   ├── install.sh             # macOS / Linux 安装器
│   └── install.ps1            # Windows 安装器
├── spec/                      # 设计文档与规范
│   ├── global/                # 全局架构文档
│   ├── issues/                # Issue 分析文档
│   └── archive/               # 已归档的 feature 规范
├── docs/                      # 长文文档（prd、adr、designs、acp）
├── human/                     # 人工走查清单
├── CLAUDE.md                  # 项目开发指南
├── CHANGELOG.md               # 版本变更记录
├── CONTRIBUTING.md            # 贡献指南
├── DEVLOG.md                  # 开发日志（里程碑）
├── README.md
├── README_ZH.md
├── TUI-STYLE.md               # TUI 命令 / 快捷键 / 交互参考
└── LICENSE                    # Apache 2.0
```

---

## 致谢

| 项目 | 说明 |
|------|------|
| [Peri (KonghaYao)](https://github.com/KonghaYao/peri) | 本项目 fork 自 Peri，基于 Apache 2.0 协议分发，感谢原作者的开创性工作 |
| [Superpowers](https://github.com/obra/superpowers) & [Matt Pocock's Skills](https://github.com/mattpocock/skills) | 驱动 cc-code AI 工程工作流的 skill 套件 |
| [ACP](https://agentclientprotocol.com/) | Agent-IDE 通信开放协议 |
| [rmcp](https://github.com/anthropics/rmcp) | Rust MCP 客户端库 |
| [Ratatui](https://ratatui.rs) & [Tokio](https://tokio.rs) | TUI 框架和异步运行时 |
| [Langfuse](https://langfuse.com) | LLM 可观测性 |
| [Zed](https://zed.dev) | 第一个 ACP 兼容 IDE，验证了协议可行性 |

---

## Star History

[![Star History Chart](https://api.star-history.com/svg?repos=cc-claws/cc-code&type=Date)](https://www.star-history.com/#cc-claws/cc-code&Date)

---

## 许可证

[Apache License 2.0](LICENSE) — 可自由使用、修改、分发，包括商业用途。
