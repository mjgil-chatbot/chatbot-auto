use super::*;
use crate::test_support::Fixture;
use std::cell::RefCell;

#[derive(Default, Clone, Debug)]
struct Recording {
    session_error: bool,
    no_session: bool,
    worker_error: bool,
    active: bool,
    message_error: bool,
    message: Option<SessionMessage>,
    verification: Option<SessionMessage>,
    verification_error: bool,
    send_error: bool,
    create_error: bool,
    calls: Vec<Vec<String>>,
}
thread_local! { static STATE: RefCell<Recording> = RefCell::new(Recording::default()); }
fn with<R>(f: impl FnOnce(&mut Recording) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}
fn record(args: &[&str]) {
    with(|s| s.calls.push(args.iter().map(|s| (*s).into()).collect()));
}
fn result<T>(fail: bool, value: T) -> anyhow::Result<T> {
    if fail {
        anyhow::bail!("fixture failure")
    } else {
        Ok(value)
    }
}
fn deps() -> EngineDeps {
    EngineDeps {
        session_id_for_name: |p, n| {
            record(&["session", &p.display().to_string(), n]);
            with(|s| result(s.session_error, (!s.no_session).then(|| "main".into())))
        },
        worker_running_for_chat: |_, id| {
            record(&["workers", id]);
            with(|s| result(s.worker_error, s.active))
        },
        load_last_message: |p| {
            record(&["load", &p.display().to_string()]);
            with(|s| {
                if p.ends_with("verify.json") {
                    result(s.verification_error, s.verification.clone())
                } else {
                    result(s.message_error, s.message.clone())
                }
            })
        },
        send_continue: |p, provider, id, text| {
            record(&["send", &p.display().to_string(), provider, id, text]);
            with(|s| result(s.send_error, ()))
        },
        create_chat: |_, provider, name| {
            record(&["create", provider, name]);
            with(|s| result(s.create_error, "new-verify".into()))
        },
        rename_chat: |_, id, name| {
            record(&["rename", id, name]);
            Ok(())
        },
        kill_chat: |_, id| {
            record(&["kill", id]);
            Ok(())
        },
    }
}
fn setup() -> (Fixture, AppConfig) {
    with(|s| {
        *s = Recording {
            message: Some(message("Next Steps: finish tests")),
            ..Recording::default()
        }
    });
    let fixture = Fixture::new();
    let mut config = AppConfig {
        chatbot_ctl_path: fixture.0.join("ctl"),
        ..AppConfig::default()
    };
    config.targets.push(TargetConfig {
        name: "fixture".into(),
        provider: "codex".into(),
        enabled: true,
        data_dir: fixture.0.join("provider"),
        repo_path: fixture.0.clone(),
        design_document: fixture.0.join("docs/design.md").display().to_string(),
        task_document: fixture.0.join("docs/task.md").display().to_string(),
        ..TargetConfig::default()
    });
    (fixture, config)
}
fn message(text: &str) -> SessionMessage {
    SessionMessage {
        is_user: false,
        content: text.into(),
    }
}
fn check(config: &AppConfig, last: Option<DateTime<Utc>>, force: bool) -> TargetUpdate {
    process_target_with_deps(
        0,
        config,
        &[last],
        &if force {
            EngineAction::ForceSend(0)
        } else {
            EngineAction::CheckAll
        },
        &deps(),
    )
}
fn sends() -> Vec<Vec<String>> {
    with(|s| s.calls.iter().filter(|v| v[0] == "send").cloned().collect())
}
fn skip(update: &TargetUpdate, expected: &str) {
    assert!(
        matches!(&update.decision, TargetDecision::Skipped(s) if s.contains(expected)),
        "{update:?}"
    );
    assert!(sends().is_empty());
}
fn error(update: &TargetUpdate) {
    assert!(
        matches!(&update.decision, TargetDecision::Error(s) if s.contains("fixture failure")),
        "{update:?}"
    );
    assert!(update.target_override.is_none());
}

#[test]
fn rejects_unresolved_busy_user_empty_and_completed_without_sending() {
    for case in 0..8 {
        let (_f, config) = setup();
        let reason = with(|s| match case {
            0 => {
                s.no_session = true;
                "no visible"
            }
            1 => {
                s.active = true;
                "already running"
            }
            2 => {
                s.message.as_mut().unwrap().is_user = true;
                "from the user"
            }
            3 => {
                s.message = None;
                "no messages"
            }
            4 => {
                s.message = Some(message("Design Doc Fully Implemented"));
                "does not clearly"
            }
            5 => {
                s.session_error = true;
                ""
            }
            6 => {
                s.worker_error = true;
                ""
            }
            _ => {
                s.message_error = true;
                ""
            }
        });
        let update = check(&config, None, false);
        if reason.is_empty() {
            error(&update);
            assert!(sends().is_empty());
        } else {
            skip(&update, reason);
        }
        assert!(update.build_docs_completed.is_none());
    }
    let (_f, c) = setup();
    let update = process_target_with_deps(1, &c, &[], &EngineAction::CheckAll, &deps());
    assert!(matches!(update.decision,TargetDecision::Error(ref s) if s.contains("out of range")));
    assert!(with(|s| s.calls.is_empty()));
}

