//! This-computer section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    Json, SettingsCtx, SettingsOption, SettingsRow, SettingsSection, SettingsUi, button_row, json,
    json_bool, json_str, json_switch, note_row, select_row, switch_row,
};

impl SettingsUi {
    pub(super) fn computer_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let empty = json!({});
        let computer = doc.extra.get("computer_use").unwrap_or(&empty);
        let status = self.computer.as_ref().unwrap_or(&empty);
        if self.computer.is_some() && !json_bool(status, "supported") {
            return vec![SettingsSection::new(
                "computer",
                "Computer use",
                vec![note_row(
                    "computer-unsupported",
                    "Not available here",
                    "Computer use is not supported on this operating system yet.",
                )],
            )];
        }
        let where_text = if ctx.local_daemon {
            "this computer"
        } else {
            &ctx.machine_name
        };
        let mut access_rows = Vec::new();
        // The problem renders over a loaded status too:
        // gated on no cache, a refused refresh (or note
        // save) over loaded rows was silent.
        if self.computer.is_none() && self.computer_problem.is_empty() {
            access_rows.push(note_row(
                "computer-loading",
                "Checking computer use\u{2026}",
                "",
            ));
        } else if !self.computer_problem.is_empty() {
            let mut problem = note_row("computer-problem", &self.computer_problem, "");
            problem.test_id = "computer-problem".to_string();
            access_rows.push(problem);
        }
        access_rows.push(switch_row(
            "computer-enabled",
            "computer-enabled",
            &format!("Let agents use apps on {where_text}"),
            "Agents can read an app\u{2019}s window and click and type in it. You approve each app the first time a conversation uses it.",
            "computer_use.enabled",
            json_switch(computer, "enabled"),
        ));
        access_rows.push(select_row(
            "computer-foreground",
            "computer-foreground",
            "Your cursor and keyboard",
            "Agents work in the background and leave your cursor alone. When a step needs the real cursor, or you ask to watch, they can ask to take over for that app.",
            "computer_use.foreground",
            computer.get("foreground").and_then(Json::as_str).unwrap_or("ask"),
            vec![
                SettingsOption::new("ask", "Ask first"),
                SettingsOption::new("never", "Never"),
            ],
        ));
        if json_str(status, "driver") == "cua_driver" {
            access_rows.push(switch_row(
                "computer-cursor",
                "computer-cursor",
                "Show the agent\u{2019}s cursor",
                "Draws a second cursor on screen where agents click. CuaDriver can use over a gigabyte of memory while it\u{2019}s on. The preview in each chat shows every step either way.",
                "computer_use.show_cursor",
                json_switch(computer, "show_cursor"),
            ));
        }
        access_rows.push(note_row(
            "computer-ask-info",
            "When agents ask first",
            "This follows each chat\u{2019}s permission mode. Full access never asks. Approve for me asks only before using your cursor. Other modes ask once per app, unless you allow it below.",
        ));
        let allowed: Vec<String> = computer
            .get("allowed_apps")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|entry| entry.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if allowed.is_empty() {
            access_rows.push(note_row(
                "computer-allowed-empty",
                "Apps allowed without asking",
                "None yet. Choose \u{201c}Always allow\u{201d} when an agent asks to use an app.",
            ));
        } else {
            for app in &allowed {
                let mut row = SettingsRow::new(
                    &format!("computer-allowed-{app}"),
                    &format!("computer-allowed-chip-{app}"),
                    app,
                    "button",
                )
                .desc(&format!("Stop allowing {app}"))
                .fires("computerAllowedRemove", app);
                row.value = "Remove".to_string();
                access_rows.push(row);
            }
        }

