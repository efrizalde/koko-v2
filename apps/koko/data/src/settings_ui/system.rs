//! Background/storage/about section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    BackgroundField, Json, SettingsCtx, SettingsOption, SettingsRow, SettingsSection, SettingsUi,
    StoragePhase, SwitchState, background_path, format_bytes, json, json_str, json_u64, note_row,
    on_this_computer, storage_category, switch_row,
};

impl SettingsUi {
    pub(super) fn background_sections(&self) -> Vec<SettingsSection> {
        let doc = self.doc();
        let background = &doc.background;
        let empty = json!({});
        let activity = self.activity.as_ref().unwrap_or(&empty);
        let counter = |id: &str, title: &str, key: &str| {
            let mut row = note_row(id, title, "");
            row.value = json_u64(activity, key).to_string();
            row
        };
        let mut rows = vec![
            counter("activity-agents", "Agents running", "agents_running"),
            counter("activity-idle", "Idle, kept warm", "idle_kept_warm"),
            counter("activity-shells", "Shells open", "shells_open"),
            counter("activity-clients", "Clients connected", "clients_connected"),
            note_row(
                "background-note",
                "",
                "Running and approval-bound threads are never released.",
            ),
        ];
        if !self.activity_problem.is_empty() {
            rows.push(note_row(
                "background-activity-error",
                &self.activity_problem,
                "",
            ));
        }
        let number = |field: BackgroundField, title: &str, description: &str, value: u32| {
            let path = background_path(field);
            let mut row = SettingsRow::new(
                &format!("background-{path}"),
                &format!("settings-{}", path.replace('.', "-")),
                title,
                "number",
            )
            .desc(description)
            .at_path(path);
            row.number = f64::from(value);
            row.unit = field.unit().to_string();
            row.step = f64::from(field.step());
            row.min = 0.0;
            row.value = field.value_label(value);
            row
        };
        rows.push(number(
            BackgroundField::SessionIdle,
            "Release idle agents after",
            "Closes a quiet thread\u{2019}s agent. The next message starts it again.",
            background.session_idle_minutes,
        ));
        rows.push(number(
            BackgroundField::MaxIdleSessions,
            "Keep idle agents warm",
            "Past this many, the least recently used one is released first.",
            background.max_idle_sessions,
        ));
        rows.push(number(
            BackgroundField::TerminalIdle,
            "Close unattended shells after",
            "Only shells with no tab open and nothing running.",
            background.terminal_idle_minutes,
        ));
        rows.push(number(
            BackgroundField::DaemonIdleExit,
            "Exit the daemon after",
            "Once nothing needs it. Keep this off if you use the CLI or remote access.",
            background.daemon_idle_exit_minutes,
        ));
        rows.push(switch_row(
            "background-save-power",
            "settings-save-power",
            "Save power on battery",
            "Releases idle agents after a minute and holds harness updates until you plug in.",
            "background.save_power_on_battery",
            if background.save_power_on_battery {
                SwitchState::On
            } else {
                SwitchState::Off
            },
        ));
        vec![SettingsSection::new("background", "Background", rows)]
    }

