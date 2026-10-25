use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

fn unique_temp_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time should move forward")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("chatbot-auto-import-tests-{nanos}"));
    fs::create_dir_all(&dir).expect("temp dir should be created");
    dir
}

#[test]
fn parse_import_stream_builds_targets_from_nul_delimited_fields() {
    let stream = b"ziglua\0minimax\0/tmp/minimax\0continue\0";
    let targets = parse_import_stream(stream).expect("import stream should parse");
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].name, "ziglua");
    assert_eq!(targets[0].provider, "minimax");
    assert_eq!(targets[0].data_dir, PathBuf::from("/tmp/minimax"));
    assert_eq!(targets[0].continue_text, "continue");
}

#[test]
fn import_targets_from_watcher_script_extracts_specs_and_custom_text() {
    let dir = unique_temp_dir();
    let script_path = dir.join("watcher.sh");
    fs::write(
        &script_path,
        r#"#!/usr/bin/env bash
set -euo pipefail
declare -A TARGET_TEXT
TARGET_TEXT[ziglua]=$'continue --- commit\nand push'
TARGET_TEXT[default]="continue"
TARGET_SPECS=(
  "ziglua|minimax|/tmp/minimax"
  "chatbot-auto|codex|/tmp/codex"
)
main() { :; }
main "$@"
"#,
    )
    .expect("fixture should be written");

    let targets =
        import_targets_from_watcher_script(&script_path).expect("watcher import should work");
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].name, "ziglua");
    assert_eq!(targets[0].continue_text, "continue --- commit\nand push");
    assert_eq!(targets[1].name, "chatbot-auto");
    assert_eq!(targets[1].continue_text, "continue");
}

mod failure_tests {

    use super::*;
    use crate::test_support::Fixture;

    #[test]
    fn malformed_streams_fail_and_empty_stream_is_valid() {
        assert!(parse_import_stream(b"").unwrap().is_empty());
        assert!(
            parse_import_stream(b"name\0provider\0")
                .unwrap_err()
                .to_string()
                .contains("incomplete")
        );
        assert!(
            parse_import_stream(b"\xff\0")
                .unwrap_err()
                .to_string()
                .contains("non-utf8")
        );
        let two = parse_import_stream(b"a\0codex\0/tmp/a\0next\0a\0codex\0/tmp/b\0new\0").unwrap();
        assert_eq!(two.len(), 2);
        assert_eq!(two[1].continue_text, "new");
    }
    #[test]
    fn watcher_failures_include_stderr_and_path() {
        let f = Fixture::new();
        let path = f.write(
            "failed.sh",
            "echo intentional-fixture-failure >&2\nexit 7\n",
        );
        let error = import_targets_from_watcher_script(&path)
            .unwrap_err()
            .to_string();
        assert!(error.contains("intentional-fixture-failure"));
        assert!(error.contains("failed.sh"));
        assert!(import_targets_from_watcher_script(&f.0.join("missing")).is_err());
    }
}
