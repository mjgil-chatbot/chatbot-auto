use super::*;
use crate::config::AppPaths;
use std::sync::Arc;
fn temp_app_paths() -> AppPaths {
    let root = std::env::temp_dir().join(format!(
        "chatbot-auto-app-tests-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos()
    ));
    let config_dir = root.join("config");
    let log_dir = root.join("state");
    std::fs::create_dir_all(&config_dir).expect("config dir should be created");
    std::fs::create_dir_all(&log_dir).expect("state dir should be created");
    AppPaths {
        config_path: config_dir.join("config.json"),
        log_path: log_dir.join("app.log"),
        config_dir,
        log_dir,
    }
}

#[test]
fn build_import_preview_classifies_add_update_and_unchanged_targets() {
    let existing = vec![
        TargetConfig {
            name: "ziglua".to_owned(),
            provider: "minimax".to_owned(),
            data_dir: "/old/minimax".into(),
            continue_text: "old".to_owned(),
            ..TargetConfig::default()
        },
        TargetConfig {
            name: "chatbot-auto".to_owned(),
            provider: "codex".to_owned(),
            data_dir: "/tmp/codex".into(),
            continue_text: "continue".to_owned(),
            ..TargetConfig::default()
        },
    ];

    let preview = build_import_preview(
        &existing,
        vec![
            TargetConfig {
                name: "ziglua".to_owned(),
                provider: "minimax".to_owned(),
                data_dir: "/new/minimax".into(),
                continue_text: "new".to_owned(),
                ..TargetConfig::default()
            },
            TargetConfig {
                name: "chatbot-auto".to_owned(),
                provider: "codex".to_owned(),
                data_dir: "/tmp/codex".into(),
                continue_text: "continue".to_owned(),
                ..TargetConfig::default()
            },
            TargetConfig {
                name: "new-target".to_owned(),
                provider: "claude".to_owned(),
                data_dir: "/tmp/claude".into(),
                continue_text: "continue".to_owned(),
                ..TargetConfig::default()
            },
        ],
        "/tmp/watcher.sh".to_owned(),
    );

    assert_eq!(
        preview.summary,
        ImportSummary {
            processed: 3,
            added: 1,
            updated: 1,
            unchanged: 1,
        }
    );
    assert_eq!(preview.entries.len(), 3);
    assert_eq!(preview.entries[0].kind, ImportPreviewKind::Update);
    assert_eq!(preview.entries[1].kind, ImportPreviewKind::Unchanged);
    assert_eq!(preview.entries[2].kind, ImportPreviewKind::Add);
}

#[test]
fn filtered_import_preview_entries_respect_selected_filter() {
    let entries = vec![
        ImportPreviewEntry {
            name: "add-me".to_owned(),
            provider: "codex".to_owned(),
            kind: ImportPreviewKind::Add,
        },
        ImportPreviewEntry {
            name: "update-me".to_owned(),
            provider: "minimax".to_owned(),
            kind: ImportPreviewKind::Update,
        },
        ImportPreviewEntry {
            name: "leave-me".to_owned(),
            provider: "claude".to_owned(),
            kind: ImportPreviewKind::Unchanged,
        },
    ];

    assert_eq!(
        filtered_import_preview_entries(&entries, ImportPreviewFilter::All).len(),
        3
    );
    assert_eq!(
        filtered_import_preview_entries(&entries, ImportPreviewFilter::Add).len(),
        1
    );
    assert_eq!(
        filtered_import_preview_entries(&entries, ImportPreviewFilter::Update).len(),
        1
    );
    assert_eq!(
        filtered_import_preview_entries(&entries, ImportPreviewFilter::Unchanged).len(),
        1
    );
}

