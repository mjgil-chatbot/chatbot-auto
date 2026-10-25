use super::*;
use crate::test_support::Fixture;

#[test]
fn defaults_normalization_corruption_and_atomic_failure_preserve_previous_file() {
    let f = Fixture::new();
    let paths = f.paths();
    let config = load_or_default(&paths).unwrap();
    assert!(config.targets.is_empty());
    let original = fs::read(&paths.config_path).unwrap();
    let mut edited = config.clone();
    edited.targets.push(TargetConfig {
        provider: "codex".into(),
        current_iteration: 0,
        max_iterations: 0,
        ..TargetConfig::default()
    });
    fs::create_dir(paths.config_path.with_extension("json.tmp")).unwrap();
    assert!(
        save(&paths, &edited)
            .unwrap_err()
            .to_string()
            .contains("failed to write")
    );
    assert_eq!(fs::read(&paths.config_path).unwrap(), original);
    fs::remove_dir(paths.config_path.with_extension("json.tmp")).unwrap();
    save(&paths, &edited).unwrap();
    let loaded = load_or_default(&paths).unwrap();
    assert_eq!(loaded.targets[0].current_iteration, 1);
    assert_eq!(loaded.targets[0].max_iterations, 1);
    assert!(!loaded.targets[0].data_dir.as_os_str().is_empty());
    f.write("config.json", "broken JSON");
    assert!(
        load_or_default(&paths)
            .unwrap_err()
            .to_string()
            .contains("failed to parse")
    );
    assert_eq!(
        fs::read_to_string(&paths.config_path).unwrap(),
        "broken JSON"
    );
    fs::remove_file(&paths.config_path).unwrap();
    fs::create_dir(&paths.config_path).unwrap();
    assert!(
        load_or_default(&paths)
            .unwrap_err()
            .to_string()
            .contains("failed to read")
    );
    assert!(
        save(&paths, &edited)
            .unwrap_err()
            .to_string()
            .contains("failed to move")
    );
}

#[test]
fn log_append_and_io_failure_are_reported() {
    let f = Fixture::new();
    let path = f.0.join("log");
    append_log_line(&path, "first").unwrap();
    append_log_line(&path, "second").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "first\nsecond\n");
    assert!(
        append_log_line(&f.0, "bad")
            .unwrap_err()
            .to_string()
            .contains("failed to open")
    );
    #[cfg(target_os = "linux")]
    assert!(
        append_log_line(Path::new("/dev/full"), "bad")
            .unwrap_err()
            .to_string()
            .contains("failed to append")
    );
}

#[test]
fn normalize_iteration_limits_and_blank_bootstrap_paths() {
    let f = Fixture::new();
    let mut t = TargetConfig {
        current_iteration: 8,
        max_iterations: 2,
        provider: String::new(),
        ..TargetConfig::default()
    };
    normalize_target(&mut t);
    assert_eq!(t.max_iterations, 8);
    assert!(t.data_dir.as_os_str().is_empty());
    assert!(provider_data_dir("  ").is_none());
    assert!(validate_bootstrap_target(&t).is_empty());
    apply_default_doc_paths(&mut t);
    advance_iteration(&mut t);
    assert_eq!(t.current_iteration, 8);
    t.repo_path = f.0.clone();
    t.build_docs_before_continue = true;
    t.build_docs_completed = true;
    t.design_document = f.write("docs/design.md", "fixture").display().to_string();
    t.task_document = f.write("docs/task.md", "fixture").display().to_string();
    assert!(validate_bootstrap_target(&t).is_empty());
    assert_eq!(PreviewExportFormat::Text.label(), "Text");
    assert_eq!(PreviewExportFormat::Markdown.label(), "Markdown");
    assert_eq!(PreviewExportFormat::Json.label(), "JSON");
}

#[test]
fn provider_discovery_ignores_files_and_sorts_directories() {
    let f = Fixture::new();
    for name in [".z-desktop", ".a-desktop", "ignored"] {
        fs::create_dir(f.0.join(name)).unwrap();
    }
    f.write("file-desktop", "fixture");
    let found = discover_provider_data_dirs_under(&f.0);
    assert_eq!(
        found.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        vec!["a", "z"]
    );
    assert!(discover_provider_data_dirs_under(&f.0.join("absent")).is_empty());
    assert!(find_in_path("never-a-real-chatbot-auto-executable").is_none());
    assert!(find_in_path("bash").is_some());
    assert!(find_existing_relative_path(&["Cargo.toml"]).is_some());
    assert!(find_existing_relative_path(&["never-existing-fixture"]).is_none());
    assert!(!search_roots().is_empty());
}

#[test]
fn completion_contract_and_minimal_prompt_shapes() {
    let t = TargetConfig {
        task_document: "task".into(),
        ..TargetConfig::default()
    };
    assert!(build_continue_text("", &t).starts_with("Task document: task"));
    let t = TargetConfig {
        design_document: "design".into(),
        ..TargetConfig::default()
    };
    assert!(build_continue_text("", &t).starts_with("Design document: design"));
    assert!(build_continue_text("", &TargetConfig::default()).starts_with("Always test"));
    let mut contract = String::new();
    append_completion_contract(&mut contract);
    let once = contract.clone();
    append_completion_contract(&mut contract);
    assert_eq!(contract, once);
}
