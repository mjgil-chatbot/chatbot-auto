use super::*;
use crate::test_support::Fixture;

#[derive(Clone, Copy)]
enum Surface {
    Full,
    Top,
    Details,
    Targets,
    Import,
}
fn app(f: &Fixture) -> ChatbotAutoApp {
    let config = AppConfig {
        automation_enabled: false,
        chatbot_ctl_path: f.0.join("ctl"),
        targets: vec![TargetConfig {
            name: "fixture".into(),
            provider: "codex".into(),
            enabled: false,
            ..TargetConfig::default()
        }],
        ..AppConfig::default()
    };
    ChatbotAutoApp::new(config, Arc::new(f.paths()))
}
fn frame(
    ctx: &egui::Context,
    a: &mut ChatbotAutoApp,
    surface: Surface,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1900.0, 2600.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| match surface {
            Surface::Full => a.render_frame(ctx),
            Surface::Top => a.render_top_panel(ctx),
            Surface::Details => a.render_target_details_panel(ctx),
            Surface::Targets => a.render_targets_panel(ctx),
            Surface::Import => {
                egui::CentralPanel::default().show(ctx, |ui| a.render_legacy_import_panel(ui));
            }
        },
    )
}
fn texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Pos2)>) {
    match shape {
        egui::epaint::Shape::Text(t) => {
            out.push((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
        }
        egui::epaint::Shape::Vec(shapes) => {
            for shape in shapes {
                texts(shape, out)
            }
        }
        _ => {}
    }
}
fn click(ctx: &egui::Context, a: &mut ChatbotAutoApp, s: Surface, label: &str) -> egui::FullOutput {
    frame(ctx, a, s, vec![]);
    let output = frame(ctx, a, s, vec![]);
    let mut labels = vec![];
    for shape in &output.shapes {
        texts(&shape.shape, &mut labels);
    }
    let pos = labels
        .iter()
        .find(|(t, _)| t == label)
        .unwrap_or_else(|| panic!("missing {label:?}; visible: {labels:?}"))
        .1;
    frame(
        ctx,
        a,
        s,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ],
    );
    frame(
        ctx,
        a,
        s,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
    )
}
fn copied(output: &egui::FullOutput) -> Vec<String> {
    output
        .platform_output
        .commands
        .iter()
        .filter_map(|c| {
            if let egui::OutputCommand::CopyText(t) = c {
                Some(t.clone())
            } else {
                None
            }
        })
        .collect()
}
fn finish(a: &mut ChatbotAutoApp) {
    // Wait for the fixture's bounded work; production draining owns the join.
    let deadline = Instant::now() + Duration::from_secs(10);
    while a.engine_handle.as_ref().is_some_and(|h| !h.is_finished()) {
        assert!(Instant::now() < deadline, "fixture engine did not finish");
        std::thread::yield_now();
    }
    a.drain_engine_events();
    assert!(!a.engine_running);
    assert!(a.engine_receiver.is_none());
}

#[test]
fn headless_target_controls_selection_edit_copy_save_reload() {
    let f = Fixture::new();
    let mut a = app(&f);
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, Surface::Full, vec![]);
    assert!(!a.engine_running);
    click(&ctx, &mut a, Surface::Top, "Add Target");
    assert_eq!(a.config.targets.len(), 2);
    assert_eq!(a.selected_target, Some(1));
    click(&ctx, &mut a, Surface::Top, "Delete Target");
    assert_eq!(a.config.targets.len(), 1);
    click(&ctx, &mut a, Surface::Details, "Enabled");
    assert!(a.config.targets[0].enabled);
    let checked_details = frame(&ctx, &mut a, Surface::Details, vec![]);
    let mut labels = vec![];
    for shape in &checked_details.shapes {
        texts(&shape.shape, &mut labels);
    }
    assert!(
        labels
            .iter()
            .all(|(label, _)| label != "Continue through git errors")
    );
    click(&ctx, &mut a, Surface::Details, "Use Default Continue Text");
    assert_eq!(
        a.config.targets[0].continue_text,
        a.config.default_continue_text
    );
    let expected =
        config::build_continue_text(&a.config.default_continue_text, &a.config.targets[0]);
    let output = click(
        &ctx,
        &mut a,
        Surface::Details,
        "Copy composed continue text",
    );
    assert_eq!(copied(&output), vec![expected]);
    click(&ctx, &mut a, Surface::Top, "Save Config");
    assert!(a.logs.last().unwrap().contains("saved config"));
    a.config.targets[0].notes = "unsaved".into();
    click(&ctx, &mut a, Surface::Top, "Reload Config");
    assert!(a.config.targets[0].notes.is_empty());
    let label = target_list_label("codex", "fixture", false);
    a.selected_target = None;
    click(&ctx, &mut a, Surface::Targets, &label);
    assert_eq!(a.selected_target, Some(0));
    a.delete_selected_target();
    a.delete_selected_target();
    a.selected_target = None;
    a.delete_selected_target();
    frame(&ctx, &mut a, Surface::Details, vec![]);
    assert!(a.config.targets.is_empty());
}

