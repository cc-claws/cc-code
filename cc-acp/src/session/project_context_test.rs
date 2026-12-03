use super::*;
use cc_middlewares::hooks::types::{HookEvent, HookType};

fn make_hook(plugin_id: &str, root: &Path) -> RegisteredHook {
    RegisteredHook {
        hook: serde_json::from_value::<HookType>(serde_json::json!({
            "type": "command", "command": "echo test"
        }))
        .unwrap(),
        event: HookEvent::PreToolUse,
        matcher: None,
        plugin_name: plugin_id.to_string(),
        plugin_id: plugin_id.to_string(),
        plugin_root: root.to_path_buf(),
        plugin_data_dir: root.to_path_buf(),
        plugin_options: HashMap::new(),
    }
}

#[test]
fn test_project_hooks_drop_previous_project_and_keep_plugin_global_order() {
    let target = tempfile::tempdir().unwrap();
    let previous = tempfile::tempdir().unwrap();
    let groups = vec![
        vec![make_hook("plugin:test", previous.path())],
        vec![make_hook("settings.global", previous.path())],
        vec![make_hook("settings.local", previous.path())],
    ];
    let groups = project_hook_groups(groups, target.path().to_str().unwrap());
    let ids: Vec<_> = groups
        .iter()
        .flatten()
        .map(|hook| hook.plugin_id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec!["plugin:test", "settings.global"],
        "旧项目 hooks 必须移除，插件及全局顺序保持不变"
    );
}

#[test]
fn test_project_root_finds_nearest_git_directory() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(repo.path().join(".git")).unwrap();
    let nested = repo.path().join("crates").join("inner");
    std::fs::create_dir_all(&nested).unwrap();
    assert_eq!(
        project_root(nested.to_str().unwrap()),
        repo.path().to_path_buf(),
        "从子目录向上应定位到含 .git 的仓库根"
    );
}

#[test]
fn test_project_root_accepts_git_file_for_worktree() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join(".git"), "gitdir: /elsewhere\n").unwrap();
    assert_eq!(
        project_root(repo.path().to_str().unwrap()),
        repo.path().to_path_buf(),
        "worktree/submodule 的 .git 是文件，同样算项目根"
    );
}

#[test]
fn test_project_root_falls_back_to_cwd_without_git() {
    let plain = tempfile::tempdir().unwrap();
    let dir = plain.path().to_path_buf();
    assert_eq!(
        project_root(dir.to_str().unwrap()),
        dir,
        "找不到 .git 时退回原目录，不应向上走到盘符根"
    );
}

#[test]
fn test_project_root_prefers_nearest_git_over_ancestor() {
    let outer = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(outer.path().join(".git")).unwrap();
    let inner = outer.path().join("nested");
    std::fs::create_dir_all(inner.join(".git")).unwrap();
    assert_eq!(
        project_root(inner.to_str().unwrap()),
        inner,
        "嵌套仓库应取最近的一层，而非最外层"
    );
}
