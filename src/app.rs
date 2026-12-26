use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};

use crate::chatbot_ctl;
use crate::config::{self, AppConfig, AppPaths, TargetConfig};
use crate::engine::{self, EngineAction, EngineEvent, TargetDecision, TargetUpdate};
use crate::session_store::{self, RecentSession};

mod import_preview;
mod ui;
use import_preview::*;

#[derive(Clone, Debug, Default)]
struct TargetRuntimeState {
    session_id: Option<String>,
    worker_running: Option<bool>,
    last_message_role: Option<String>,
    last_message_preview: Option<String>,
    last_decision: String,
    last_checked_at: Option<DateTime<Utc>>,
    last_sent_at: Option<DateTime<Utc>>,
}

pub struct ChatbotAutoApp {
    paths: Arc<AppPaths>,
    config: AppConfig,
    statuses: Vec<TargetRuntimeState>,
    logs: Vec<String>,
    selected_target: Option<usize>,
    last_poll: Instant,
    engine_receiver: Option<Receiver<EngineEvent>>,
    engine_running: bool,
    engine_handle: Option<thread::JoinHandle<()>>,
    status_message: String,
    provider_data_dirs: Vec<ProviderDataDir>,
    last_saved_config_snapshot: String,
    import_preview: Option<ImportPreview>,
    import_preview_filter: ImportPreviewFilter,
    import_preview_sort: ImportPreviewSort,
    import_preview_search: String,
    #[allow(dead_code)]
    import_history_expanded: bool,
    preview_focused_target: Option<usize>,
}

#[derive(Clone, Debug)]
struct ProviderDataDir {
    provider: String,
    path: std::path::PathBuf,
}

impl ChatbotAutoApp {
    pub fn new(config: AppConfig, paths: Arc<AppPaths>) -> Self {
        let last_saved_config_snapshot = config_snapshot(&config);
        let mut app = Self {
            paths,
            statuses: Vec::new(),
            config,
            logs: Vec::new(),
            selected_target: None,
            last_poll: Instant::now(),
            engine_receiver: None,
            engine_running: false,
            engine_handle: None,
            status_message: String::new(),
            provider_data_dirs: discover_provider_data_dirs(),
            last_saved_config_snapshot,
            import_preview: None,
            import_preview_filter: ImportPreviewFilter::All,
            import_preview_sort: ImportPreviewSort::KindThenName,
            import_preview_search: String::new(),
            import_history_expanded: false,
            preview_focused_target: None,
        };
        app.sync_statuses();
        app.refresh_ctl_health();
        app
    }

    fn sync_statuses(&mut self) {
        while self.statuses.len() < self.config.targets.len() {
            self.statuses.push(TargetRuntimeState::default());
        }
        self.statuses.truncate(self.config.targets.len());
        if self.selected_target.is_none() && !self.config.targets.is_empty() {
            self.selected_target = Some(0);
        }
        if matches!(self.selected_target, Some(index) if index >= self.config.targets.len()) {
            self.selected_target = self.config.targets.len().checked_sub(1);
        }
    }

    fn refresh_ctl_health(&mut self) {
        self.status_message = match chatbot_ctl::health_check(&self.config.chatbot_ctl_path) {
            Ok(()) => format!(
                "chatbot-ctl ready: {}",
                self.config.chatbot_ctl_path.display()
            ),
            Err(error) => format!("chatbot-ctl error: {error}"),
        };
    }

    fn run_engine(&mut self, action: EngineAction) {
        if self.engine_running {
            self.logs.push(format!(
                "{} engine run skipped: already running",
                timestamp_now()
            ));
            return;
        }

        self.engine_running = true;
        let (sender, receiver) = mpsc::channel();
        let config = normalized_config_clone(&mut self.config);
        let last_sent_at = self
            .statuses
            .iter()
            .map(|status| status.last_sent_at)
            .collect();
        self.engine_handle = Some(thread::spawn(move || {
            engine::run(action, config, last_sent_at, sender)
        }));
        self.engine_receiver = Some(receiver);
    }

    fn drain_engine_events(&mut self) {
        let mut finished = false;
        let mut pending = Vec::new();

        if let Some(receiver) = &self.engine_receiver {
            while let Ok(event) = receiver.try_recv() {
                pending.push(event);
            }
        }

        for event in pending {
            match event {
                EngineEvent::Log(line) => {
                    if let Err(error) = config::append_log_line(&self.paths.log_path, &line) {
                        self.logs
                            .push(format!("{} failed to write log: {error}", timestamp_now()));
                    }
                    self.logs.push(line);
                    if self.logs.len() > 500 {
                        let drain = self.logs.len() - 500;
                        self.logs.drain(0..drain);
                    }
                }
                EngineEvent::TargetUpdated(update) => self.apply_update(update),
                EngineEvent::Finished => finished = true,
            }
        }

        if finished {
            if let Some(handle) = self.engine_handle.take() {
                if handle.join().is_err() {
                    self.logs.push("engine thread panicked".to_owned());
                }
            }
            self.engine_running = false;
            self.engine_receiver = None;
        }
    }

    fn apply_update(&mut self, update: TargetUpdate) {
        let build_docs_completed = update.build_docs_completed;
        let target_override = update.target_override;
        let Some(state) = self.statuses.get_mut(update.index) else {
            return;
        };

        state.session_id = update.session_id;
        state.worker_running = update.worker_running;
        state.last_message_role = update.last_message_role;
        state.last_message_preview = update.last_message_preview;
        state.last_checked_at = Some(update.checked_at);
        state.last_decision = match update.decision {
            TargetDecision::Sent => {
                state.last_sent_at = Some(update.checked_at);
                "sent continue".to_owned()
            }
            TargetDecision::Skipped(reason) => reason,
            TargetDecision::Error(error) => format!("error: {error}"),
        };

        if let Some(completed) = build_docs_completed
            && let Some(target) = self.config.targets.get_mut(update.index)
        {
            target.build_docs_completed = completed;
        }
        if let Some(target_override) = target_override
            && let Some(target) = self.config.targets.get_mut(update.index)
        {
            *target = target_override;
        }
    }

