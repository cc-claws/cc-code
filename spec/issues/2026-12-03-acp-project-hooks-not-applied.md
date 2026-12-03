# ACP 会话中项目级 `.claude/settings.json` 的 hooks 未生效

**状态**：Open
**优先级**：中
**类型**：Bug
**创建日期**：2026-12-03

## 问题描述

通过 T3 Code（ACP stdio）使用 Peri 时，仓库内 `.claude/settings.json` 配置的 hooks 没有按预期生效。

最直观的一次观察：为 `git commit` 配置的 `PostToolUse` hook（`post-commit-check.sh`，负责自动补 `Co-Authored-By`）在 ACP 会话中执行提交后没有触发，提交信息缺少该行。同一个脚本在手动执行与 TUI 交互中行为正常。

与此同时，`PreToolUse` 的拦截类 hook（`guard.sh`）在部分会话中确实生效。两者行为不一致，说明不是单一脚本的问题。

## 症状详情

### 现象 1：日志中只有全局 settings 的加载记录

`~/.cc-code/logs/cc-acp.log` 中所有 hook 加载记录只有一条路径：

```
3 Loaded 19 hooks from ~/.claude/settings.json (17 events)
```

项目级 `<repo>/.claude/settings.json` 的加载记录（`load_hooks_from_project_file` 成功时会打 `INFO "Loaded N hooks from <path>"`）从未出现。

### 现象 2：同一份 `.claude/settings.json` 在不同仓库会话中表现不同

日志中 ACP 会话启动时记录的 `cwd` 分布（来自 `ACP stdio mode starting`）：

| 出现次数 | cwd |
|---|---|
| 128 | `\\?\C:\Users\adim` |
| 26 | `\\?\D:\code\nt_order` |
| 25 | `\\?\D:\code\peri` |
| 11 | `\\?\C:\Users\adim\AppData\Local\Temp\acp-test\proj` |
| 6 | `\\?\C:\Users\adim\AppData\Local\Temp\acp-test\proj2` |
| 3 | `\\?\D:\code\product-php` |

占多数的会话 `cwd` 是用户主目录，而非代码仓库目录。

### 现象 3：hook 子进程的当前目录与会话目录一致

日志中出现过 hook 执行失败的记录，提示工作目录无效：

```
WARN cc_middlewares::hooks::executor: Command hook execution failed: 目录名称无效。 (os error 267)
```

另有 hook 因项目未被信任而被跳过（涉及临时目录下的测试工程）：

```
WARN cc_middlewares::hooks::loader: Skipping hooks from untrusted project at proj.
```

## 复现条件

- **复现频率**：多数会话必现；cwd 恰为仓库目录时会话中部分 hook 可正常工作
- **触发步骤**：
  1. 在仓库内配置 `.claude/settings.json`，包含 `PostToolUse` hook
  2. 通过 T3 Code（ACP stdio）打开会话
  3. 让 agent 执行一次 `git commit`
  4. 检查提交信息——hook 预期的自动改动未出现
- **环境**：Windows 11、T3 Code（ACP stdio 接入）、Peri 0.6.312

## 涉及文件

- `cc-tui/src/acp_stdio.rs:605` —— ACP stdio 启动时调用 `load_settings_project_hooks(&cwd)`，`cwd` 取自 `run_acp_stdio` 的入参
- `cc-middlewares/src/hooks/loader.rs:504` —— `load_settings_project_hooks`，按传入的 `cwd` 读取 `<cwd>/.claude/settings.json`，并受项目信任清单约束
- `cc-middlewares/src/hooks/executor.rs:125` —— hook 子进程以 `input.cwd` 作为 `current_dir` 启动
- `cc-acp/src/session/project_context.rs:49` —— `project_hook_groups`，处理 plugin/global hook 快照并与当前 cwd 的项目 hook 合并
- `.claude/settings.json`（本仓库）—— 受影响的配置来源

## 期望行为

无论 ACP 会话的启动目录是什么，只要会话实际工作在某个 git 仓库内，该仓库根目录的 `.claude/settings.json` 中配置的 hooks 都应生效，且 hook 子进程的工作目录应能定位到该仓库。

## 补充观察

ACP 客户端启动 Peri 时传入的 `cwd` 由客户端自身决定（取自其 host 配置），不由 agent 侧推导。因此 agent 侧无法假定该值一定是仓库根目录。

## 状态变更记录

| 日期 | 从 | 到 | 操作人 | 说明 |
|------|-----|-----|--------|------|
| 2026-12-03 | — | Open | agent | 创建 |

## 修复记录

（由 fix-issue 或 issue-verify skill 追加，创建时留空）
