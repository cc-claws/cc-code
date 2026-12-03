<div align="center">

**English** | [中文](README_ZH.md)

# cc-code

**Terminal coding agent powered by open-source models — Rust-built, `.claude/` ecosystem compatible**

DeepSeek-V4-Pro + Mimo-2.5Pro + GLM-5.1 driven, zero migration from `.claude/` config.

[![npm](https://img.shields.io/npm/v/@cc-claw/code)](https://www.npmjs.com/package/@cc-claw/code)
[![GitHub stars](https://img.shields.io/github/stars/cc-claws/cc-code?style=social)](https://github.com/cc-claws/cc-code/stargazers)
[![License](https://img.shields.io/badge/license-Apache%202.0-blue?style=flat-square)](LICENSE)
[![Website](https://img.shields.io/badge/website-cc--claw.com-orange?style=flat-square)](https://www.cc-claw.com)
[![GitHub last commit](https://img.shields.io/github/last-commit/cc-claws/cc-code?style=flat-square)](https://github.com/cc-claws/cc-code/commits/main)

<p align="center"><code>npm install -g @cc-claw/code</code></p>

### 🌐 Official Website: **[cc-claw.com](https://www.cc-claw.com)**

[Why cc-code](#why-cc-code) · [Auto Mode](#auto-mode-the-jev-semantic-gate) · [Core Capabilities](#core-capabilities) · [Install](#install) · [Nobody Coding](#how-we-built-cc-code-with-nobody-coding) · [Acknowledgments](#acknowledgments)

</div>

## ❤️ Sponsor

> [Want to appear here?](mailto:wismyzhizi2018@gmail.com)

<details open>
<summary>Click to collapse</summary>

[![Kimi K2.6](assets/partners/logos/kimi.png)](https://platform.moonshot.cn/console?aff=4D2GLR)

Kimi K2.6 is an open-source, native multimodal agentic model from Moonshot AI, built for long-horizon coding, coding-driven design, and swarm-based task orchestration. It handles complex end-to-end engineering work across front-end, DevOps, performance optimization, and full-stack workflows. Invite code: 4D2GLR. [Register here](https://platform.moonshot.cn/console?aff=4D2GLR)

---

<table>
<tr>
<td width="180"><a href="https://platform.xiaomimimo.com?ref=JBEYTF"><img src="assets/partners/logos/mimo.png" alt="Xiaomi MiMo" width="150"></a></td>
<td>Top-tier model MiMo V2.5 from Xiaomi. Register with invite code: both get ¥10 API credit + 10% off first order. Invite code: JBEYTF. <a href="https://platform.xiaomimimo.com?ref=JBEYTF">Register here</a> (auto-filled on registration · credit valid for 40 days)</td>
</tr>

<tr>
<td width="180"><a href="https://www.bigmodel.cn/glm-coding?ic=MR7BVITFAY"><img src="assets/partners/logos/glm.png" alt="GLM" width="150"></a></td>
<td>GLM Coding Plan from Zhipu AI — top-tier coding model in China, compatible with 20+ mainstream tools, best value. <a href="https://www.bigmodel.cn/glm-coding?ic=MR7BVITFAY">Join now</a></td>
</tr>
</table>

</details>

---

## Why cc-code?

| Comparison | Other Terminal Agents | cc-code |
|------------|----------------------|------|
| Runtime | Node.js / Bun, easily eats 1GB RAM | Rust native, fast startup, ~50MB memory |
| Model Lock-in | Locked to one LLM | Switch freely: Anthropic, OpenAI-compatible, DeepSeek, GLM |
| Prompt Cache | Recompute every turn, wasting tokens | Frozen system prompt, 95-99% cache hit rate |
| Tool Loading | All tools stuffed into every request | Core tools resident, rest lazy-loaded via Tool Search |
| IDE Integration | Terminal only | ACP protocol, Zed and other IDEs connect directly |
| `.claude/` Ecosystem | Incompatible | Use `.claude/` config, agents, skills, hooks, MCP directly |
| Safety Gate | Prompts you for every risky command | JEV semantic gate — a dedicated LLM judge that only prompts when it isn't sure |

---

## Auto Mode: The JEV Semantic Gate

`Auto` is the default permission mode (fail-closed). Instead of asking you about every call, it decides in two layers:

- **Deterministic layer** — your own rules, the built-in hard-deny list, and a read-only fast lane. Zero cost, no credentials required.
- **JEV semantic gate** — a dedicated LLM judge (`JEV_MODEL`, default `openrouter/typesafe/jev-1.13`) reached over its own endpoint (`JEV_ENDPOINT`) with its own key (`JEV_API_KEY`). It scores each call against a set of conditions and pops a single confirmation prompt only when the call lands in the uncertain band.

No credentials configured? The deterministic layer still runs and an LLM classifier takes over as fallback; when there is no confirmation channel (sub-agents, `-p`) the call is denied. The session model is never involved — judging is offloaded to JEV, so safety checks don't spend your context tokens. `Shift+Tab` toggles between `Auto` and `Bypass`.

> For deep-dive architecture, fallback classifiers, and troubleshooting, see the [Auto Mode & Permissions Guide](docs/auto-mode-guide.md).

---

## Core Capabilities

| Capability | Description |
|------------|-------------|
| **Rust Native** | Fast startup, low memory, zero runtime overhead |
| **Context Optimized** | System prompt frozen + dynamic content isolated, no token waste |
| **Multi-LLM Support** | Anthropic / OpenAI-compatible APIs, DeepSeek, GLM — switch freely |
| **`.claude/` Ecosystem Compatible** | `.claude/` config, agents, skills, hooks, MCP, sub-agents all reusable |
| **Streaming Markdown** | Code blocks, tables, diffs rendered in real-time |
| **ACP Protocol** | Connect to Zed and other IDEs, or build your own "Cloud Code" platform |
| **Auto Compact** | Long sessions auto-compressed, stays fast and cheap |
| **Sub-Agent Concurrency** | Background sub-agents run in parallel with fork and background modes |
| **Git Worktrees** | `--worktree` starts the session in an isolated checkout, `EnterWorktree` / `ExitWorktree` let the agent enter and leave one, and subsequent shell and file calls use that directory immediately. `isolation: "worktree"` gives sub-agents their own checkout |
| **HITL Approval** | Sensitive operations intercepted by the JEV semantic gate — a dedicated LLM judge that only prompts when it isn't sure |
| **Dual-Engine File Search** | Grep/Glob prefer the external ripgrep binary, falling back to the built-in Rust engine |
| **Monitor / Sleep Tools** | `Monitor` waits on a condition in the background with an output file, `Sleep` waits without occupying a shell — a foreground bare `sleep N` is rejected with guidance |

### v0.6.x New Features

**No more raw `<system-reminder>` leaking into hooks and the UI (v0.6.285):** The prompt handed to hooks used to carry the raw `<system-reminder>` tags that `cc-tui` uses to append background-task notifications, so external components such as the clawd desktop pet displayed the XML verbatim. `cc-middlewares` now excises the whole block by range before invoking `UserPromptSubmit`, and the UI distinguishes two shapes by whether any user text precedes the opening tag — a reminder appended after user input is cut together with its body (the notification is already shown as a system note), while a summary wrapped entirely in tags keeps its body and only loses the markup. See [CHANGELOG](./CHANGELOG.md).

**Foreground bare `sleep` now points at Monitor / Sleep (v0.6.285):** A model writing `sleep 30` blocks the whole shell — it can't be interrupted and produces no output. A foreground `Bash` call starting with `sleep N` (N ≥ 2 seconds) is now rejected outright with a hint to use `Monitor` for condition waiting or `Sleep` for a plain wait (the latter occupies no shell process and is Ctrl+C interruptible); sub-2-second rate-limit uses and background execution still pass. See [CHANGELOG](./CHANGELOG.md).

**Approval dialogs with descriptions and full-file diffs (v0.6.206):** When a tool call carries a `description`, the approval dialog shows it on its own line under the title. `Write`/`Edit` approvals now preview the full before/after file diff (new files get a numbered, syntax-highlighted code preview instead), falling back to the fragment diff when the file can't be read, is over the limit, or the fragment can't be located on disk. The dialog layout and colors follow the reference implementation: full-width solid rule on top, dashed rules around the body, numbered options and a fixed shortcut hint. See [CHANGELOG](./CHANGELOG.md).

**Grep / Glob aligned with the latest reference spec (v0.6.202):** `Grep` descriptions now stress integration with the permission-review UI and clickable `file_path:line_number` links, document ripgrep escaping and multi-line patterns, and add a `context` alias (equivalent to `-C`); `Glob` returns cwd-relative paths newest-first, rejects literal `"undefined"` / `"null"`, reports `No files found` uniformly on no match, and uses the standard truncation message. Both the ripgrep engine and the pure-Rust engine relativize paths, and the system prompt now steers Grep/Glob first instead of bare `grep`/`rg`/`find` in a shell. See [CHANGELOG](./CHANGELOG.md).

**Project hooks and user/plugin agent definitions (v0.6.199):** Hooks from the project's `.claude/settings.json` are now actually loaded (previously only global hooks were read and project hooks silently never ran); trust them explicitly with `cc-code trust-project` (or `CC_CODE_TRUST_PROJECT_HOOKS=1`). Agent definitions are now also found at the user level (`~/.claude/agents/`) and from plugins, with lookup order project > user > plugin > built-in. See [CHANGELOG](./CHANGELOG.md).

**Scrolling and input responsiveness (v0.6.201):** Input processing continues while the background renderer prepares a layout. Stable scrolling reuses the prepared width, and input, streaming output and background updates share one redraw schedule. Fullscreen transitions, resizing and selection copying keep their frame order. See [CHANGELOG](./CHANGELOG.md).

**Read-only Bash in tool groups (v0.6.197):** File-inspection Bash (`ls`, `cat`, `grep`, `rg`, `find`, `head`, `awk`, …) now folds into the same read-only group as `Read` / `Grep` / `Glob`, with the collapsed summary reading `ran N shell commands` beside `read` / `searched`. Classification is purely lexical on the frontend — the model no longer passes a `file_inspect` argument (removed from the tool schema) — and it tolerates `2>/dev/null` / `2>&1` / `>&2` as well as separators and `>` inside quotes. Thinking rows collapsed into one-line summaries: `∴ Thinking for Ns, …` while running, `  Thought for Ns, …` once frozen, with the body behind `Ctrl+O`. Auto-compact no longer clears the message area, and the stuck detector no longer mistakes consecutive edits for a loop. See [CHANGELOG](./CHANGELOG.md).

**Collapsed file-inspection Bash (v0.6.195):** Bash calls that only read files can now fold into the read-only tool group. The model flags them with the optional `file_inspect` argument (a single command counts too), the collapsed summary reads `ran N shell commands` beside `read` / `searched`, failed commands keep their exit code and stderr in the collapsed view, and `Ctrl+O` expands every command and its output. Running, backgrounded and explicitly-timed-out commands never fold, so live output and `Ctrl+B` stay untouched. See [CHANGELOG](./CHANGELOG.md).

**Image attachment links (v0.6.192):** Each sent image gets a `  ⎿  [Image #N]` line below your message. With a saved path and OSC 8 enabled, the reference opens the local image in supported terminals (kept in its own soft color, no artificial underline, never recolored link-blue). `DISABLE_HYPERLINKS=1` or a missing path leaves plain text; save failures do not block sending. Images use the system temp directory, and links are not guaranteed after restoring a session. Phase 1 does not send local paths to the model. See [CHANGELOG](./CHANGELOG.md) for the full scope.

**Skill workflows (v0.6.191):** Matching tasks use the core `Skill` tool, while `/skill-name args` loads instructions directly. Skill cards show a compact loading result; `context: fork` waits for an isolated agent, and active skill instructions survive compaction. See [skill behavior](./spec/global/domains/skill-trigger.md).

**Interface language:** TUI and CLI help support English and Simplified Chinese. Use `/lang en` or `/lang zh-CN` to save your preference. Without a saved language, startup detects `LC_ALL`, `LANGUAGE`, `LC_MESSAGES` and `LANG`; unsupported locales fall back to English. See [CHANGELOG](./CHANGELOG.md) for unreleased changes.

**Typing UX aligned with the reference implementation (v0.6.166):** Suggestion overlays (slash commands / skills / @ files) are now interactive while the agent is running — arrows/Tab navigate, Enter completes only a selected candidate, Esc dismisses the overlay first and interrupts the agent on a second press. "Send now" (steer) with a foreground command running waits a 2s grace period, then moves it to the background automatically. The status-bar permission label now shows a `⏵⏵` prefix. See [CHANGELOG](./CHANGELOG.md).

**Sub-agent cancellation (v0.6.139):** Just tell the main agent to stop a sub-task — it calls `Agent(action="stop", task_id="bg-…")` to cancel by exact `task_id` (**no fuzzy matching**, so look-alike sibling tasks are never stopped by mistake). The receipt carries the task summary so the agent can confirm what it stopped; the timeline prints `• Agent "x" was stopped by main Agent`, and the drawer row turns into a **red filled `●`** with `stopped by main Agent` (keyboard stops show `stopped by user`). While waiting, the main viewport shows `✻ Waiting for N background agents to finish`.

**Sub-agent prompt cards (v0.6.139):** Press `Ctrl+O` in the main viewport to switch detailed mode; the launch summary of background sub-tasks then turns from the compact tree into classic tool cards — `● Agent(task preview)` + `  └ Backgrounded agent` + `  └ Prompt:` followed by the **full** instruction text (6-column hanging indent, wrapped). Press `Ctrl+O` again to collapse. See [CHANGELOG](./CHANGELOG.md) for unreleased changes.

| Feature | Version | Description |
|---------|---------|-------------|
| **Peri Sub-Agent Profiles Show as Their Own Task Cards in T3 Code** | v0.6.312 | T3 Code's generic ACP client can pass a Peri agent selection to a delegated thread through `model_config`, but that selection had nowhere to land, so a dedicated agent looked no different from a plain sub-agent. A new ACP session config option `cc_code_subagent_profile` carries it as `agent:<id>`; `profile_value` triple-checks the id (`is_safe_agent_id`, first path segment must be `Component::Normal`, no control characters) to block path traversal. Delegation requests now carry the chosen profile and stamp a `[cc-code subagent profile]` header into the task body, which the server cross-checks against the selected agent so the two can never drift apart. `cc-tui/src/acp_stdio.rs` manages the setting through the handshake and session options, scoping the choice to the target session. `cc-middlewares` shares agent-definition parsing and executor construction while keeping native permission decisions and lifecycle hooks intact. Context forks, explicit directory or model overrides, timeouts and per-agent worktrees keep running natively (#1136). |
| **T3 Code Sub-Agent Delegation with Result Callback** | v0.6.311 | T3 Code's generic ACP integration dropped Peri sub-agent task progress and could miss the conclusion after the parent turn ended. The ACP handshake and session lifecycle now wire up T3's session-level MCP, and regular sub-agents spawn expandable child tasks through `delegate_task`; `child_session.rs` and `event_sink.rs` send child-session text, tool attribution and terminal state according to client capabilities, covering success, failure and cancellation. `cc-middlewares` launches MCP with the original executable path and arguments, and for clients without child-session support returns the final result on the original tool call. T3 Code now shows native child tasks with their own tool activity and completion state and wakes the parent thread when they finish, while dedicated Peri roles and execution options still go through the original executor (#1135). |
| **stdio Sessions Share the cwd Handle and Report Failed Turns as Errors** | v0.6.310 | Connecting to T3 Code through the `acp` subcommand (stdio) had two protocol gaps. First, the session directory switched by `EnterWorktree` was never shared with `AgentPool`, so the next turn rebuilt the agent against the original `session/new` directory; `SessionInfo` now carries a `session_cwd` handle that each turn reads into the pool. Second, agent-internal failures (LLM or tool-chain errors) still returned `end_turn`, so the client could only show the turn as "done"; `turn_completion` now returns `TurnCompletion::Failed`, `PromptResult` carries the failure reason, and the prompt response answers with JSON-RPC `internal_error` (-32603). Stdio only — the embedded TUI path (`acp_server`) is unchanged, and cancellation and iteration limits still use their own `StopReason` (#1134). |
| **Background bash Shows a Readable Summary and Marks Itself as a Monitor** | v0.6.309 | `run_in_background` returns model-facing protocol text (`<background-task-started><task-id>..</task-id><command>..</command>..`) that ACP clients rendered verbatim, so users saw a wall of tags and the command was treated as finished rather than still running. T3's background panel is driven by flavor hooks that have no production implementation — a reserved interface agents cannot register against — but its kind decision reads an agent-controlled field: `case "command_execution": kind: item.monitor === true ? "monitor" : "command"`, where `monitor` comes from `rawInput.variant`. Background bash now injects `variant="monitor"`, and the startup XML becomes readable text (command / task id / output path) that **stays a string** — the task has only just started, so claiming an `exitCode` would be a lie. Foreground bash still becomes `{type:"bash", output, exitCode}`. The change lives only on the stdio outbound path (`normalize_tool_payload`); the TUI keeps `session_update_payload` unnormalized because it parses that XML itself to render the background task card, and `test_tui_path_keeps_raw_background_xml` locks that in (#1132). |
| **ACP Error Payloads Survive Approval Failures** | v0.6.308 | Clients put the real cause in the ACP error `data` field (T3 wraps handler throws as `internalError` with cause/detail in `data`), but `AcpError`'s `Display` emits only code and message, and the broker logged only `Display` — silently discarding the single most useful clue after "ACP request handler failed". `describe_acp_error` now joins code, message and truncated `data` into one line; transport error branches add `session_id` / `tool_call_id` / `tool_name` so a failure can be tied to the exact tool call; response-parse failures log the raw response; and rejection reasons reuse the same description so the model sees why, not just "failed". `truncate_for_log` now cuts on character boundaries — `&s[..n]` panics on CJK (#1131). |
| **Tool Calls Carry Their Program Name, Fixing Sub-Agent Detection in T3** | v0.6.307 | T3 decides whether a tool is a sub-agent from `tool.data.name` (`extractClaudeSubagentUpdate` returns early unless it is `"Agent"` or `"Task"`), not from the title — and `name` is an UNSTABLE optional ACP field absent from `agent-client-protocol-schema` 0.12, so it never serialized (a real capture showed only kind/rawInput/sessionUpdate/status/title/toolCallId). `extractSubagentUpdate` therefore always returned `undefined`, the Agent tool degraded to an ordinary card, and the `subagent_update` notifications added in v0.6.306 had nothing to attach to. `session_update_payload` now emits `name` (taken from the title, never overwriting an existing one) for `tool_call` / `tool_call_update`, and `Agent`/`Task` drop `kind: Execute` back to the default so clients that ignore `name` do not render them as empty command cards; approval decisions are unaffected. The same pass fixed the outbound shape of Grep (context lines `path:12-: text` made `parseGrepOutput` bail, so results degraded to plain text — separators are now stripped to `path:12: text`), Bash (`rawOutput` becomes `{type:"bash", output, exitCode}` with the code parsed from the `[Exit code: N]` convention, so failed commands get an exit badge) and WebSearch (`kind` changed from `fetch` to `search` with `rawInput.variant="web_search"`, since the `fetch` branch treats the query as a result URL and draws a bogus link). Glob was briefly switched to `Other` but reverted because it collided with the `Glob => Search` contract locked since #333. Shape normalization moved to `client_session_update_payload`, called only by `StdioEventSink`, so the TUI still receives Bash `rawOutput` as a string (#1130). |
| **Sub-Agents Exposed as Standard ACP Child Sessions** | v0.6.306 | T3 and Zed only create a separate, expandable session for a sub-agent after receiving a `subagent_update` notification carrying a `childSessionId`, but sub-agent content traveled only over the private `peri/*` channel, leaving standard clients with nothing to attribute it to. A new `ChildSessionRegistry` maps `instance_id` to a stable child session id derived from the parent (`<parent>-sub-<instance>`), releases it on terminal state and collapses duplicate announcements into one; lifecycle `started`/`stopped` translate into `subagent_update` notifications (running/completed/failed) that clients decode through their unknown-`sessionUpdate` fallback, so no capability negotiation is needed. Both `TransportEventSink` (TUI) and `StdioEventSink` (cc-code acp / T3) emit sub-agent `agent_message_chunk`s live under the child `sessionId`, which made `StdioEventSink`'s `ChildStreamBuffer` obsolete — it existed only because clients could not attribute the source. The `_peri.sourceAgentId` metadata stays, so local TUI routing is unchanged. `infer_tool_kind` also maps `Agent`/`Task` to `Execute`, since a sub-agent runs tasks and may edit files and a missing kind fell back to `other`, leaving approval policy unable to tell read-only from execution (#1129). |
| **ACP Tool Results Use Standard Diff Content** | v0.6.304 | Opening a file-change diff in T3 Code over ACP showed only "Unsupported diff format. Showing raw patch." plus an `Added 1 line to ...` summary. Clients render code diffs from two standard ACP fields that were never sent: `ToolCall.locations` (how a call is attributed to a file) and `ToolCallUpdate.content: [{type:"diff", path, oldText, newText}]` (the change itself). Without them the client can only try to parse a patch out of the `rawOutput` summary and falls back to raw text when that fails. `cc-acp/src/event/mapper.rs` now sends `locations` for `Write/Edit/MultiEdit` on `ToolStart` and records the pre-execution snapshot and input by `toolCallId` (the event pump is sequential, so Start always precedes End); `ToolEnd` assembles `ToolContent::Diff` from it — `oldText` only from the snapshot (never guessed), `newText` from the input `content` then the file on disk, and nothing is sent when old and new are equal so no empty patch appears. The existing `_meta.peri.fileSnapshot` is unchanged, so the TUI behaves as before. Permission requests now carry `toolCall.kind` and `locations` too, and elicitation question ids are trimmed, made unique, and mapped back on answers (#1126). |
| **Sub-Agent Streams Aggregate on the stdio Path** | v0.6.303 | Over an ACP stdio client, sub-agent streaming text interleaved with the main agent's message — one sentence split across fragments, out of order — and a sub-agent still writing after its turn ended made the client start repeated continuation turns, so the timeline read as disconnected chunks. `StdioEventSink` forwarded every sub-agent `agent_message_chunk` verbatim and carried provenance only in the private `_peri.sourceAgentId` field: the TUI routes on it into a child viewport, stdio clients ignore it, so all streams merged into one. A new `ChildStreamBuffer` now aggregates each sub-agent's `AgentMessageChunk` text by `sourceAgentId`; `push_event` stops forwarding anything carrying `source_agent_id` (sub-agent thinking and tool calls are dropped as well), the buffer is flushed as a single message when that sub-agent reports `stopped`, and `push_done` drains leftovers from cancelled runs. Stdio only — the TUI keeps `TransportEventSink` unchanged. Sub-agent progress is no longer live; it arrives as one message when the sub-agent finishes (#1123, #1124). |
| **Fix Windows ACP session startup hangs** | v0.6.302 | Git Bash and Python version probes use null stdin instead of inheriting the ACP input pipe with a pending read. A two-second probe timeout terminates and reaps the process tree instead of leaving `session/new` waiting indefinitely. |
| **`tools` Allowlist Supports Prefix Wildcards** | v0.6.301 | An `agent.md` `tools` list only understood the whole-table `*` and exact names, so `mcp__nt-query-mcp__*` was compared literally against `mcp__nt-query-mcp__nt-order-query` and never matched; every MCP tool of that server was dropped by `filter_tools`. The sub-agent then had no MCP tools at all and fell back to hand-rolling `initialize` / `tools/list` / `tools/call` over `Bash` + `curl` — the allowlist is supposed to be the least-privilege boundary, yet it neither worked nor was noticed. The same "empty / lone `*` / exact match" rule was duplicated in three places (`filter_tools` in `subagent/fork.rs`, `tool_is_visible` in `subagent/tool/mod.rs`, `resolve_call` in `subagent/tool/permission.rs`); fixing only one produces "filter lets it through, permission rejects it". `pattern_matches` / `allowed_matches` / `disallowed_matches` are now shared, accepting a trailing `*` prefix wildcard: the wildcard is compared as a prefix after stripping `*`, so `mcp__srv__*` does not match the bare name `mcp__srv`; `disallowedTools` keeps its precedence and can still disable a wildcard-admitted tool by exact name; exact names, whole-table `*` and case-insensitivity are unchanged. An adjacent defect was fixed alongside: `filter_tools` excluded recursion with the raw `name == "Agent"` while `tool_is_visible` compared canonical names case-insensitively, and a lowercase `agent` really did slip through (`FILTERED: ["Read", "agent"]`), letting a sub-agent obtain the Agent tool and keep spawning; both now use `eq_ignore_ascii_case` (#1117, #1118). |
| **OpenCode Go Gateway Session Header and Auth** | v0.6.300 | Pointing a provider's base URL at the OpenCode Go (`opencode.ai`) inference endpoint used to be rejected with 400 `Request is missing x-opencode-session and cannot be routed efficiently` — the gateway routes and aggregates prompt cache per session, so without a stable session header the endpoint was unusable, and the Anthropic endpoint additionally requires Bearer auth. `apply_opencode_session_header()` (`cc-agent/src/llm/mod.rs`) injects `x-opencode-session` from the ACP session ID (stable across turns); the header is deliberately not filtered by host, since a base URL may reach OpenCode through a self-hosted relay and unrecognized providers simply ignore the extra header, mirroring the existing unfiltered `x-session-id` passthrough. `is_opencode_endpoint()` (`url_util.rs`) matches `opencode.ai` / `*.opencode.ai` by host (with an `opencode.ai.evil.com` forgery test case); the Anthropic endpoint switches to `bearer_auth` while keeping `x-api-key`, and both OpenAI non-streaming and streaming paths inject the header. `build_reqwest_client()` also declares `User-Agent: cc-code/<version>` so the gateway no longer classifies the traffic as a generic SDK (#1110, #1111, contributed by ywsy). |
| **Screen Selection Follows the Message Area When a Dialog Opens** | v0.6.298 | After dragging over some text without moving the mouse, an agent-opened ask/approval dialog grows the bottom panels and pushes the message area up by a few rows. `ScreenSelection` stores absolute screen coordinates and only recomputed on mouse events, so the highlight stayed on the stale rows — painting over the dialog, and copying whatever text sat at the old rows (i.e. the content underneath the popup). A new `ScreenSelection::shift_rows(rows, remap)` runs right after `Layout::split` in `cc-tui/src/ui/main_ui/mod.rs`, before anything is drawn: both endpoints of the selection are moved by the delta of the message area's `y`, and when `remap` returns `None` (row occluded or clipped) the whole selection is dropped via `clear`, since keeping half a highlight would make the copied text disagree with what is shown. The in-list `TextSelection` re-derives rows from content anchors (`anchor_start`/`anchor_end`) every frame and is unaffected (#1108). |
| **Residual Result Bodies Use `text_soft`, and the Background-Sleep Rejection Message Was Rewritten** | v0.6.297, v0.6.298 | Continuing the one-screen-two-greys fix, the `(No output)` fallback in `render_group_bash_body`, the `(No output)` / `Done` states of `ToolBlock`, and the generic result bodies (Search matches etc.) in detailed `ToolCallGroup` mode were still `inactive`; they now use `text_soft`. The `⎿` elbow keeps its original colour and predicate (still `error`/`inactive` by `entry.is_error`) — only the body changed. `blocked_sleep_message` in `cc-tools/src/bash/mod.rs` now states the full reason, makes clear this is a `return Err` rejection rather than a warning, and no longer points at until-loop / `run_in_background` / "chain shorter sleeps", which are either blocked elsewhere or not the hint's call; the text is model-facing and stays English (cc-tools is a leaf crate without `cc-tui-core::i18n`) (#1105, #1107). |
| **Tool Summary Rows Share the Body's Grey** | v0.6.297 | The Read tool's collapsed summary `⎿ Read 32 lines` and the Glob summary took `inactive` (`#999999` in the default theme) while the adjacent Bash output body took `text_soft` (`#D0D0D0`), putting two different greys on one screen and reading as inconsistent rendering. Three summary sites in `cc-tui/src/ui/message_render/mod.rs` now use `text_soft`: the collapsed Read summary in `AssistantBubble`, the in-group Read summary, and the Glob summary plus its content lines in `ToolCallGroup`. The `⎿` elbow prefix stays `inactive`, so the "dim prefix, bright content" hierarchy is preserved; expanded bodies, Bash output colors and the theme palettes are untouched, and every other `inactive` consumer (status bar, placeholders, separators, collapse hints) is unaffected (#1105). |
| **Thinking Summary Titles Match the Status Bar's MUTED** | v0.6.295 | The message-stream summary row `Thought for 15s, read 2 files, ran 4 shell commands (ctrl+o to expand)` was colored by `theme::thinking_body()` (`inactive` blended 0.7 toward `subtle`, giving `#666666` in the default theme), while the status bar's hint row of the same semantic level used `MUTED` (`#999999`); one step of brightness apart, the title read heavier than the status bar beneath it. Both summary rows — the `AssistantBubble` `Reasoning` branch and the `ToolCallGroup` `thinking` branch — now take `theme::cur().inactive` instead: exactly `#999999` in the default theme, matching `MUTED`, and each of the other themes following its own palette. Thinking bodies are untouched and keep the darker `theme::thinking_body()`, so the title still sits one step above the content it heads, and `dim_markdown_lines` / `push_thinking_body` keep their existing colors (#1101, #1102). |
| **Long-Log Scrolling Stops Building Whole-Message Render Products** | v0.6.294 | Virtual rendering coupled measurement with publication: scrolling into the middle of a long message first built a render product for the entire message — lines, wrap map, links — only to throw it away, then copied the whole thing again when publishing the viewport; fast paging across several messages also accumulated loaded segments until the publish stage began evicting, lifting the process working set. Measurement and publication are now separate: `render_layout` gains `measure_viewport`, which resolves relative scroll positioning and heights without copying render lines, and `render` publishes only the viewport range — each segment contributes its visible lines plus one screen of measured buffer on each side, so a 40-row viewport scrolled into a 10,001-line log publishes 120 lines, row-for-row equivalent to the full render (the layout test compares against the same region of a reference render), with scroll anchors and link hits still exact. Segment residency moved to the `lru` crate's `LruCache` (a workspace dependency), evicting by bytes on every segment load, so ordinary segments share a 16 MiB estimated budget while a single oversized segment may hold the cache alone; the previous `evict` only ran at the end of publishing and picked victims by a `used_at` timestamp. `/gc` now counts virtual resident segments in the render-memory total, while the published window is still estimated separately to avoid double counting. `RenderWorker` caches `has_live_sources` instead of rescanning every source message each round to spot running tools (#1098, #1099). |
> Older release notes are listed in the [CHANGELOG](./CHANGELOG.md).

---

## Install

Binaries available for macOS (x86_64 / Apple Silicon), Linux (x86_64 / aarch64), and Windows (x86_64).

### npm (Recommended)

```bash
npm install -g @cc-claw/code
```

No install script runs: the binary ships as a platform-specific optional
dependency (`@cc-claw/code-<platform>-<arch>`), and npm picks the one that
matches your OS and architecture. That means plain installs, `--ignore-scripts`,
pnpm and bun all work, and nothing is fetched from GitHub at install time.

> [!NOTE]
> Installing with `--omit=optional` / `--no-optional` leaves the package without
> its binary; `cc-code` then exits with a message explaining how to reinstall.

Windows on ARM has no native build yet — install the x64 build explicitly with
`npm install -g --arch=x64 @cc-claw/code`.

### Upgrade

```bash
npm update -g @cc-claw/code
```

### macOS / Linux (Script)

```bash
curl -fsSL https://raw.githubusercontent.com/cc-claws/cc-code/main/scripts/install.sh | bash
```

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/cc-claws/cc-code/main/scripts/install.ps1 | iex
```

---

## How We Built cc-code with Nobody Coding

**Nobody Coding** means exactly what it sounds like. No human wrote a single line of cc-code — not the architecture, not the TUI, not the harness tuning that makes open-source models reliable in an Agent loop. Humans decide *what*. AI figures out *how*. You're not pair programming — you're product managing an engineer that never sleeps. 99% of cc-code was built this way.

> Recent commits are almost entirely DeepSeek, Mimo, and GLM. Claude was just there in the beginning.

### Typical Workflow

| When you... | Pipeline kicks off |
|---|---|

---

## Repository Structure

```text
cc-code/
├── cc-agent/                # Core: Agent loop, tool system, persistence, telemetry
│   └── README.md              # Agent framework guide
├── cc-tools/                # Leaf tool crate: stateless core tools and cross-platform process wrapper
│   └── README.md              # Tool catalog and contracts
├── cc-terminal/             # Cross-platform terminal layer: backend, viewport, clipboard, ConPTY
│   └── README.md              # Terminal backend and capabilities
├── cc-middlewares/           # Middleware: HITL, SubAgent, Skills, MCP, Hooks (file/terminal tools live in cc-tools / cc-terminal)
│   ├── README.md              # Middleware overview
│   └── CLAUDE.md              # Development guide and traps
├── cc-tui-core/             # Session core & display model: i18n, theme, markdown, MessageViewModel
│   └── README.md              # Display model and core state
├── cc-tui/                  # TUI application (Ratatui)
│   ├── README.md              # TUI usage guide
│   └── CLAUDE.md              # Development guide and traps
├── cc-acp/                  # ACP service layer: bridges TUI/IDE with Agent
│   └── README.md              # ACP architecture and data flow
├── cc-widgets/              # Widget component library
│   └── README.md              # Component list and examples
├── cc-compress/            # Leaf crate: CLI output compression filters (ANSI, token guard, dedup)
│   └── README.md              # Compression filters and contracts
├── cc-lsp/                  # LSP client library
│   └── README.md              # LSP operations and config
├── langfuse-client/           # Langfuse telemetry client
│   └── README.md              # Telemetry config and usage
├── npm/                       # npm package: platform optional dependencies + bin launcher
│   └── README.md              # npm package docs
├── scripts/
│   ├── install.sh             # macOS / Linux installer
│   └── install.ps1            # Windows installer
├── spec/                      # Design docs and specs
│   ├── global/                # Global architecture docs
│   ├── issues/                # Issue analysis docs
│   └── archive/               # Archived feature specs
├── docs/                      # Long-form docs (prd, adr, designs, acp)
├── human/                     # Manual walkthrough checklists
├── CLAUDE.md                  # Project development guide
├── CHANGELOG.md               # Version changelog
├── CONTRIBUTING.md            # Contribution guide
├── DEVLOG.md                  # Development log (milestones)
├── README.md
├── README_ZH.md
├── TUI-STYLE.md               # TUI command / shortcut / interaction reference
└── LICENSE                    # Apache 2.0
```

---

## Acknowledgments

| Project | Description |
|---------|-------------|
| [Peri (KonghaYao)](https://github.com/KonghaYao/peri) | This project is forked from Peri, distributed under Apache 2.0. Credit to the original author. |
| [Superpowers](https://github.com/obra/superpowers) & [Matt Pocock's Skills](https://github.com/mattpocock/skills) | Skill suites driving cc-code's AI engineering workflow |
| [ACP](https://agentclientprotocol.com/) | Open protocol for agent-IDE communication |
| [rmcp](https://github.com/anthropics/rmcp) | Rust MCP client library |
| [Ratatui](https://ratatui.rs) & [Tokio](https://tokio.rs) | TUI framework and async runtime |
| [Langfuse](https://langfuse.com) | LLM observability |
| [Zed](https://zed.dev) | First ACP-compatible IDE, proved the protocol works |

---

## Star History

[![Star History Chart](https://api.star-history.com/svg?repos=cc-claws/cc-code&type=Date)](https://www.star-history.com/#cc-claws/cc-code&Date)

---

## License

[Apache License 2.0](LICENSE) — free to use, modify, and distribute, including commercial use.