#[test]
fn searched_sorted_filtered_import_preview_entries_support_multiple_sort_orders() {
    let entries = vec![
        ImportPreviewEntry {
            name: "beta".to_owned(),
            provider: "codex".to_owned(),
            kind: ImportPreviewKind::Update,
        },
        ImportPreviewEntry {
            name: "alpha".to_owned(),
            provider: "minimax".to_owned(),
            kind: ImportPreviewKind::Add,
        },
        ImportPreviewEntry {
            name: "gamma".to_owned(),
            provider: "claude".to_owned(),
            kind: ImportPreviewKind::Unchanged,
        },
    ];

    let kind_then_name = searched_sorted_filtered_import_preview_entries(
        &entries,
        ImportPreviewFilter::All,
        ImportPreviewSort::KindThenName,
        "",
    );
    assert_eq!(kind_then_name[0].name, "alpha");
    assert_eq!(kind_then_name[1].name, "beta");
    assert_eq!(kind_then_name[2].name, "gamma");

    let provider_then_name = searched_sorted_filtered_import_preview_entries(
        &entries,
        ImportPreviewFilter::All,
        ImportPreviewSort::ProviderThenName,
        "",
    );
    assert_eq!(provider_then_name[0].provider, "claude");
    assert_eq!(provider_then_name[1].provider, "codex");
    assert_eq!(provider_then_name[2].provider, "minimax");

    let name_sort = searched_sorted_filtered_import_preview_entries(
        &entries,
        ImportPreviewFilter::All,
        ImportPreviewSort::Name,
        "",
    );
    assert_eq!(name_sort[0].name, "alpha");
    assert_eq!(name_sort[1].name, "beta");
    assert_eq!(name_sort[2].name, "gamma");
}

#[test]
fn searched_sorted_filtered_import_preview_entries_match_name_or_provider() {
    let entries = vec![
        ImportPreviewEntry {
            name: "ziglua".to_owned(),
            provider: "minimax".to_owned(),
            kind: ImportPreviewKind::Update,
        },
        ImportPreviewEntry {
            name: "chatbot-auto".to_owned(),
            provider: "codex".to_owned(),
            kind: ImportPreviewKind::Add,
        },
        ImportPreviewEntry {
            name: "rustbeam".to_owned(),
            provider: "claude".to_owned(),
            kind: ImportPreviewKind::Unchanged,
        },
    ];

    let by_name = searched_sorted_filtered_import_preview_entries(
        &entries,
        ImportPreviewFilter::All,
        ImportPreviewSort::Name,
        "zig",
    );
    assert_eq!(by_name.len(), 1);
    assert_eq!(by_name[0].name, "ziglua");

    let by_provider = searched_sorted_filtered_import_preview_entries(
        &entries,
        ImportPreviewFilter::All,
        ImportPreviewSort::Name,
        "code",
    );
    assert_eq!(by_provider.len(), 1);
    assert_eq!(by_provider[0].provider, "codex");
}

#[test]
fn empty_import_preview_message_distinguishes_search_from_filter_empty_states() {
    assert_eq!(
        empty_import_preview_message(ImportPreviewFilter::All, "zig"),
        "No preview entries match search `zig`."
    );
    assert_eq!(
        empty_import_preview_message(ImportPreviewFilter::Update, ""),
        "No update preview entries are available."
    );
}

#[test]
fn last_legacy_import_result_lines_include_summary_and_detail() {
    let lines = last_legacy_import_result_lines(Some(&LegacyImportResult {
        recorded_at: "2026-05-05 09:00:00".to_owned(),
        source_path: "/tmp/watcher.sh".to_owned(),
        outcome: "applied".to_owned(),
        processed: 3,
        added: 1,
        updated: 1,
        unchanged: 1,
        detail: "import applied".to_owned(),
    }));

    assert_eq!(lines.len(), 4);
    assert!(lines[0].contains("2026-05-05 09:00:00"));
    assert!(lines[1].contains("/tmp/watcher.sh"));
    assert!(lines[2].contains("applied"));
    assert!(lines[3].contains("import applied"));
}

#[test]
fn last_legacy_import_result_lines_show_empty_state_without_result() {
    let lines = last_legacy_import_result_lines(None);
    assert_eq!(lines, vec!["No legacy import has run yet.".to_owned()]);
}

#[test]
fn legacy_import_history_lines_show_recent_outcomes() {
    let lines = legacy_import_history_lines(
        &[
            LegacyImportResult {
                recorded_at: "2026-05-05 09:05:00".to_owned(),
                source_path: "/tmp/a.sh".to_owned(),
                outcome: "applied".to_owned(),
                processed: 2,
                added: 1,
                updated: 1,
                unchanged: 0,
                detail: "import applied".to_owned(),
            },
            LegacyImportResult {
                recorded_at: "2026-05-05 09:00:00".to_owned(),
                source_path: "/tmp/b.sh".to_owned(),
                outcome: "previewed".to_owned(),
                processed: 3,
                added: 1,
                updated: 1,
                unchanged: 1,
                detail: "import preview prepared".to_owned(),
            },
        ],
        LEGACY_IMPORT_HISTORY_COMPACT_LIMIT,
    );

    assert_eq!(lines[0], "Recent import outcomes:");
    assert!(lines[1].contains("applied"));
    assert!(lines[2].contains("previewed"));
}

