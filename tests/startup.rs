//! Subprocess acceptance of the shipped binary's startup and failure contracts.
#![cfg(target_os = "linux")]
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "chatbot-auto-startup-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_chatbot-auto"));
        command
            .env("HOME", &self.0)
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("XDG_STATE_HOME", self.0.join("state"))
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("XDG_RUNTIME_DIR");
        command
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn malformed_config_exits_without_overwriting_previous_contents() {
    let home = Home::new();
    let config = home.0.join("config/chatbot-auto/config.json");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, "malformed fixture").unwrap();
    let output = home.command().output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("failed to parse"));
    assert_eq!(
        std::fs::read_to_string(config).unwrap(),
        "malformed fixture"
    );
}

#[test]
fn unavailable_display_reports_native_start_error_after_default_config_creation() {
    let home = Home::new();
    let output = home.command().output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("failed to start native app"), "{stderr}");
    let config: serde_json::Value = serde_json::from_slice(
        &std::fs::read(home.0.join("config/chatbot-auto/config.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(config["targets"], serde_json::json!([]));
}

#[test]
fn config_directory_creation_failure_reports_path() {
    for directory in ["config", "data", "state"] {
        let home = Home::new();
        std::fs::write(home.0.join(directory), "blocking fixture").unwrap();
        let output = home.command().output().unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("failed to create"), "{stderr}");
    }
}