    fn maybe_run_poll(&mut self) {
        if !self.config.automation_enabled || self.engine_running {
            return;
        }

        let interval = Duration::from_secs(self.config.poll_interval_seconds.max(5));
        if self.last_poll.elapsed() >= interval {
            self.last_poll = Instant::now();
            self.run_engine(EngineAction::CheckAll);
        }
    }

    fn add_target(&mut self) {
        self.config.targets.push(TargetConfig::default());
        self.sync_statuses();
        self.selected_target = self.config.targets.len().checked_sub(1);
    }

    fn delete_selected_target(&mut self) {
        let Some(index) = self.selected_target else {
            return;
        };
        if index < self.config.targets.len() {
            self.config.targets.remove(index);
            self.sync_statuses();
        }
    }

    fn persist_config_if_needed(&mut self) {
        normalized_config_in_place(&mut self.config);
        let snapshot = config_snapshot(&self.config);
        if snapshot == self.last_saved_config_snapshot {
            return;
        }

        match config::save(self.paths.as_ref(), &self.config) {
            Ok(()) => self.last_saved_config_snapshot = snapshot,
            Err(error) => self.logs.push(format!(
                "{} failed to autosave config: {error}",
                timestamp_now()
            )),
        }
    }
}

fn format_timestamp(timestamp: DateTime<Utc>) -> String {
    timestamp
        .with_timezone(&Local)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

fn timestamp_now() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn blank_to_dash(value: &str) -> &str {
    if value.is_empty() { "-" } else { value }
}

fn provider_path<'a>(
    provider_data_dirs: &'a [ProviderDataDir],
    provider: &str,
) -> Option<&'a std::path::Path> {
    provider_data_dirs
        .iter()
        .find(|option| option.provider == provider)
        .map(|option| option.path.as_path())
}

fn recent_sessions_for_provider(
    provider_data_dirs: &[ProviderDataDir],
    provider: &str,
) -> Vec<RecentSession> {
    let Some(data_dir) = provider_path(provider_data_dirs, provider) else {
        return Vec::new();
    };
    let sessions_json_path = data_dir.join("sessions.json");
    match session_store::recent_sessions(&sessions_json_path, 10) {
        Ok(sessions) => sessions,
        Err(error) => {
            // A missing sessions file is normal for an unused provider; a
            // corrupt one is surfaced in the log instead of silently
            // pretending there are no sessions.
            if sessions_json_path.exists() {
                let _ = config::append_log_line(
                    &data_dir.join("chatbot-auto.log"),
                    &format!("failed to load recent sessions: {error:#}"),
                );
            }
            Vec::new()
        }
    }
}

fn apply_session_selection(
    target: &mut TargetConfig,
    provider_data_dirs: &[ProviderDataDir],
    session: &RecentSession,
) {
    target.name = session.name.clone();
    target.build_docs_completed = false;

    let Some(data_dir) = provider_path(provider_data_dirs, &target.provider) else {
        return;
    };
    target.data_dir = data_dir.to_path_buf();

    let session_path = data_dir
        .join("sessions")
        .join(format!("{}.json", session.id));
    if let Ok(Some(launched_from)) = session_store::load_launched_from(&session_path) {
        let repo_path = std::path::PathBuf::from(launched_from);
        if target.repo_path != repo_path {
            target.repo_path = repo_path;
            if target.build_docs_before_continue {
                config::apply_default_doc_paths(target);
            }
        } else if target.build_docs_before_continue
            && (target.design_document.is_empty() || target.task_document.is_empty())
        {
            config::apply_default_doc_paths(target);
        }
    }
}

fn discover_provider_data_dirs() -> Vec<ProviderDataDir> {
    config::discover_provider_data_dirs()
        .into_iter()
        .map(|(provider, path)| ProviderDataDir { provider, path })
        .collect()
}

fn config_snapshot(config: &AppConfig) -> String {
    serde_json::to_string(config).unwrap_or_default()
}

fn normalized_config_in_place(config: &mut AppConfig) {
    config::normalize_config(config);
}

fn normalized_config_clone(config: &mut AppConfig) -> AppConfig {
    normalized_config_in_place(config);
    config.clone()
}

fn target_list_label(provider: &str, name: &str, focused_from_preview: bool) -> String {
    let mut label = format!("{provider} / {name}");
    if focused_from_preview {
        label.push_str(" [focused]");
    }
    label
}

fn build_docs_paths_changed(
    design_document_changed: bool,
    task_document_changed: bool,
    previous_design_document: &str,
    current_design_document: &str,
    previous_task_document: &str,
    current_task_document: &str,
) -> bool {
    (design_document_changed && previous_design_document != current_design_document)
        || (task_document_changed && previous_task_document != current_task_document)
}

fn reset_bootstrap_completion_for_targets(targets: &mut [TargetConfig]) {
    for target in targets {
        if target.build_docs_before_continue {
            target.build_docs_completed = false;
        }
    }
}

#[cfg(test)]
mod core_tests;
#[cfg(test)]
mod import_preview_tests;

#[cfg(test)]
use crate::config::LegacyImportResult;