#[test]
fn legacy_import_history_lines_respect_requested_limit() {
    let history = vec![
        LegacyImportResult {
            recorded_at: "2026-05-05 09:10:00".to_owned(),
            source_path: "/tmp/a.sh".to_owned(),
            outcome: "applied".to_owned(),
            processed: 1,
            added: 1,
            updated: 0,
            unchanged: 0,
            detail: "a".to_owned(),
        },
        LegacyImportResult {
            recorded_at: "2026-05-05 09:09:00".to_owned(),
            source_path: "/tmp/b.sh".to_owned(),
            outcome: "previewed".to_owned(),
            processed: 1,
            added: 0,
            updated: 1,
            unchanged: 0,
            detail: "b".to_owned(),
        },
        LegacyImportResult {
            recorded_at: "2026-05-05 09:08:00".to_owned(),
            source_path: "/tmp/c.sh".to_owned(),
            outcome: "failed".to_owned(),
            processed: 0,
            added: 0,
            updated: 0,
            unchanged: 0,
            detail: "c".to_owned(),
        },
    ];

    let lines = legacy_import_history_lines(&history, 2);

    assert_eq!(lines.len(), 3);
    assert!(lines[1].contains("/tmp/a.sh"));
    assert!(lines[2].contains("/tmp/b.sh"));
}

#[test]
fn find_target_index_by_identity_returns_matching_target() {
    let targets = vec![
        TargetConfig {
            name: "ziglua".to_owned(),
            provider: "minimax".to_owned(),
            ..TargetConfig::default()
        },
        TargetConfig {
            name: "chatbot-auto".to_owned(),
            provider: "codex".to_owned(),
            ..TargetConfig::default()
        },
    ];

    assert_eq!(
        find_target_index_by_identity(&targets, "codex", "chatbot-auto"),
        Some(1)
    );
    assert_eq!(
        find_target_index_by_identity(&targets, "codex", "missing"),
        None
    );
}

#[test]
fn preview_entry_identity_text_formats_provider_and_name() {
    let entry = ImportPreviewEntry {
        name: "chatbot-auto".to_owned(),
        provider: "codex".to_owned(),
        kind: ImportPreviewKind::Add,
    };

    assert_eq!(preview_entry_identity_text(&entry), "codex / chatbot-auto");
}

#[test]
fn preview_entry_stable_id_uses_provider_and_name() {
    let entry = ImportPreviewEntry {
        name: "chatbot-auto".to_owned(),
        provider: "codex".to_owned(),
        kind: ImportPreviewKind::Add,
    };

    assert_eq!(preview_entry_stable_id(&entry), "codex::chatbot-auto");
}

#[test]
fn preview_entry_stable_id_label_formats_display_text() {
    let entry = ImportPreviewEntry {
        name: "chatbot-auto".to_owned(),
        provider: "codex".to_owned(),
        kind: ImportPreviewKind::Add,
    };

    assert_eq!(
        preview_entry_stable_id_label(&entry),
        "id=codex::chatbot-auto"
    );
}

#[test]
fn preview_entry_summary_text_includes_kind_identity_and_detail() {
    let entry = ImportPreviewEntry {
        name: "chatbot-auto".to_owned(),
        provider: "codex".to_owned(),
        kind: ImportPreviewKind::Update,
    };

    assert_eq!(
        preview_entry_summary_text(&entry),
        "[Update] codex / chatbot-auto - managed fields changed"
    );
}

#[test]
fn visible_preview_summary_text_joins_visible_rows() {
    let first = ImportPreviewEntry {
        name: "chatbot-auto".to_owned(),
        provider: "codex".to_owned(),
        kind: ImportPreviewKind::Add,
    };
    let second = ImportPreviewEntry {
        name: "ziglua".to_owned(),
        provider: "minimax".to_owned(),
        kind: ImportPreviewKind::Update,
    };
    let summaries = visible_preview_summary_text(&[&first, &second]);

    assert_eq!(
        summaries,
        "[Add] codex / chatbot-auto - new target\n[Update] minimax / ziglua - managed fields changed"
    );
}