    pub(super) fn storage_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let mut rows = Vec::new();
        match (&self.storage, self.storage_phase) {
            (_, StoragePhase::Loading) => {
                rows.push(note_row("storage-loading", "Reading sizes\u{2026}", ""));
            }
            (None, _) => {
                rows.push(note_row(
                    "storage-problem",
                    "Koko could not read the sizes. Reopen this page to try again.",
                    "",
                ));
            }
            (Some(stats), phase) => {
                let mut database = note_row(
                    "storage-database",
                    "Database",
                    "Threads, their history and settings.",
                );
                database.value = format_bytes(storage_category(stats, "database"));
                rows.push(database);
                let mut images = note_row(
                    "storage-images",
                    "Images and files",
                    "Screenshots, pasted images and documents agents read.",
                );
                images.value = format_bytes(storage_category(stats, "assets"));
                if phase == StoragePhase::Moving {
                    images.status = "Moving images out of the database".to_string();
                    images.test_id = "storage-move-meter".to_string();
                }
                rows.push(images);
                let reclaimable = stats
                    .extra
                    .get("reclaimable_bytes")
                    .and_then(Json::as_u64)
                    .unwrap_or(0);
                let mut reclaim = SettingsRow::new(
                    "storage-reclaim",
                    "storage-reclaim",
                    "Reclaim space",
                    "button",
                )
                .fires("storageReclaim", "");
                match phase {
                    StoragePhase::Moving => {
                        reclaim.description =
                            "Available once images finish moving out of the database. Older threads keep showing their images.".to_string();
                        reclaim.value = "Reclaim space".to_string();
                        reclaim.disabled = true;
                    }
                    StoragePhase::Reclaiming => {
                        reclaim.description =
                            "Compacting the database. You can keep working; new messages may wait a few seconds at the end.".to_string();
                        reclaim.value = "Reclaiming\u{2026}".to_string();
                        reclaim.disabled = true;
                        reclaim.status = format!(
                            "{} of {} written",
                            format_bytes(self.reclaim_progress.0),
                            format_bytes(self.reclaim_progress.1)
                        );
                    }
                    StoragePhase::Done => {
                        reclaim.description = format!("Freed {}.", format_bytes(self.freed_bytes));
                        reclaim.value = "Reclaim space".to_string();
                        reclaim.test_id = "storage-freed".to_string();
                        reclaim.disabled = reclaimable < 32 * 1024 * 1024;
                    }
                    StoragePhase::Failed => {
                        reclaim.description =
                            "Reclaiming stopped before it finished. Your data is unchanged. Try again, and keep Koko open until it\u{2019}s done.".to_string();
                        reclaim.value = "Try again".to_string();
                    }
                    _ => {
                        if reclaimable < 32 * 1024 * 1024 {
                            reclaim.description =
                                "Nothing to reclaim. The database has no unused space.".to_string();
                            reclaim.value = "Reclaim space".to_string();
                            reclaim.disabled = true;
                        } else {
                            reclaim.description = format!(
                                "Compacts the database to free about {}. It takes a few minutes, and you can keep working.",
                                format_bytes(reclaimable)
                            );
                            reclaim.value = "Reclaim space".to_string();
                        }
                    }
                }
                rows.push(reclaim);
            }
        }
        let subtitle = format!(
            "The space Koko\u{2019}s threads and files use {}.",
            on_this_computer(ctx)
        );
        let mut section = SettingsSection::new("storage", "Storage", rows);
        section.accessory = subtitle;
        vec![section]
    }

    pub(super) fn about_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let empty = json!({});
        let info = self.daemon_info.as_ref().unwrap_or(&empty);
        let mut app =
            SettingsRow::new("about-app", "about-app", "Koko", "button").fires("appUpdateRun", "");
        app.value = if self.app_update_busy {
            "Checking\u{2026}".to_string()
        } else {
            "Check for updates".to_string()
        };
        app.description = if self.app_update_status.is_empty() {
            ctx.app_version.clone()
        } else {
            self.app_update_status.clone()
        };
        app.disabled = self.app_update_busy;
        app.test_id = "about-update".to_string();
        let mut track = SettingsRow::new("about-update-track", "about-update-track", "Update track", "segmented")
            .desc("Dev gets new features first and may have rough edges. Stable gets them once they have settled.")
            .at_path("update_track");
        track.value = match doc.update_track {
            koko_protocol::settings::UpdateTrack::Dev => "dev",
            _ => "stable",
        }
        .to_string();
        track.options = vec![
            SettingsOption::new("stable", "Stable"),
            SettingsOption::new("dev", "Dev"),
        ];
        let mut daemon = note_row("about-daemon", "Daemon", "");
        daemon.value = json_str(info, "version");
        daemon.mono = true;
        let mut protocol = note_row("about-protocol", "Protocol", "");
        protocol.value = info
            .get("protocol_version")
            .and_then(Json::as_u64)
            .map_or_else(String::new, |version| version.to_string());
        protocol.mono = true;
        let mut host = note_row("about-host", "Host", "");
        host.value = format!(
            "{} \u{b7} {} {}",
            json_str(info, "hostname"),
            json_str(info, "os"),
            json_str(info, "arch")
        );
        let mut data = note_row("about-data", "Data", "");
        data.value = json_str(info, "data_dir");
        data.mono = true;
        let mut rows = vec![app, track, daemon, protocol, host, data];
        if !self.daemon_info_problem.is_empty() {
            let mut problem = note_row("about-info-problem", &self.daemon_info_problem, "");
            problem.test_id = "about-info-problem".to_string();
            rows.push(problem);
        }
        // Beside loaded info too: gated on no info, a
        // refused update check was silent and the stale
        // available version read current.
        if !self.daemon_update_problem.is_empty() {
            let mut problem = note_row("about-problem", &self.daemon_update_problem, "");
            problem.test_id = "about-problem".to_string();
            rows.push(problem);
        }
        let mut cli = SettingsRow::new("about-cli", "about-cli", "Terminal command", "button")
            .desc(if self.cli_status.is_empty() {
                "Checking\u{2026}"
            } else {
                self.cli_status.as_str()
            })
            .fires("cliInstall", "");
        cli.value = if self.cli_busy {
            "Installing\u{2026}"
        } else {
            "Install"
        }
        .to_string();
        cli.disabled = self.cli_busy;
        cli.test_id = "cli-install".to_string();
        vec![
            SettingsSection::new("about", "About", rows),
            SettingsSection::new("command-line", "Command line", vec![cli]),
        ]
    }
}