#[test]
fn headless_import_preview_filter_sort_copy_focus_apply_and_dismiss() {
    let f = Fixture::new();
    let mut a = app(&f);
    let ctx = egui::Context::default();
    a.config.legacy_watcher_script_path = f
        .write(
            "watcher.sh",
            r#"declare -A TARGET_TEXT
TARGET_TEXT[fixture]="new text"
TARGET_SPECS=("fixture|codex|/fixture/provider" "new|claude|/fixture/claude")
"#,
        )
        .display()
        .to_string();
    a.import_legacy_targets();
    assert!(a.import_preview.is_some());
    frame(&ctx, &mut a, Surface::Import, vec![]);
    for format in [
        config::PreviewExportFormat::Text,
        config::PreviewExportFormat::Markdown,
        config::PreviewExportFormat::Json,
    ] {
        a.config.preferred_preview_export_format = format;
        let out = click(&ctx, &mut a, Surface::Import, "Copy Review Snapshot");
        let value = copied(&out);
        assert_eq!(value.len(), 1);
        assert!(value[0].contains("codex::fixture"));
        if format == config::PreviewExportFormat::Json {
            let json: serde_json::Value = serde_json::from_str(&value[0]).unwrap();
            assert_eq!(json["counts"]["processed"], 2);
        }
    }
    let out = click(&ctx, &mut a, Surface::Import, "Copy Visible Summaries");
    assert!(copied(&out)[0].contains("new"));
    click(&ctx, &mut a, Surface::Import, "Show stable IDs");
    assert!(a.config.preview_show_stable_ids);
    click(&ctx, &mut a, Surface::Import, "Update");
    assert_eq!(a.import_preview_filter, ImportPreviewFilter::Update);
    let out = click(&ctx, &mut a, Surface::Import, "Copy");
    assert!(copied(&out)[0].contains("codex / fixture"));
    click(&ctx, &mut a, Surface::Import, "Focus");
    assert_eq!(a.preview_focused_target, Some(0));
    a.import_preview_search = "no-match".into();
    frame(&ctx, &mut a, Surface::Import, vec![]);
    a.import_preview_search.clear();
    click(&ctx, &mut a, Surface::Import, "Apply Preview");
    assert!(a.import_preview.is_none());
    assert_eq!(a.config.targets.len(), 2);
    assert_eq!(a.config.targets[0].continue_text, "new text");
    assert!(!a.config.targets[0].enabled);
    a.import_legacy_targets();
    click(&ctx, &mut a, Surface::Import, "Dismiss Preview");
    assert!(a.import_preview.is_none());
    click(&ctx, &mut a, Surface::Import, "Expand History");
    assert!(a.import_history_expanded);
    click(&ctx, &mut a, Surface::Import, "Collapse History");
    assert!(!a.import_history_expanded);
    click(&ctx, &mut a, Surface::Import, "Clear Status");
    assert!(a.config.legacy_import_history.is_empty());
    a.apply_import_preview();
    a.dismiss_import_preview();
}

