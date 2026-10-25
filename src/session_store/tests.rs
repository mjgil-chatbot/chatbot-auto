use std::time::{SystemTime, UNIX_EPOCH};

use super::{
    SessionMessage, load_last_message, load_launched_from, recent_sessions, session_id_for_name,
};

fn unique_temp_dir() -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time should move forward")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("chatbot-auto-tests-{nanos}"));
    std::fs::create_dir_all(&dir).expect("temp dir should be created");
    dir
}

#[test]
fn resolves_most_recent_visible_session() {
    let dir = unique_temp_dir();
    let path = dir.join("sessions.json");
    std::fs::write(
        &path,
        r#"{
                "sessions": {
                    "a": {"name": "ziglua", "updated_at": "2026-05-05T01:00:00Z", "hidden": false},
                    "b": {"name": "ziglua", "updated_at": "2026-05-05T02:00:00Z", "hidden": true},
                    "c": {"name": "ziglua", "updated_at": "2026-05-05T03:00:00Z", "hidden": false}
                }
            }"#,
    )
    .expect("test fixture should be written");

    let resolved = session_id_for_name(&path, "ziglua").expect("session lookup should work");
    assert_eq!(resolved.as_deref(), Some("c"));
}

#[test]
fn loads_last_message() {
    let dir = unique_temp_dir();
    let path = dir.join("session.json");
    std::fs::write(
        &path,
        r#"{
                "messages": [
                    {"is_user": true, "content": "start"},
                    {"is_user": false, "content": "Next Steps:\n1. Continue with tests"}
                ]
            }"#,
    )
    .expect("test fixture should be written");

    let message = load_last_message(&path)
        .expect("transcript should parse")
        .expect("message should exist");
    assert!(!message.is_user);
    assert!(message.content.contains("Next Steps"));
}

#[test]
fn lists_top_recent_visible_sessions() {
    let dir = unique_temp_dir();
    let path = dir.join("sessions.json");
    std::fs::write(
        &path,
        r#"{
                "sessions": {
                    "a": {"name": "one", "updated_at": "2026-05-05T01:00:00Z", "hidden": false},
                    "b": {"name": "two", "updated_at": "2026-05-05T02:00:00Z", "hidden": false},
                    "c": {"name": "three", "updated_at": "2026-05-05T03:00:00Z", "hidden": true},
                    "d": {"name": "four", "updated_at": "2026-05-05T04:00:00Z", "hidden": false}
                }
            }"#,
    )
    .expect("test fixture should be written");

    let recent = recent_sessions(&path, 2).expect("recent sessions should load");
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].id, "d");
    assert_eq!(recent[0].name, "four");
    assert_eq!(recent[1].id, "b");
    assert_eq!(recent[1].name, "two");
}

#[test]
fn loads_launched_from_repo_path() {
    let dir = unique_temp_dir();
    let path = dir.join("session.json");
    std::fs::write(
        &path,
        r#"{
                "launched_from": "/tmp/repo",
                "messages": [
                    {"is_user": true, "content": "start"}
                ]
            }"#,
    )
    .expect("test fixture should be written");

    let launched_from = load_launched_from(&path).expect("transcript should parse");
    assert_eq!(launched_from.as_deref(), Some("/tmp/repo"));
}

mod failure_tests {

    use super::*;
    use crate::test_support::Fixture;
    #[test]
    fn missing_corrupt_and_invalid_entry_failures_keep_context() {
        let f = Fixture::new();
        let p = f.0.join("sessions.json");
        for bad in [
            None,
            Some("broken"),
            Some(r#"{"sessions":{"bad":{"hidden":true}}}"#),
        ] {
            if let Some(data) = bad {
                f.write("sessions.json", data);
            }
            assert!(session_id_for_name(&p, "x").is_err());
            assert!(recent_sessions(&p, 2).is_err());
        }
        for bad in [
            None,
            Some("broken"),
            Some(r#"{"messages":[{"content":"missing role"}]}"#),
        ] {
            let p = f.0.join("transcript.json");
            if let Some(data) = bad {
                f.write("transcript.json", data);
            }
            assert!(load_last_message(&p).is_err());
            assert!(load_launched_from(&p).is_err());
        }
    }
    #[test]
    fn empty_defaults_hidden_ties_and_trimmed_launched_from() {
        let f = Fixture::new();
        let p = f.write(
            "sessions.json",
            r#"{"sessions":{"a":{"name":"x"},"b":{"name":"x"},"c":{"name":"y","hidden":true}}}"#,
        );
        assert_eq!(session_id_for_name(&p, "x").unwrap().as_deref(), Some("a"));
        assert!(session_id_for_name(&p, "other").unwrap().is_none());
        assert!(recent_sessions(&p, 0).unwrap().is_empty());
        assert_eq!(recent_sessions(&p, 8).unwrap().len(), 2);
        for (json, expected) in [
            ("{}", None),
            (r#"{"launched_from":"   "}"#, None),
            (
                r#"{"launched_from":" /fixture/repo \n"}"#,
                Some("/fixture/repo"),
            ),
        ] {
            let p = f.write("transcript.json", json);
            assert!(load_last_message(&p).unwrap().is_none());
            assert_eq!(load_launched_from(&p).unwrap().as_deref(), expected);
        }
        let p = f.write("transcript.json", r#"{"messages":[{"is_user":false}]}"#);
        assert_eq!(
            load_last_message(&p).unwrap(),
            Some(SessionMessage {
                is_user: false,
                content: String::new()
            })
        );
    }
}
