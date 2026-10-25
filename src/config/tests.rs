use super::*;

#[test]
fn default_target_has_continue_text() {
    let target = TargetConfig::default();
    assert!(target.continue_text.is_empty());
    assert!(target.enabled);
}

#[test]
fn build_continue_text_appends_document_fields() {
    let target = TargetConfig {
        continue_text: "continue now".to_owned(),
        design_document: "/tmp/design.md".to_owned(),
        task_document: "/tmp/tasks.md".to_owned(),
        ..TargetConfig::default()
    };

    let text = build_continue_text("continue", &target);
    assert!(text.contains("continue now"));
    assert!(text.contains("Design document: /tmp/design.md"));
    assert!(text.contains("Task document: /tmp/tasks.md\n\nIf more work remains"));
    assert!(text.contains("Next Steps:"));
}

#[test]
fn build_continue_text_falls_back_to_global_default() {
    let target = TargetConfig::default();
    let text = build_continue_text("continue globally", &target);
    assert!(text.starts_with("continue globally"));
    assert!(text.contains("Next Steps:"));
}

#[test]
fn apply_default_doc_paths_uses_repo_docs_folder() {
    let mut target = TargetConfig {
        repo_path: PathBuf::from("/tmp/repo"),
        ..TargetConfig::default()
    };
    apply_default_doc_paths(&mut target);
    assert_eq!(target.design_document, "/tmp/repo/docs/design.md");
    assert_eq!(target.task_document, "/tmp/repo/docs/task.md");
}

#[test]
fn apply_default_doc_paths_increments_when_default_names_exist() {
    let repo = std::env::temp_dir().join(format!("chatbot-auto-doc-paths-{}", std::process::id()));
    let docs = repo.join("docs");
    std::fs::create_dir_all(&docs).expect("docs dir should be created");
    std::fs::write(docs.join("design.md"), "x").expect("design fixture should be written");
    std::fs::write(docs.join("task.md"), "x").expect("task fixture should be written");

    let mut target = TargetConfig {
        repo_path: repo.clone(),
        ..TargetConfig::default()
    };
    apply_default_doc_paths(&mut target);
    assert_eq!(
        target.design_document,
        repo.join("docs/design-2.md").display().to_string()
    );
    assert_eq!(
        target.task_document,
        repo.join("docs/task-2.md").display().to_string()
    );

    let _ = std::fs::remove_file(docs.join("design.md"));
    let _ = std::fs::remove_file(docs.join("task.md"));
    let _ = std::fs::remove_dir_all(repo);
}

#[test]
fn advance_iteration_moves_to_next_available_pair() {
    let repo = std::env::temp_dir().join(format!(
        "chatbot-auto-advance-doc-paths-{}",
        std::process::id()
    ));
    let docs = repo.join("docs");
    std::fs::create_dir_all(&docs).expect("docs dir should be created");
    std::fs::write(docs.join("design-2.md"), "x").expect("design fixture should be written");
    std::fs::write(docs.join("task-2.md"), "x").expect("task fixture should be written");

    let mut target = TargetConfig {
        repo_path: repo.clone(),
        current_iteration: 1,
        ..TargetConfig::default()
    };
    advance_iteration(&mut target);
    assert_eq!(target.current_iteration, 3);
    assert_eq!(
        target.design_document,
        repo.join("docs/design-3.md").display().to_string()
    );
    assert_eq!(
        target.task_document,
        repo.join("docs/task-3.md").display().to_string()
    );

    let _ = std::fs::remove_file(docs.join("design-2.md"));
    let _ = std::fs::remove_file(docs.join("task-2.md"));
    let _ = std::fs::remove_dir_all(repo);
}

#[test]
fn validate_bootstrap_target_requires_repo_and_doc_paths() {
    let target = TargetConfig {
        build_docs_before_continue: true,
        ..TargetConfig::default()
    };

    let issues = validate_bootstrap_target(&target);
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("repo path is empty"))
    );
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("design document path is empty"))
    );
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("task document path is empty"))
    );
}

#[test]
fn validate_bootstrap_target_flags_paths_outside_repo_docs_and_missing_files() {
    let repo = std::env::temp_dir().join(format!("chatbot-auto-validate-{}", std::process::id()));
    let docs = repo.join("docs");
    std::fs::create_dir_all(&docs).expect("docs dir should be created");

    let target = TargetConfig {
        repo_path: repo.clone(),
        design_document: repo.join("elsewhere/design.md").display().to_string(),
        task_document: docs.join("task.md").display().to_string(),
        build_docs_before_continue: true,
        build_docs_completed: true,
        ..TargetConfig::default()
    };

    let issues = validate_bootstrap_target(&target);
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("outside the repo docs directory"))
    );
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("design document does not exist"))
    );
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("task document does not exist"))
    );

    let _ = std::fs::remove_dir_all(repo);
}

#[test]
fn validate_legacy_watcher_script_path_requires_existing_file() {
    let temp_root = std::env::temp_dir().join(format!(
        "chatbot-auto-watcher-validate-{}",
        std::process::id()
    ));
    let dir_path = temp_root.join("watchers");
    std::fs::create_dir_all(&dir_path).expect("watcher dir should be created");
    let file_path = temp_root.join("watcher.sh");
    std::fs::write(&file_path, "#!/usr/bin/env bash\n").expect("watcher file should exist");

    assert!(
        validate_legacy_watcher_script_path("")
            .iter()
            .any(|issue| issue.contains("path is empty"))
    );
    assert!(
        validate_legacy_watcher_script_path(&temp_root.join("missing.sh").display().to_string())
            .iter()
            .any(|issue| issue.contains("does not exist"))
    );
    assert!(
        validate_legacy_watcher_script_path(&dir_path.display().to_string())
            .iter()
            .any(|issue| issue.contains("not a file"))
    );
    assert!(validate_legacy_watcher_script_path(&file_path.display().to_string()).is_empty());

    let _ = std::fs::remove_file(file_path);
    let _ = std::fs::remove_dir_all(temp_root);
}