#[test]
fn background_actions_events_poll_pause_and_overlap_are_bounded() {
    let f = Fixture::new();
    let ctl = f.executable(
        "ctl",
        r#"if [ "$1" = send ]; then printf '%s\n' "$@" >> "$(dirname "$0")/sent"; fi"#,
    );
    f.write(
        "sessions.json",
        r#"{"sessions":{"main":{"name":"fixture"}}}"#,
    );
    f.write(
        "sessions/main.json",
        r#"{"messages":[{"is_user":false,"content":"Next Steps: test"}]}"#,
    );
    let mut a = app(&f);
    a.config.chatbot_ctl_path = ctl;
    a.config.targets[0].data_dir = f.0.clone();
    a.config.targets[0].cooldown_seconds = 0;
    a.last_poll = Instant::now() - Duration::from_secs(10);
    a.maybe_run_poll();
    assert!(!a.engine_running);
    assert!(!f.0.join("sent").exists());
    for action in [EngineAction::CheckTarget(0), EngineAction::ForceSend(0)] {
        a.run_engine(action);
        a.run_engine(EngineAction::CheckAll);
        assert!(a.logs.last().unwrap().contains("already running"));
        finish(&mut a);
        assert_eq!(a.statuses[0].last_decision, "sent continue");
        assert!(a.statuses[0].last_sent_at.is_some());
    }
    a.config.automation_enabled = true;
    a.config.poll_interval_seconds = 5;
    a.config.targets[0].enabled = true;
    a.maybe_run_poll();
    finish(&mut a);
    assert_eq!(
        std::fs::read_to_string(f.0.join("sent"))
            .unwrap()
            .matches("--provider")
            .count(),
        3
    );
    let (tx, rx) = mpsc::channel();
    a.engine_receiver = Some(rx);
    a.engine_running = true;
    for i in 0..505 {
        tx.send(EngineEvent::Log(format!("fixture log {i}")))
            .unwrap();
    }
    tx.send(EngineEvent::Finished).unwrap();
    a.drain_engine_events();
    assert_eq!(a.logs.len(), 500);
    assert_eq!(a.logs[0], "fixture log 5");
    assert!(
        std::fs::read_to_string(&a.paths.log_path)
            .unwrap()
            .contains("fixture log 504")
    );
}

#[test]
fn app_updates_only_successful_send_timestamps_and_persists_overrides() {
    let f = Fixture::new();
    let mut a = app(&f);
    let now = Utc::now();
    let update = TargetUpdate {
        index: 0,
        session_id: Some("main".into()),
        worker_running: Some(false),
        last_message_role: Some("assistant".into()),
        last_message_preview: Some("text".into()),
        build_docs_completed: Some(true),
        verification_session_id: None,
        target_override: None,
        decision: TargetDecision::Sent,
        checked_at: now,
    };
    a.apply_update(update.clone());
    assert_eq!(a.statuses[0].last_sent_at, Some(now));
    assert!(a.config.targets[0].build_docs_completed);
    let mut next = update.clone();
    next.decision = TargetDecision::Error("fixture failure".into());
    next.checked_at = now + chrono::Duration::seconds(1);
    a.apply_update(next.clone());
    assert_eq!(a.statuses[0].last_sent_at, Some(now));
    assert_eq!(a.statuses[0].last_decision, "error: fixture failure");
    next.target_override = Some(TargetConfig {
        name: "replacement".into(),
        ..TargetConfig::default()
    });
    next.decision = TargetDecision::Skipped("busy".into());
    a.apply_update(next.clone());
    assert_eq!(a.config.targets[0].name, "replacement");
    next.index = 99;
    a.apply_update(next);
    assert_eq!(a.statuses.len(), 1);
    a.persist_config_if_needed();
    let saved = std::fs::read(&a.paths.config_path).unwrap();
    a.persist_config_if_needed();
    assert_eq!(std::fs::read(&a.paths.config_path).unwrap(), saved);
    let ctx = egui::Context::default();
    a.preview_focused_target = Some(0);
    a.config.targets[0].awaiting_verification = true;
    a.config.targets[0].verification_session_id = Some("verify".into());
    frame(&ctx, &mut a, Surface::Full, vec![]);
}