#[test]
fn preview_review_snapshot_text_includes_source_counts_and_visible_rows() {
    let first = ImportPreviewEntry {
        name: "chatbot-auto".to_owned(),
        provider: "codex".to_owned(),
        kind: ImportPreviewKind::Add,
    };
    let second = ImportPreviewEntry {
        name: "ziglua".to_owned(),
        provider: "minimax".to_owned(),
        kind: ImportPreviewKind::Update,
    };
    let text = preview_review_snapshot_text(
        "/tmp/watcher.sh",
        ImportSummary {
            processed: 3,
            added: 1,
            updated: 1,
            unchanged: 1,
        },
        ImportPreviewFilter::Update,
        ImportPreviewSort::ProviderThenName,
        "zig",
        &[&first, &second],
    );

    assert!(text.contains("Source: /tmp/watcher.sh"));
    assert!(text.contains("Filter: Update"));
    assert!(text.contains("Sort: Provider then Name"));
    assert!(text.contains("Search: zig"));
    assert!(text.contains("Processed 3 targets: 1 add, 1 update, 1 unchanged"));
    assert!(text.contains("[Add] codex / chatbot-auto - new target | id=codex::chatbot-auto"));
    assert!(
        text.contains("[Update] minimax / ziglua - managed fields changed | id=minimax::ziglua")
    );
}

#[test]
fn preview_review_snapshot_markdown_includes_structured_sections() {
    let first = ImportPreviewEntry {
        name: "chatbot-auto".to_owned(),
        provider: "codex".to_owned(),
        kind: ImportPreviewKind::Add,
    };
    let text = preview_review_snapshot_markdown(
        "/tmp/watcher.sh",
        ImportSummary {
            processed: 1,
            added: 1,
            updated: 0,
            unchanged: 0,
        },
        ImportPreviewFilter::All,
        ImportPreviewSort::Name,
        "",
        &[&first],
    );

    assert!(text.contains("# Legacy Import Review Snapshot"));
    assert!(text.contains("- Source: `/tmp/watcher.sh`"));
    assert!(text.contains("- Search: `(none)`"));
    assert!(text.contains("## Visible Entries"));
    assert!(text.contains("- [Add] codex / chatbot-auto - new target (`codex::chatbot-auto`)"));
}

#[test]
fn preview_review_snapshot_json_includes_machine_readable_fields() {
    let first = ImportPreviewEntry {
        name: "chatbot-auto".to_owned(),
        provider: "codex".to_owned(),
        kind: ImportPreviewKind::Add,
    };
    let text = preview_review_snapshot_json(
        "/tmp/watcher.sh",
        ImportSummary {
            processed: 1,
            added: 1,
            updated: 0,
            unchanged: 0,
        },
        ImportPreviewFilter::All,
        ImportPreviewSort::Name,
        "",
        &[&first],
    );

    assert!(text.contains("\"source_path\": \"/tmp/watcher.sh\""));
    assert!(text.contains("\"filter\": \"All\""));
    assert!(text.contains("\"sort\": \"Name\""));
    assert!(text.contains("\"search\": \"(none)\""));
    assert!(text.contains("\"id\": \"codex::chatbot-auto\""));
    assert!(text.contains("\"kind\": \"Add\""));
    assert!(text.contains("\"detail\": \"new target\""));
    assert!(text.contains("\"provider\": \"codex\""));
    assert!(text.contains("\"identity\": \"codex / chatbot-auto\""));
    assert!(text.contains("\"summary\": \"[Add] codex / chatbot-auto - new target\""));
}

#[test]
fn target_list_label_marks_preview_focused_targets() {
    assert_eq!(
        target_list_label("codex", "chatbot-auto", true),
        "codex / chatbot-auto [focused]"
    );
    assert_eq!(
        target_list_label("codex", "chatbot-auto", false),
        "codex / chatbot-auto"
    );
}

#[test]
fn import_preview_kind_metadata_describes_review_state() {
    assert_eq!(ImportPreviewKind::Add.metadata(), ("Add", "new target"));
    assert_eq!(
        ImportPreviewKind::Update.metadata(),
        ("Update", "managed fields changed")
    );
    assert_eq!(
        ImportPreviewKind::Unchanged.metadata(),
        ("Unchanged", "already matches import")
    );
}