#[test]
fn cooldown_boundaries_force_and_exact_send_contract() {
    for (seconds, force, expected) in [
        (0, false, false),
        (119, false, false),
        (120, false, true),
        (121, false, true),
        (-60, false, true),
        (0, true, true),
    ] {
        let (_f, c) = setup();
        let last = Utc::now() - chrono::Duration::seconds(seconds);
        let update = check(&c, Some(last), force);
        if expected {
            assert!(
                matches!(update.decision, TargetDecision::Sent),
                "{update:?}"
            );
            let sent = sends();
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0][1], c.chatbot_ctl_path.display().to_string());
            assert_eq!(&sent[0][2..4], &["codex", "main"]);
            assert_eq!(
                sent[0][4],
                config::build_continue_text(&c.default_continue_text, &c.targets[0])
            );
        } else {
            skip(&update, "cooldown active");
        }
    }
    for force in [false, true] {
        let (_f, c) = setup();
        with(|s| s.send_error = true);
        error(&check(&c, None, force));
        assert_eq!(sends().len(), 1);
    }
}

#[test]
fn ambiguous_and_git_messages_follow_current_policy() {
    for content in ["", "Working", "error: git operation failed"] {
        let (_f, c) = setup();
        with(|s| s.message = Some(message(content)));
        assert!(matches!(
            check(&c, None, false).decision,
            TargetDecision::Sent
        ));
        assert_eq!(sends()[0][4], NEXT_STEPS_OR_COMPLETION_PROMPT);
        with(|s| s.calls.clear());
        skip(&check(&c, Some(Utc::now()), false), "cooldown active");
        with(|s| {
            s.calls.clear();
            s.send_error = true;
        });
        error(&check(&c, None, false));
    }
}

#[test]
fn iteration_validation_and_failure_do_not_advance_state() {
    for invalid in [false, true] {
        let (_f, mut c) = setup();
        c.targets[0].build_docs_before_continue = true;
        c.targets[0].build_docs_completed = true;
        c.targets[0].auto_increment_iterations = true;
        c.targets[0].max_iterations = 3;
        if invalid {
            c.targets[0].repo_path.clear();
        }
        with(|s| {
            s.message = Some(message("Design Doc Fully Implemented"));
            s.send_error = true;
        });
        let update = check(&c, None, false);
        if invalid {
            skip(&update, "next iteration is invalid");
        } else {
            error(&update);
            assert_eq!(sends().len(), 1);
        }
        assert!(update.target_override.is_none());
        assert_eq!(update.build_docs_completed, Some(true));
        assert_eq!(c.targets[0].current_iteration, 1);
    }
}

#[test]
fn verification_timeout_recovery_records_create_kill_and_failures() {
    for (create_fail, send_fail) in [(false, false), (true, false), (false, true)] {
        let (_f, mut c) = setup();
        let t = &mut c.targets[0];
        t.awaiting_verification = true;
        t.verification_session_id = Some("verify".into());
        t.verification_started_at = Some(Utc::now() - chrono::Duration::hours(2));
        with(|s| {
            s.create_error = create_fail;
            s.send_error = send_fail;
        });
        let u = check(&c, None, false);
        assert!(with(|s| s
            .calls
            .contains(&vec!["kill".into(), "verify".into()])));
        assert!(with(|s| s.calls.contains(&vec![
            "create".into(),
            "codex".into(),
            "fixture - VERIFY".into()
        ])));
        let next = u.target_override.unwrap();
        if create_fail || send_fail {
            assert!(matches!(u.decision, TargetDecision::Error(_)));
            assert!(!next.awaiting_verification);
            assert!(next.verification_session_id.is_none());
            assert!(next.verification_started_at.is_none());
        } else {
            assert!(matches!(u.decision, TargetDecision::Sent));
            assert!(next.awaiting_verification);
            assert_eq!(next.verification_session_id.as_deref(), Some("new-verify"));
            assert_eq!(next.verification_started_at, Some(u.checked_at));
            assert_eq!(sends()[0][3], "new-verify");
        }
    }
}

#[test]
fn verification_missing_empty_and_malformed_transcripts() {
    for case in 0..3 {
        let (_f, mut c) = setup();
        c.targets[0].awaiting_verification = true;
        if case != 0 {
            c.targets[0].verification_session_id = Some("verify".into());
        }
        with(|s| s.verification_error = case == 2);
        let u = check(&c, None, false);
        match case {
            0 => {
                skip(&u, "session missing");
                assert!(!u.target_override.unwrap().awaiting_verification);
            }
            1 => skip(&u, "no messages yet"),
            _ => error(&u),
        }
        assert!(sends().is_empty());
    }
}