#[test]
fn import_persistence_preserves_every_local_setting_with_duplicate_identities() {
    let f = Fixture::new();
    let mut a = app(&f);
    let target = &mut a.config.targets[0];
    target.notes = "local note".into();
    target.cooldown_seconds = 42;
    target.awaiting_verification = true;
    target.verification_session_id = Some("verify".into());
    target.verification_started_at = Some(Utc::now());
    target.build_docs_before_continue = true;
    target.build_docs_completed = true;
    target.repo_path = f.0.clone();
    target.design_document = f.0.join("docs/design.md").display().to_string();
    target.task_document = f.0.join("docs/task.md").display().to_string();
    let mut expected = target.clone();
    expected.data_dir = "/fixture/new".into();
    expected.continue_text = "new".into();
    let imported = TargetConfig {
        name: "fixture".into(),
        provider: "codex".into(),
        data_dir: expected.data_dir.clone(),
        continue_text: expected.continue_text.clone(),
        ..TargetConfig::default()
    };
    let summary = merge_imported_targets(&mut a.config.targets, vec![imported.clone(), imported]);
    assert_eq!(summary.updated, 1);
    assert_eq!(summary.unchanged, 1);
    assert_eq!(a.config.targets.len(), 1);
    assert_eq!(a.config.targets[0], expected);
    config::save(a.paths.as_ref(), &a.config).unwrap();
    assert_eq!(
        config::load_or_default(a.paths.as_ref()).unwrap().targets[0],
        expected
    );
}

#[test]
fn autosave_manual_save_reload_import_and_log_failures_are_visible() {
    let f = Fixture::new();
    let mut a = app(&f);
    a.config.targets[0].notes = "dirty".into();
    std::fs::create_dir(a.paths.config_path.with_extension("json.tmp")).unwrap();
    let previous = a.last_saved_config_snapshot.clone();
    a.persist_config_if_needed();
    assert_eq!(a.last_saved_config_snapshot, previous);
    assert!(a.logs.last().unwrap().contains("failed to autosave"));
    a.save_config_manually();
    assert!(a.logs.last().unwrap().contains("failed to save"));
    f.write("config.json", "broken");
    a.reload_config();
    assert!(a.logs.last().unwrap().contains("failed to reload"));
    std::fs::remove_dir(a.paths.config_path.with_extension("json.tmp")).unwrap();
    a.persist_config_if_needed();
    assert_ne!(a.last_saved_config_snapshot, previous);
    a.config.legacy_watcher_script_path = f.write("bad.sh", "exit 7\n").display().to_string();
    a.import_legacy_targets();
    assert_eq!(
        a.config.last_legacy_import_result.as_ref().unwrap().outcome,
        "failed"
    );
    let mut paths = f.paths();
    paths.log_path = f.0.clone();
    a.paths = Arc::new(paths);
    let (tx, rx) = mpsc::channel();
    a.engine_receiver = Some(rx);
    tx.send(EngineEvent::Log("test log".into())).unwrap();
    a.drain_engine_events();
    assert!(a.logs.iter().any(|s| s.contains("failed to write log")));
}