#[test]
fn record_legacy_import_result_keeps_latest_first_and_caps_history() {
    let mut config = AppConfig::default();
    for index in 0..(LEGACY_IMPORT_HISTORY_LIMIT + 2) {
        record_legacy_import_result(
            &mut config,
            LegacyImportResult {
                recorded_at: format!("2026-05-05 09:{index:02}:00"),
                source_path: format!("/tmp/{index}.sh"),
                outcome: "previewed".to_owned(),
                processed: index,
                added: 0,
                updated: 0,
                unchanged: 0,
                detail: format!("result {index}"),
            },
        );
    }

    assert_eq!(
        config.legacy_import_history.len(),
        LEGACY_IMPORT_HISTORY_LIMIT
    );
    assert_eq!(
        config.legacy_import_history[0].source_path,
        format!("/tmp/{}.sh", LEGACY_IMPORT_HISTORY_LIMIT + 1)
    );
    assert_eq!(
        config
            .last_legacy_import_result
            .as_ref()
            .expect("last result should exist")
            .source_path,
        format!("/tmp/{}.sh", LEGACY_IMPORT_HISTORY_LIMIT + 1)
    );
}

#[test]
fn clear_legacy_import_status_resets_latest_and_history() {
    let mut config = AppConfig {
        last_legacy_import_result: Some(LegacyImportResult {
            recorded_at: "2026-05-05 09:10:00".to_owned(),
            source_path: "/tmp/a.sh".to_owned(),
            outcome: "applied".to_owned(),
            processed: 1,
            added: 1,
            updated: 0,
            unchanged: 0,
            detail: "import applied".to_owned(),
        }),
        legacy_import_history: vec![LegacyImportResult {
            recorded_at: "2026-05-05 09:10:00".to_owned(),
            source_path: "/tmp/a.sh".to_owned(),
            outcome: "applied".to_owned(),
            processed: 1,
            added: 1,
            updated: 0,
            unchanged: 0,
            detail: "import applied".to_owned(),
        }],
        ..AppConfig::default()
    };

    clear_legacy_import_status(&mut config);

    assert!(config.last_legacy_import_result.is_none());
    assert!(config.legacy_import_history.is_empty());
}

#[test]
fn dismiss_import_preview_resets_filter_to_all() {
    let paths = temp_app_paths();
    let mut app = ChatbotAutoApp::new(AppConfig::default(), Arc::new(paths));
    app.import_preview = Some(build_import_preview(
        &[],
        vec![TargetConfig {
            name: "chatbot-auto".to_owned(),
            provider: "codex".to_owned(),
            data_dir: "/tmp/codex".into(),
            continue_text: "continue".to_owned(),
            ..TargetConfig::default()
        }],
        "/tmp/watcher.sh".to_owned(),
    ));
    app.import_preview_filter = ImportPreviewFilter::Update;

    app.dismiss_import_preview();

    assert_eq!(app.import_preview_filter, ImportPreviewFilter::All);
    assert_eq!(app.import_preview_sort, ImportPreviewSort::KindThenName);
    assert!(app.import_preview_search.is_empty());
}

#[test]
fn import_legacy_targets_skips_invalid_watcher_path() {
    let paths = temp_app_paths();
    let mut config = AppConfig::default();
    config.legacy_watcher_script_path = "/definitely/missing/watcher.sh".to_owned();
    let mut app = ChatbotAutoApp::new(config, Arc::new(paths));

    app.import_legacy_targets();

    assert!(app.import_preview.is_none());
    let last_log = app.logs.last().expect("import failure should be logged");
    assert!(last_log.contains("legacy watcher import skipped"));
    assert!(last_log.contains("does not exist"));
    let result = app
        .config
        .last_legacy_import_result
        .as_ref()
        .expect("last import result should be recorded");
    assert_eq!(result.outcome, "skipped");
    assert_eq!(result.processed, 0);
    assert!(result.detail.contains("does not exist"));
    assert_eq!(app.config.legacy_import_history.len(), 1);
}

#[test]
fn apply_import_preview_records_last_import_result() {
    let paths = temp_app_paths();
    let mut app = ChatbotAutoApp::new(AppConfig::default(), Arc::new(paths));
    app.import_preview = Some(build_import_preview(
        &[],
        vec![TargetConfig {
            name: "chatbot-auto".to_owned(),
            provider: "codex".to_owned(),
            data_dir: "/tmp/codex".into(),
            continue_text: "continue".to_owned(),
            ..TargetConfig::default()
        }],
        "/tmp/watcher.sh".to_owned(),
    ));

    app.apply_import_preview();

    let result = app
        .config
        .last_legacy_import_result
        .as_ref()
        .expect("last import result should be recorded");
    assert_eq!(result.outcome, "applied");
    assert_eq!(result.source_path, "/tmp/watcher.sh");
    assert_eq!(result.processed, 1);
    assert_eq!(result.added, 1);
    assert_eq!(result.updated, 0);
    assert_eq!(result.unchanged, 0);
    assert_eq!(app.config.legacy_import_history.len(), 1);
}