#[test]
fn normalize_config_fills_provider_data_dir_and_expands_home() {
    let home = home_dir().expect("home dir should exist");
    let mut config = AppConfig {
        legacy_watcher_script_path: format!(
            "{}/git/bash-snippets/codex-rust-chatbot-continue.sh",
            home.display()
        ),
        targets: vec![TargetConfig {
            provider: "codex".to_owned(),
            data_dir: PathBuf::new(),
            repo_path: PathBuf::from("~/git/demo"),
            design_document: "~/git/demo/docs/design.md".to_owned(),
            task_document: "~/git/demo/docs/task.md".to_owned(),
            ..TargetConfig::default()
        }],
        ..AppConfig::default()
    };

    normalize_config(&mut config);
    let target = &config.targets[0];
    assert_eq!(target.data_dir, home.join(".rust-chatbot/.codex-desktop"));
    assert_eq!(target.repo_path, home.join("git/demo"));
    assert_eq!(
        target.design_document,
        home.join("git/demo/docs/design.md").display().to_string()
    );
    assert_eq!(
        target.task_document,
        home.join("git/demo/docs/task.md").display().to_string()
    );
}

#[test]
fn discover_provider_data_dirs_lists_desktop_dirs_under_root() {
    let temp_root = std::env::temp_dir().join(format!(
        "chatbot-auto-provider-discovery-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos()
    ));
    std::fs::create_dir_all(temp_root.join(".codex-desktop")).expect("codex dir should be created");
    std::fs::create_dir_all(temp_root.join(".minimax-desktop"))
        .expect("minimax dir should be created");
    std::fs::create_dir_all(temp_root.join(".codex")).expect("non-session dir should be created");
    std::fs::write(temp_root.join(".readme"), "ignore").expect("file fixture should exist");

    let discovered = discover_provider_data_dirs_under(&temp_root);

    assert_eq!(
        discovered,
        vec![
            ("codex".to_owned(), temp_root.join(".codex-desktop")),
            ("minimax".to_owned(), temp_root.join(".minimax-desktop")),
        ]
    );

    let _ = std::fs::remove_dir_all(temp_root);
}

#[test]
fn normalize_config_ensures_iteration_bounds() {
    let mut config = AppConfig {
        targets: vec![TargetConfig {
            current_iteration: 0,
            max_iterations: 0,
            ..TargetConfig::default()
        }],
        ..AppConfig::default()
    };

    normalize_config(&mut config);
    let target = &config.targets[0];
    assert_eq!(target.current_iteration, 1);
    assert_eq!(target.max_iterations, 1);
}

#[test]
fn save_and_load_preserve_last_legacy_import_result() {
    let temp_root = std::env::temp_dir().join(format!(
        "chatbot-auto-config-roundtrip-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time should move forward")
            .as_nanos()
    ));
    let config_dir = temp_root.join("config");
    let log_dir = temp_root.join("state");
    std::fs::create_dir_all(&config_dir).expect("config dir should be created");
    std::fs::create_dir_all(&log_dir).expect("log dir should be created");
    let paths = AppPaths {
        config_path: config_dir.join("config.json"),
        log_path: log_dir.join("app.log"),
        config_dir,
        log_dir,
    };
    let config = AppConfig {
        preview_show_stable_ids: true,
        preferred_preview_export_format: PreviewExportFormat::Markdown,
        last_legacy_import_result: Some(LegacyImportResult {
            recorded_at: "2026-05-05 08:00:00".to_owned(),
            source_path: "/tmp/watcher.sh".to_owned(),
            outcome: "applied".to_owned(),
            processed: 3,
            added: 1,
            updated: 1,
            unchanged: 1,
            detail: "import applied".to_owned(),
        }),
        legacy_import_history: vec![
            LegacyImportResult {
                recorded_at: "2026-05-05 08:00:00".to_owned(),
                source_path: "/tmp/watcher.sh".to_owned(),
                outcome: "applied".to_owned(),
                processed: 3,
                added: 1,
                updated: 1,
                unchanged: 1,
                detail: "import applied".to_owned(),
            },
            LegacyImportResult {
                recorded_at: "2026-05-05 07:55:00".to_owned(),
                source_path: "/tmp/old-watcher.sh".to_owned(),
                outcome: "previewed".to_owned(),
                processed: 2,
                added: 1,
                updated: 1,
                unchanged: 0,
                detail: "import preview prepared".to_owned(),
            },
        ],
        ..AppConfig::default()
    };

    save(&paths, &config).expect("config should save");
    let loaded = load_or_default(&paths).expect("config should load");
    assert_eq!(
        loaded.preview_show_stable_ids,
        config.preview_show_stable_ids
    );
    assert_eq!(
        loaded.preferred_preview_export_format,
        config.preferred_preview_export_format
    );
    assert_eq!(
        loaded.last_legacy_import_result,
        config.last_legacy_import_result
    );
    assert_eq!(loaded.legacy_import_history, config.legacy_import_history);

    let _ = std::fs::remove_dir_all(temp_root);
}