#[test]
fn headless_provider_session_bootstrap_and_text_edits() {
    let f = Fixture::new();
    let mut a = app(&f);
    let ctx = egui::Context::default();
    f.write(
        "sessions.json",
        r#"{"sessions":{"selected":{"name":"selected chat","updated_at":"2026-10-25"}}}"#,
    );
    f.write(
        "sessions/selected.json",
        serde_json::to_vec(&serde_json::json!({"launched_from":f.0.join("repo"),"messages":[]}))
            .unwrap(),
    );
    a.provider_data_dirs = vec![
        ProviderDataDir {
            provider: "codex".into(),
            path: f.0.clone(),
        },
        ProviderDataDir {
            provider: "claude".into(),
            path: f.0.clone(),
        },
    ];
    a.config.targets[0].provider.clear();
    a.config.targets[0].name.clear();
    click(&ctx, &mut a, Surface::Details, "Select provider");
    click(&ctx, &mut a, Surface::Details, "claude");
    assert_eq!(a.config.targets[0].provider, "claude");
    click(
        &ctx,
        &mut a,
        Surface::Details,
        "Build design + task-list before continue loop",
    );
    assert!(a.config.targets[0].build_docs_before_continue);
    click(&ctx, &mut a, Surface::Details, "Select recent chat");
    click(&ctx, &mut a, Surface::Details, "selected chat");
    let target = &a.config.targets[0];
    assert_eq!(target.name, "selected chat");
    assert_eq!(target.repo_path, f.0.join("repo"));
    assert!(target.design_document.ends_with("docs/design.md"));
    a.config.targets[0].build_docs_completed = true;
    let previous = a.config.targets[0].design_document.clone();
    click(&ctx, &mut a, Surface::Details, &previous);
    let new_path = f.0.join("repo/docs/edited-design.md").display().to_string();
    frame(
        &ctx,
        &mut a,
        Surface::Details,
        vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..Default::default()
                },
            },
            egui::Event::Text(new_path.clone()),
        ],
    );
    assert_eq!(a.config.targets[0].design_document, new_path);
    assert!(!a.config.targets[0].build_docs_completed);
    let session = RecentSession {
        id: "selected".into(),
        name: "selected chat".into(),
        updated_at: String::new(),
    };
    a.config.targets[0].task_document.clear();
    apply_session_selection(&mut a.config.targets[0], &a.provider_data_dirs, &session);
    assert!(a.config.targets[0].task_document.ends_with("docs/task.md"));
    apply_session_selection(&mut a.config.targets[0], &[], &session);
    assert!(recent_sessions_for_provider(&[], "none").is_empty());
    a.statuses[0].worker_running = Some(true);
    a.statuses[0].last_checked_at = Some(Utc::now());
    a.statuses[0].last_sent_at = Some(Utc::now());
    frame(&ctx, &mut a, Surface::Details, vec![]);
}

#[test]
fn headless_global_diagnostics_sort_and_export_dropdowns() {
    let f = Fixture::new();
    let mut a = app(&f);
    let ctx = egui::Context::default();
    click(&ctx, &mut a, Surface::Top, "Global defaults");
    click(&ctx, &mut a, Surface::Top, "Diagnostics");
    a.import_preview = Some(build_import_preview(
        &a.config.targets,
        vec![TargetConfig {
            name: "new".into(),
            ..TargetConfig::default()
        }],
        "fixture".into(),
    ));
    // A fresh context ensures the import header's initial default-open state.
    let ctx = egui::Context::default();
    click(&ctx, &mut a, Surface::Import, "Kind then Name");
    click(&ctx, &mut a, Surface::Import, "Provider then Name");
    assert_eq!(a.import_preview_sort, ImportPreviewSort::ProviderThenName);
    click(&ctx, &mut a, Surface::Import, "Provider then Name");
    click(&ctx, &mut a, Surface::Import, "Name");
    assert_eq!(a.import_preview_sort, ImportPreviewSort::Name);
    click(&ctx, &mut a, Surface::Import, "Text");
    click(&ctx, &mut a, Surface::Import, "Markdown");
    assert_eq!(
        a.config.preferred_preview_export_format,
        config::PreviewExportFormat::Markdown
    );
    click(&ctx, &mut a, Surface::Import, "Markdown");
    click(&ctx, &mut a, Surface::Import, "JSON");
    assert_eq!(
        a.config.preferred_preview_export_format,
        config::PreviewExportFormat::Json
    );
    a.import_preview_filter = ImportPreviewFilter::Unchanged;
    frame(&ctx, &mut a, Surface::Import, vec![]);
}
