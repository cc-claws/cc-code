    #[tokio::test]
    async fn test_edit_file_single_replace() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "hello foo world").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(
                serde_json::json!({"file_path": "f.txt", "old_string": "foo", "new_string": "bar"}),
            )
            .await
            .unwrap();
        // "foo" → "bar": same line count, one occurrence
        assert!(
            result.contains("Replaced text"),
            "unexpected: {result}"
        );
        let content = std::fs::read_to_string(dir.path().join("f.txt")).unwrap();
        assert_eq!(content, "hello bar world");
    }

    #[tokio::test]
    async fn test_edit_file_old_string_not_found() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "hello world").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(serde_json::json!({"file_path": "f.txt", "old_string": "missing", "new_string": "x"}))
            .await;
        let err = result.unwrap_err();
        assert!(
            err.to_string().contains("not found"),
            "should report not found: {err}"
        );
    }

    #[tokio::test]
    async fn test_edit_file_replace_all() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "x x x").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        tool.invoke(serde_json::json!({
            "file_path": "f.txt",
            "old_string": "x",
            "new_string": "y",
            "replace_all": true
        }))
        .await
        .unwrap();
        let content = std::fs::read_to_string(dir.path().join("f.txt")).unwrap();
        assert_eq!(content, "y y y");
    }

    #[tokio::test]
    async fn test_edit_file_ambiguous() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "foo and foo").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(
                serde_json::json!({"file_path": "f.txt", "old_string": "foo", "new_string": "bar"}),
            )
            .await;
        let err = result.unwrap_err();
        assert!(
            err.to_string().contains("not unique"),
            "should report ambiguity: {err}"
        );
    }

    #[tokio::test]
    async fn test_edit_file_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(
                serde_json::json!({"file_path": "ghost.txt", "old_string": "x", "new_string": "y"}),
            )
            .await;
        let err = result.unwrap_err();
        assert!(
            err.to_string().contains("File not found"),
            "should report file not found: {err}"
        );
    }

    #[tokio::test]
    async fn test_edit_file_empty_old_string_rejected() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "hello world").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(serde_json::json!({"file_path": "f.txt", "old_string": "", "new_string": "x", "replace_all": true}))
            .await;
        let err = result.unwrap_err();
        assert!(
            err.to_string().contains("cannot be empty"),
            "empty old_string should be rejected: {err}"
        );
        // 文件内容不应被修改
        let content = std::fs::read_to_string(dir.path().join("f.txt")).unwrap();
        assert_eq!(content, "hello world", "file should not be modified");
    }

    #[test]
    fn test_description_extended() {
        let tool = EditFileTool::new("/tmp");
        let desc = tool.description();
        assert!(desc.contains("Usage:"), "description 应包含 Usage 段落");
        assert!(desc.contains("old_string"), "description 应提及 old_string");
        assert!(
            desc.contains("replace_all"),
            "description 应提及 replace_all"
        );
        assert!(desc.len() > 200, "description 应为扩展后的多段落文本");
    }

    #[test]
    #[allow(non_snake_case)]
    fn test_tool_name_is_Edit() {
        let tool = EditFileTool::new("/tmp");
        assert_eq!(tool.name(), "Edit");
    }

    #[tokio::test]
    async fn test_edit_not_found_with_fuzzy_prefix_match() {
        let dir = tempfile::tempdir().unwrap();
        // old_string 有 7 行，前 5 行与文件完全一致，第 6 行不同
        // 策略 1（前缀匹配）取前 5 行做 find → 命中
        let file_content = "a\nb\nc\nd\ne\nf\ng\n";
        std::fs::write(dir.path().join("f.txt"), file_content).unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "old_string": "a\nb\nc\nd\ne\nDIFFERENT\nextra\n",
                "new_string": "x"
            }))
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("match lines 1-5 of the file"),
            "应报告前缀匹配位置: {msg}"
        );
        assert!(msg.contains("Re-read the file"), "应建议重新 Read: {msg}");
    }

    #[tokio::test]
    async fn test_edit_not_found_with_line_diff_hint() {
        let dir = tempfile::tempdir().unwrap();
        // 前 5 行完全不匹配，但中间有近似区域
        std::fs::write(
            dir.path().join("f.txt"),
            "aaa\nbbb\nccc\nddd\neee\nline1\nline2_CHANGED\nline3\nfff\nggg\n",
        )
        .unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "old_string": "line1\nline2\nline3\n",
                "new_string": "x"
            }))
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("Re-read the file") || msg.contains("Closest match"),
            "应提供匹配提示: {msg}"
        );
    }

    #[tokio::test]
    async fn test_edit_not_found_long_old_string_skip_fuzzy() {
        let dir = tempfile::tempdir().unwrap();
        let long_line = "x".repeat(1000);
        let content = format!("{long_line}\n");
        std::fs::write(dir.path().join("f.txt"), &content).unwrap();
        // old_string > 5000 字符
        let giant_old = "y".repeat(6000);
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "old_string": giant_old,
                "new_string": "x"
            }))
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("Re-read the file"),
            "超长 old_string 应只给建议: {msg}"
        );
        assert!(
            !msg.contains("match lines"),
            "超长 old_string 不应做模糊匹配: {msg}"
        );
    }

    #[tokio::test]
    async fn test_edit_not_unique_shows_line_ranges() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "aaa\nfoo\nbbb\nfoo\nccc\n").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "old_string": "foo",
                "new_string": "bar"
            }))
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("line 2"), "应报告第一个匹配行号: {msg}");
        assert!(msg.contains("line 4"), "应报告第二个匹配行号: {msg}");
        assert!(msg.contains("Matches at"), "应包含匹配位置标签: {msg}");
    }

    #[tokio::test]
    async fn test_edit_not_unique_many_occurrences_truncated() {
        let dir = tempfile::tempdir().unwrap();
        // 15 次 "x\n"
        let content = "x\n".repeat(15);
        std::fs::write(dir.path().join("f.txt"), &content).unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "old_string": "x",
                "new_string": "y"
            }))
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("15 occurrences"), "应报告总匹配数: {msg}");
        // 最多报告 10 个位置
        let location_count = msg.matches("第").count();
        assert!(
            location_count <= 10,
            "超过 10 个匹配时应截断位置列表，实际 {location_count} 个: {msg}"
        );
    }

    #[tokio::test]
    async fn test_edit_crlf_file_with_lf_old_string() {
        // 模拟 LLM 从 Read 工具提取的 LF 格式 old_string 编辑 CRLF 文件
        let dir = tempfile::tempdir().unwrap();
        let crlf_content = "line1\r\nline2\r\nline3\r\n";
        std::fs::write(dir.path().join("f.txt"), crlf_content).unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "old_string": "line2",
                "new_string": "replaced"
            }))
            .await
            .unwrap();
        assert!(result.contains("Replaced text"), "应成功替换: {result}");
        let content = std::fs::read_to_string(dir.path().join("f.txt")).unwrap();
        assert_eq!(content, "line1\r\nreplaced\r\nline3\r\n", "写回应保持 CRLF");
    }

    #[tokio::test]
    async fn test_edit_crlf_file_multiline_replace() {
        // 多行 CRLF 替换
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "a\r\nb\r\nc\r\n").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "old_string": "a\nb",
                "new_string": "x\ny"
            }))
            .await
            .unwrap();
        assert!(result.contains("Replaced text"), "多行替换应成功: {result}");
        let content = std::fs::read_to_string(dir.path().join("f.txt")).unwrap();
        assert_eq!(content, "x\r\ny\r\nc\r\n", "多行替换后应保持 CRLF");
    }

    #[tokio::test]
    async fn test_edit_crlf_file_replace_all() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "foo\r\nbar\r\nfoo\r\n").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        tool.invoke(serde_json::json!({
            "file_path": "f.txt",
            "old_string": "foo",
            "new_string": "baz",
            "replace_all": true
        }))
        .await
        .unwrap();
        let content = std::fs::read_to_string(dir.path().join("f.txt")).unwrap();
        assert_eq!(content, "baz\r\nbar\r\nbaz\r\n", "replace_all 后应保持 CRLF");
    }

    #[tokio::test]
    async fn test_edit_tab_indented_file_with_space_old_string_single() {
        // 文件用 tab 缩进，LLM 给的 old_string 用 4 空格（精确匹配失败）。
        // tab fallback 应转换并命中唯一一处，写回时保持 tab 风格。
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.py"), "\tdef foo():\n\tpass\n").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        tool.invoke(serde_json::json!({
            "file_path": "f.py",
            "old_string": "    def foo():\n    pass\n",
            "new_string": "    def foo():\n    return 1\n"
        }))
        .await
        .expect("tab fallback 命中时应成功");
        let content = std::fs::read_to_string(dir.path().join("f.py")).unwrap();
        assert_eq!(content, "\tdef foo():\n\treturn 1\n", "写回应保持 tab 缩进");
    }

    #[tokio::test]
    async fn test_edit_tab_indented_file_with_space_old_string_replace_all() {
        // replace_all 路径也应支持 tab fallback
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.py"), "\tprint('a')\n\tprint('a')\n").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        tool.invoke(serde_json::json!({
            "file_path": "f.py",
            "old_string": "    print('a')",
            "new_string": "    print('b')",
            "replace_all": true
        }))
        .await
        .expect("replace_all + tab fallback 应成功");
        let content = std::fs::read_to_string(dir.path().join("f.py")).unwrap();
        assert_eq!(content, "\tprint('b')\n\tprint('b')\n", "两处都应替换且保持 tab");
    }

    #[tokio::test]
    async fn test_edit_tab_fallback_skipped_when_no_tab_in_file() {
        // 文件不含 tab 时不应启用 fallback，按原 not found 报错
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.py"), "    def foo():\n        pass\n").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.py",
                "old_string": "        return 1\n",
                "new_string": "x"
            }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not found"), "应报 not found: {err}");
    }

    #[tokio::test]
    async fn test_edit_tab_fallback_skipped_when_ambiguous() {
        // 转换后多次匹配应按 not unique 路径报错，不静默替换
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.py"), "\tfoo\n\tfoo\n").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.py",
                "old_string": "    foo",
                "new_string": "    bar"
            }))
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("not unique"), "应报 not unique: {msg}");
    }

    #[test]
    fn test_convert_leading_spaces_to_tabs_basic() {
        assert_eq!(convert_leading_spaces_to_tabs("    a"), "\ta");
        assert_eq!(convert_leading_spaces_to_tabs("        b"), "\t\tb");
        // 余数空格保留
        assert_eq!(convert_leading_spaces_to_tabs("     c"), "\t c");
        // 行中空格不动
        assert_eq!(convert_leading_spaces_to_tabs("    a b    c"), "\ta b    c");
        // 多行
        assert_eq!(
            convert_leading_spaces_to_tabs("    x\n        y"),
            "\tx\n\t\ty"
        );
    }

    fn make_batch_tool(cwd: &str) -> EditFileTool {
        EditFileTool::new(cwd).with_form(MutationForm::BatchReplace)
    }

    #[tokio::test]
    async fn test_edit_multi_overlapping_match_rejected() {
        // "aaa" 中 "aa" 有 2 个重叠起点（0、1），match_indices 只会看到 1 个。
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "aaa").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "edits": [{"old_string": "aa", "new_string": "b"}]
            }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not unique"), "unexpected: {err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "aaa");
    }

    #[tokio::test]
    async fn test_edit_multi_overlapping_match_rejected_multibyte() {
        // 每个字符 2 字节，"αα" 在 "ααα" 中有 2 个重叠起点。
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "ααα").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "edits": [{"old_string": "αα", "new_string": "β"}]
            }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not unique"), "unexpected: {err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ααα");
    }

    #[test]
    fn test_cc_kernel_edit_schema_unchanged() {
        let single = EditFileTool::new(".").parameters();
        let batch = make_batch_tool(".").parameters();
        assert_eq!(single["required"], serde_json::json!(["file_path", "old_string", "new_string"]));
        assert!(single["properties"].get("file_path").is_some());
        assert!(single["properties"].get("old_string").is_some());
        assert!(single["properties"].get("new_string").is_some());
        assert!(single["properties"].get("replace_all").is_some());
        assert!(single["properties"].get("edits").is_none());
        assert_eq!(batch["required"], serde_json::json!(["file_path", "edits"]));
        assert!(batch["properties"].get("file_path").is_some());
        assert!(batch["properties"].get("edits").is_some());
        assert!(batch["properties"].get("old_string").is_none());
        assert!(batch["properties"].get("replace_all").is_none());
    }

    #[tokio::test]
    async fn test_edit_multi_all_applied() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "aaa bbb ccc").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "edits": [
                    {"old_string": "aaa", "new_string": "AAA"},
                    {"old_string": "bbb", "new_string": "BBB"},
                    {"old_string": "ccc", "new_string": "CCC"}
                ]
            }))
            .await
            .unwrap();
        assert!(result.contains("Applied 3 edits"), "unexpected: {result}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "AAA BBB CCC");
    }

    #[tokio::test]
    async fn test_edit_multi_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        let original = "aaa bbb ccc";
        std::fs::write(&path, original).unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "edits": [
                    {"old_string": "aaa", "new_string": "AAA"},
                    {"old_string": "missing", "new_string": "X"},
                    {"old_string": "ccc", "new_string": "CCC"}
                ]
            }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not found"), "unexpected: {err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    }

    #[tokio::test]
    async fn test_edit_multi_no_chaining() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "foo foo").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "edits": [
                    {"old_string": "foo foo", "new_string": "bar foo"},
                    {"old_string": "foo", "new_string": "baz"}
                ]
            }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not unique"), "unexpected: {err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "foo foo");
    }

    #[tokio::test]
    async fn test_edit_multi_overlap_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "abcdef").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "edits": [
                    {"old_string": "abcd", "new_string": "X"},
                    {"old_string": "cdef", "new_string": "Y"}
                ]
            }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("overlap"), "unexpected: {err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "abcdef");
    }

    #[tokio::test]
    async fn test_edit_multi_empty_array() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "content").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({"file_path": "f.txt", "edits": []}))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("cannot be empty"), "unexpected: {err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "content");
    }

    #[tokio::test]
    async fn test_edit_multi_conflict_with_top_level() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "content").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "old_string": "content",
                "new_string": "x",
                "edits": [{"old_string": "content", "new_string": "y"}]
            }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("cannot be combined"), "unexpected: {err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "content");
    }

    #[tokio::test]
    async fn test_edit_multi_crlf_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "aaa\r\nbbb\r\nccc").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        tool.invoke(serde_json::json!({
            "file_path": "f.txt",
            "edits": [
                {"old_string": "aaa", "new_string": "AAA"},
                {"old_string": "ccc", "new_string": "CCC"}
            ]
        }))
        .await
        .unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content, "AAA\r\nbbb\r\nCCC");
        assert!(!content.contains("\r\r\n"));
    }

    #[tokio::test]
    async fn test_edit_multi_noop_no_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "aaa").unwrap();
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let result = tool
            .invoke(serde_json::json!({
                "file_path": "f.txt",
                "edits": [{"old_string": "aaa", "new_string": "aaa"}]
            }))
            .await
            .unwrap();
        assert!(result.contains("Applied 1 edits"), "unexpected: {result}");
        let after = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn test_edit_multi_diff_from_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "old content").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let snapshot = tool
            .file_snapshot(&serde_json::json!({
                "file_path": "f.txt",
                "edits": [{"old_string": "old", "new_string": "new"}]
            }))
            .unwrap();
        assert_eq!(snapshot.old_content.as_deref(), Some("old content"));

        // 单编辑同样要采集快照：ACP 客户端只能靠 oldText 画出删除行，
        // 工具结果里只有 "Added 1 line to ..." 摘要，无法反推原文。
        let single = tool
            .file_snapshot(&serde_json::json!({"file_path": "f.txt", "old_string": "old"}))
            .expect("单编辑必须提供执行前快照");
        assert_eq!(single.old_content.as_deref(), Some("old content"));

        // 文件不存在时仍返回快照（old_content 为 None），标记为新建。
        let missing = tool
            .file_snapshot(&serde_json::json!({"file_path": "absent.txt", "old_string": "x"}))
            .expect("缺失文件也应返回快照结构");
        assert!(missing.old_content.is_none());

        // 没有路径时无从采集。
        assert!(tool
            .file_snapshot(&serde_json::json!({"old_string": "old"}))
            .is_none());
    }

    #[tokio::test]
    async fn test_edit_single_golden_messages() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "hello foo world").unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let ok = tool
            .invoke(serde_json::json!({"file_path": "f.txt", "old_string": "foo", "new_string": "bar"}))
            .await
            .unwrap();
        // rel 在 CI 的 tempdir 下可能退化为绝对路径，断言只校验消息形态与文件名。
        assert!(
            ok.starts_with("Replaced text (same line count) to "),
            "unexpected: {ok}"
        );
        assert!(ok.ends_with("f.txt"), "unexpected: {ok}");
        let err = tool
            .invoke(serde_json::json!({"file_path": "f.txt", "old_string": "missing", "new_string": "x"}))
            .await
            .unwrap_err();
        assert!(
            err.to_string().starts_with("Error: old_string not found"),
            "unexpected: {err}"
        );
    }

    #[tokio::test]
    async fn test_edit_single_validation_order() {
        let dir = tempfile::tempdir().unwrap();
        let tool = EditFileTool::new(dir.path().to_str().unwrap());
        let err = tool
            .invoke(serde_json::json!({"old_string": "", "new_string": "x"}))
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("'file_path' parameter is required"),
            "unexpected: {err}"
        );
    }