#[test]
fn verification_results_rename_and_only_commit_successful_iteration() {
    for (text, max, invalid, send_fail) in [
        ("Next Steps: fix", 3, false, false),
        ("Design Doc Fully Implemented", 3, false, false),
        ("Next Steps: fix", 1, false, false),
        ("Next Steps: fix", 3, true, false),
        ("Next Steps: fix", 3, false, true),
        ("Still checking", 3, false, false),
    ] {
        let (_f, mut c) = setup();
        let t = &mut c.targets[0];
        t.awaiting_verification = true;
        t.build_docs_before_continue = true;
        t.build_docs_completed = true;
        t.verification_session_id = Some("verify".into());
        t.max_iterations = max;
        if invalid {
            t.repo_path.clear();
        }
        with(|s| {
            s.verification = Some(message(text));
            s.send_error = send_fail;
        });
        let u = check(&c, None, false);
        let renames = with(|s| {
            s.calls
                .iter()
                .filter(|v| v[0] == "rename")
                .cloned()
                .collect::<Vec<_>>()
        });
        assert_eq!(renames.len(), 2);
        assert_eq!(renames[0][1], "main");
        assert_eq!(renames[1][1], "verify");
        if text == "Still checking" {
            skip(&u, "verification passed");
        } else if max == 1 {
            skip(&u, "max iterations");
        } else if invalid {
            skip(&u, "next iteration invalid");
        } else if send_fail {
            error(&u);
            assert_eq!(u.build_docs_completed, Some(true));
        } else {
            assert!(matches!(u.decision, TargetDecision::Sent));
            let t = u.target_override.unwrap();
            assert_eq!(t.current_iteration, 2);
            assert!(t.build_docs_completed);
            assert!(!t.awaiting_verification);
        }
    }
}

#[test]
fn disabled_background_targets_and_closed_receivers_finish_cleanly() {
    let (_f, mut c) = setup();
    c.targets[0].enabled = false;
    let (tx, rx) = std::sync::mpsc::channel();
    run(EngineAction::CheckAll, c.clone(), vec![], tx);
    assert!(matches!(rx.recv().unwrap(), EngineEvent::Finished));
    assert!(rx.try_recv().is_err());
    let (tx, rx) = std::sync::mpsc::channel();
    drop(rx);
    run(EngineAction::CheckAll, c, vec![], tx);
}

#[test]
fn log_decisions_and_unicode_preview_are_stable() {
    let (_f, c) = setup();
    let mut u = check(&c, None, false);
    assert!(format_log_line(&c.targets[0], &u).contains("codex:fixture sent continue"));
    u.decision = TargetDecision::Error("test failure".into());
    assert!(format_log_line(&c.targets[0], &u).contains("error: test failure"));
    u.decision = TargetDecision::Skipped("busy".into());
    assert!(format_log_line(&c.targets[0], &u).contains("skipped: busy"));
    assert_eq!(truncate_preview("one\ntwo"), "one two");
    assert_eq!(
        truncate_preview(&"é".repeat(141)),
        format!("{}...", "é".repeat(140))
    );
}

#[test]
fn verification_start_helper_preserves_create_and_send_failures() {
    // Current outer dispatch favors automatic iteration over verification start.
    // Exercise the preserved subprocess seam directly without altering that policy.
    for (create_error, send_error) in [(false, false), (true, false), (false, true)] {
        let (_f, mut c) = setup();
        c.targets[0].build_docs_before_continue = true;
        c.targets[0].auto_increment_iterations = true;
        c.targets[0].build_docs_completed = true;
        with(|s| {
            s.create_error = create_error;
            s.send_error = send_error;
        });
        let u = verification::process_verification(
            0,
            &c,
            &c.targets[0],
            "main".into(),
            Utc::now(),
            &message("Design Doc Fully Implemented"),
            &deps(),
        );
        if create_error || send_error {
            error(&u);
            assert_eq!(u.build_docs_completed, Some(true));
        } else {
            assert!(matches!(u.decision, TargetDecision::Sent));
            let t = u.target_override.unwrap();
            assert!(t.awaiting_verification);
            assert_eq!(t.verification_session_id.as_deref(), Some("new-verify"));
            assert!(t.verification_started_at.is_some());
        }
    }
}

#[test]
fn invalid_engine_action_reports_error_and_finishes_instead_of_panicking() {
    let (_f, c) = setup();
    let (tx, rx) = std::sync::mpsc::channel();
    run(EngineAction::CheckTarget(4), c, vec![], tx);
    let events: Vec<_> = rx.into_iter().collect();
    assert!(matches!(&events[0],EngineEvent::Log(s) if s.contains("out of range")));
    assert!(
        matches!(&events[1],EngineEvent::TargetUpdated(u) if matches!(u.decision,TargetDecision::Error(_)))
    );
    assert!(matches!(&events[2], EngineEvent::Finished));
}
