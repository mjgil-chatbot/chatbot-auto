use super::*;
use crate::test_support::Fixture;

#[test]
fn executable_boundary_preserves_argv_cwd_text_and_stdout() {
    let f = Fixture::new();
    let ctl = f.executable(
        "ctl",
        r#"
base="$(dirname "$0")"
printf '%s\0' "$@" >> "$base/argv"
pwd > "$base/cwd"
cat > "$base/stdin"
case "$1 $2" in
    'workers ') printf 'other RUNNING\nchat-id STOPPED\n' ;;
    'chat create') printf '  created-id\n' ;;
esac
"#,
    );
    health_check(&ctl).unwrap();
    assert!(!worker_running_for_chat(&ctl, "chat-id").unwrap());
    assert!(worker_running_for_chat(&ctl, "other").unwrap());
    let text = "literal $(exit 9) ; `false`\nquotes ' and \" Unicode é";
    send_continue(&ctl, "codex", "chat-id", text).unwrap();
    assert_eq!(
        create_chat(&ctl, "codex", "name with spaces").unwrap(),
        "created-id"
    );
    rename_chat(&ctl, "chat-id", "renamed chat").unwrap();
    kill_chat(&ctl, "chat-id").unwrap();
    let bytes = std::fs::read(f.0.join("argv")).unwrap();
    let args: Vec<_> = bytes
        .split(|b| *b == 0)
        .filter(|b| !b.is_empty())
        .map(|b| std::str::from_utf8(b).unwrap())
        .collect();
    assert_eq!(
        args,
        vec![
            "workers",
            "workers",
            "send",
            "--provider",
            "codex",
            "--chat-id",
            "chat-id",
            "--text",
            text,
            "chat",
            "create",
            "--provider",
            "codex",
            "--name",
            "name with spaces",
            "chat",
            "rename",
            "--chat-id",
            "chat-id",
            "--name",
            "renamed chat",
            "chat",
            "kill",
            "--chat-id",
            "chat-id"
        ]
    );
    assert_eq!(
        std::fs::read_to_string(f.0.join("cwd")).unwrap().trim(),
        std::env::current_dir().unwrap().display().to_string()
    );
    assert!(std::fs::read(f.0.join("stdin")).unwrap().is_empty());
}

#[test]
fn failed_commands_and_missing_executables_have_operation_context() {
    let f = Fixture::new();
    let failed = f.executable("failed", "echo fixture-stderr >&2; exit 7");
    let missing = f.0.join("missing");
    assert!(
        health_check(&missing)
            .unwrap_err()
            .to_string()
            .contains("does not exist")
    );
    for path in [&failed, &missing] {
        let errors = [
            worker_running_for_chat(path, "x").unwrap_err(),
            send_continue(path, "codex", "x", "text").unwrap_err(),
            create_chat(path, "codex", "x").unwrap_err(),
            rename_chat(path, "x", "new").unwrap_err(),
            kill_chat(path, "x").unwrap_err(),
        ];
        for (err, operation) in
            errors
                .iter()
                .zip(["workers", "send", "chat create", "chat rename", "chat kill"])
        {
            let text = err.to_string();
            assert!(text.contains(operation), "{text}");
            assert!(text.contains(if path == &failed {
                "fixture-stderr"
            } else {
                "failed to execute"
            }));
        }
    }
    let empty = f.executable("empty", "printf '  \\n'");
    assert!(
        create_chat(&empty, "codex", "x")
            .unwrap_err()
            .to_string()
            .contains("empty chat id")
    );
    let malformed = f.executable("malformed", "printf 'not JSON\\n\\377'");
    // The existing workers contract is a textual table, not JSON.
    assert!(!worker_running_for_chat(&malformed, "id").unwrap());
}