        let mut setup_rows = Vec::new();
        let drivers: Vec<String> = status
            .get("drivers")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|entry| entry.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if drivers.len() > 1 {
            setup_rows.push(select_row(
                "computer-driver",
                "computer-driver",
                "Driver",
                "",
                "computer_use.driver",
                computer
                    .get("driver")
                    .and_then(Json::as_str)
                    .unwrap_or("cua_driver"),
                drivers
                    .iter()
                    .map(|driver| SettingsOption::new(driver, driver))
                    .collect(),
            ));
        }
        let holder = json_str(status, "permission_holder");
        let holder = if holder.is_empty() {
            "Koko"
        } else {
            holder.as_str()
        };
        if json_str(status, "os") == "macos" {
            for (id, title, description, granted) in [
                (
                    "accessibility",
                    "Accessibility",
                    format!("Lets {holder} read app windows and click and type in them."),
                    json_bool(status, "accessibility"),
                ),
                (
                    "screen-recording",
                    "Screen Recording",
                    format!("Lets {holder} take screenshots of app windows."),
                    json_bool(status, "screen_recording"),
                ),
            ] {
                let mut row = button_row(
                    &format!("computer-{id}"),
                    &format!("computer-{id}"),
                    title,
                    &description,
                    if granted { "OK" } else { "Needs attention" },
                    "computerSetup",
                    id,
                );
                row.flag = granted;
                setup_rows.push(row);
            }
            setup_rows.push(button_row(
                "computer-grant",
                "computer-grant",
                "Grant access",
                &format!("{holder} asks macOS for both permissions. This page updates when they\u{2019}re on."),
                "Grant access",
                "computerSetup",
                "grant",
            ));
        } else if json_str(status, "os") == "linux" {
            setup_rows.push(note_row(
                "computer-display",
                "Display session",
                &json_str(status, "display_session"),
            ));
        }
        if !json_bool(computer, "enabled") {
            setup_rows.push(note_row(
                "computer-setup-hint",
                "",
                &format!("Turn on computer use to check {holder}\u{2019}s permissions."),
            ));
        }
        setup_rows.push(button_row(
            "computer-install",
            "computer-install",
            "Driver setup",
            "",
            if json_bool(status, "installing") {
                "Installing\u{2026}"
            } else {
                "Set up"
            },
            "computerSetup",
            "install",
        ));

        let mut note_rows = vec![note_row(
            "computer-notes-intro",
            "",
            "When an app needs a non-obvious approach, agents note what worked. A later conversation sees an app\u{2019}s notes the first time it uses that app.",
        )];
        if !self.computer_notes_problem.is_empty() {
            note_rows.push(note_row(
                "computer-notes-problem",
                &self.computer_notes_problem,
                "",
            ));
        }
        if self.computer_notes.is_empty() {
            note_rows.push(note_row("computer-notes-empty", "No notes yet.", ""));
        }
        for note in &self.computer_notes {
            let id = json_str(note, "id");
            let app = json_str(note, "app");
            let mut row = SettingsRow::new(
                &format!("computer-note-{id}"),
                &format!("computer-note-edit-{id}"),
                &app,
                "button",
            )
            .desc(&json_str(note, "text"))
            .fires("computerNoteEdit", &id);
            row.value = "Edit".to_string();
            note_rows.push(row);
            if self.note_edit == id {
                let mut editor = SettingsRow::new(
                    "computer-note-text",
                    "computer-note-text",
                    &format!("Notes on {app}"),
                    "text",
                )
                .fires("computerNoteText", &id);
                editor.value = self.note_text.clone();
                note_rows.push(editor);
                note_rows.push(button_row(
                    "computer-note-save",
                    "computer-note-save",
                    "Save notes",
                    "",
                    "Save notes",
                    "computerNoteSave",
                    &id,
                ));
            }
            let mut delete = button_row(
                &format!("computer-note-delete-{id}"),
                &format!("computer-note-delete-{id}"),
                "Delete",
                "",
                "Delete",
                "computerNoteDelete",
                &id,
            );
            delete.danger = true;
            note_rows.push(delete);
        }
        vec![
            SettingsSection::new("computer-access", "Access", access_rows),
            SettingsSection::new("computer-setup", "Setup", setup_rows),
            SettingsSection::new("computer-notes", "App notes", note_rows),
        ]
    }
}
