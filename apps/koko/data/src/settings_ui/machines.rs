//! Machines/devices/pairing section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    AccessToken, Json, PrivacyMask, SettingsCtx, SettingsOption, SettingsRow, SettingsSection,
    SettingsUi, SwitchState, button_row, json, json_bool, json_str, json_switch, note_row,
    switch_row, tailscale_hint, tailscale_mode_caption,
};

impl SettingsUi {
    pub(super) fn machines_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let empty = json!({});
        let network = doc.extra.get("network").unwrap_or(&empty);
        let status = self.network_status.as_ref().unwrap_or(&empty);
        let mut sections = Vec::new();

        let mut machine_rows = Vec::new();
        // Problem lines render over the loaded list too:
        // gated on no cache, a refused rename/pause/remove
        // over loaded rows was silent. Each read's problem
        // is its own slot, so none clears another's.
        if self.network_status.is_none()
            && self.machines_problem.is_empty()
            && self.network_view_problem.is_empty()
        {
            machine_rows.push(note_row(
                "machines-loading",
                "Looking for machines\u{2026}",
                "",
            ));
        }
        if !self.machines_problem.is_empty() {
            machine_rows.push(note_row("machines-problem", &self.machines_problem, ""));
        }
        if !self.network_view_problem.is_empty() {
            machine_rows.push(note_row(
                "machines-view-problem",
                &self.network_view_problem,
                "",
            ));
        }
        let members: Vec<&Json> = status
            .get("members")
            .and_then(Json::as_array)
            .map(|list| list.iter().collect())
            .unwrap_or_default();
        for member in &members {
            let id = json_str(member, "machine_id");
            let name = json_str(member, "name");
            let is_self = json_bool(member, "is_self");
            let specs = format!(
                "{} \u{b7} {}",
                json_str(member, "os"),
                member
                    .get("version")
                    .and_then(Json::as_str)
                    .map_or_else(String::new, |version| format!("Version {version}"))
            );
            let mut row = SettingsRow::new(
                &format!("machine-{id}"),
                &format!("machine-{id}"),
                &name,
                "machine",
            )
            .desc(&specs)
            .fires("machineRename", &id);
            row.flag = is_self;
            row.status = json_str(member, "status");
            if is_self {
                row.description = format!("This computer \u{b7} {specs}");
            }
            machine_rows.push(row);
            if !is_self {
                let paused = json_bool(member, "paused");
                machine_rows.push(button_row(
                    &format!("machine-pause-{id}"),
                    &format!("machine-pause-{id}"),
                    if paused { "Resume" } else { "Pause" },
                    "",
                    if paused { "Resume" } else { "Pause" },
                    "machinePause",
                    &id,
                ));
                let mut remove = button_row(
                    &format!("machine-remove-{id}"),
                    &format!("machine-remove-{id}"),
                    "Remove",
                    "",
                    "Remove",
                    "machineRemoveOpen",
                    &id,
                );
                remove.danger = true;
                machine_rows.push(remove);
            }
        }
        if members.len() <= 1 && self.network_status.is_some() {
            machine_rows.push(note_row(
                "machines-single",
                "This is your only machine. Machines on your Tailscale network show up below, and you can add one with a code.",
                "",
            ));
        }
        sections.push(SettingsSection::new("machines", "Machines", machine_rows));

        let enabled = json_bool(status, "enabled") || json_bool(network, "enabled");
        let mut network_rows = Vec::new();
        if !enabled {
            let mut off = SettingsRow::new(
                "machines-off",
                "machines-off",
                "Your network is off",
                "note",
            )
            .desc("Turn it on so your machines can find each other.");
            off.value = "Turn on".to_string();
            network_rows.push(off);
            network_rows.push(button_row(
                "machines-turn-on",
                "machines-turn-on",
                "Turn on",
                "",
                "Turn on",
                "machinesEnabled",
                "true",
            ));
            network_rows.push(button_row(
                "machines-tailscale",
                "machines-tailscale",
                "Get Tailscale",
                "",
                "Get Tailscale",
                "machinesTailscale",
                "",
            ));
        } else {
            let mut enabled_row = switch_row(
                "machines-enabled",
                "machines-enabled",
                "Let your machines find each other",
                "Machines signed in to the same Tailscale account join without a code. Turn this off to leave the network and keep your machines separate.",
                "network.enabled",
                SwitchState::On,
            );
            enabled_row.action = "machinesEnabled".to_string();
            network_rows.push(enabled_row);
            network_rows.push(switch_row(
                "machines-keep-network-data",
                "machines-keep-network-data",
                "Keep network data",
                "Keep cached project and thread lists from your other machines on this computer.",
                "network.keep_network_data",
                if network
                    .get("keep_network_data")
                    .and_then(Json::as_bool)
                    .unwrap_or(true)
                {
                    SwitchState::On
                } else {
                    SwitchState::Off
                },
            ));
            let mut doctor = button_row(
                "machines-doctor",
                "machines-doctor",
                "Check the network",
                "Looks at Tailscale, the pairing and each machine, and says what to fix.",
                if self.doctor_busy {
                    "Checking\u{2026}"
                } else {
                    "Run check"
                },
                "machineDoctor",
                "",
            );
            doctor.disabled = self.doctor_busy;
            network_rows.push(doctor);
            if !self.doctor_problem.is_empty() {
                network_rows.push(note_row(
                    "machines-doctor-problem",
                    &self.doctor_problem,
                    "",
                ));
            }
            for check in &self.doctor_results {
                network_rows.push(note_row(
                    &format!("doctor-{}", json_str(check, "id")),
                    &json_str(check, "title"),
                    &json_str(check, "detail"),
                ));
            }
        }
        let mut network_section =
            SettingsSection::new("your-network", "Your network", network_rows);
        network_section.accessory = "What is this?".to_string();
        network_section.accessory_test_id = "machines-intro".to_string();
        network_section.accessory_action = "machinesIntro".to_string();
        sections.push(network_section);

        sections.push(SettingsSection::new(
            "this-machine",
            "This machine",
            vec![switch_row(
                "machines-clipboard-auto",
                "machines-clipboard-auto",
                "Share clipboard automatically",
                "Copies you make here appear on your other machines that also turned this on. Anything that looks like a password or a key is never shared.",
                "network.clipboard_auto",
                json_switch(network, "clipboard_auto"),
            )],
        ));

        let found: Vec<&Json> = status
            .get("found")
            .and_then(Json::as_array)
            .map(|list| list.iter().collect())
            .unwrap_or_default();
        let mut found_rows = Vec::new();
        let tailscale = status
            .get("tailscale")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if !json_bool(&tailscale, "installed") && self.network_status.is_some() {
            found_rows.push(note_row(
                "found-no-tailscale",
                "Tailscale isn\u{2019}t installed on this computer, so other machines can\u{2019}t be found. Add one with a code instead.",
                "",
            ));
        } else if !json_bool(&tailscale, "running") && self.network_status.is_some() {
            found_rows.push(note_row(
                "found-tailscale-off",
                "Tailscale isn\u{2019}t running. Start it to find your other machines.",
                "",
            ));
        }
        for entry in &found {
            let id = json_str(entry, "found_id");
            let detail = format!(
                "{} \u{b7} {}",
                json_str(entry, "os"),
                entry
                    .get("version")
                    .and_then(Json::as_str)
                    .map_or_else(|| "Running Koko".to_string(), |v| format!("Version {v}"))
            );
            found_rows.push(button_row(
                &format!("found-{id}"),
                &format!("found-{id}"),
                &json_str(entry, "name"),
                &detail,
                if json_bool(entry, "mergeable") {
                    "Merge"
                } else {
                    "Add"
                },
                if json_bool(entry, "mergeable") {
                    "machineMergeFound"
                } else {
                    "machineAddFound"
                },
                &id,
            ));
        }
        sections.push(SettingsSection::new(
            "found",
            "Found on your tailnet",
            found_rows,
        ));

        let mut code_rows = Vec::new();
        let mut code_field = SettingsRow::new("machines-code", "machines-code", "Code", "text")
            .desc("On the other machine, choose Show a code for this machine (or run koko machines code), then enter the code and its address here.")
            .fires("machineJoinField", "code");
        code_field.value = self.join_code.clone();
        code_rows.push(code_field);
        let mut address_field =
            SettingsRow::new("machines-address", "machines-address", "Address", "text")
                .fires("machineJoinField", "address");
        address_field.value = self.join_address.clone();
        code_rows.push(address_field);
        let mut add = button_row(
            "machines-add",
            "machines-add",
            "Add a machine",
            "",
            "Add",
            "machineJoin",
            "",
        );
        add.disabled = self.machine_join_busy;
        code_rows.push(add);
        code_rows.push(button_row(
            "machines-add-ssh",
            "machines-add-ssh",
            "Add over SSH or an address",
            "For a machine that is not on your Tailscale network, or one that runs an older Koko. Koko can install and start the daemon there over SSH.",
            "Add a machine",
            "machineAddSsh",
            "",
        ));
        if !self.machine_code_problem.is_empty() {
            code_rows.push(note_row(
                "machines-code-problem",
                &self.machine_code_problem,
                "",
            ));
        }
        code_rows.push(button_row(
            "machines-show-code",
            "machines-show-code",
            "Show a code for this machine",
            "Another machine of yours enters it to add this one.",
            "Show a code",
            "machineShowCode",
            "",
        ));
        if !self.machine_code.is_empty() {
            let address = if self.machine_code_endpoints.is_empty() {
                "No reachable address yet.".to_string()
            } else {
                format!("Address: {}", self.machine_code_endpoints.join(", "))
            };
            let mut shown = note_row("machines-shown-code", &self.machine_code, &address);
            shown.test_id = "machines-shown-code".to_string();
            shown.status = "The code works for ten minutes.".to_string();
            shown.mono = true;
            code_rows.push(shown);
        }
        let mut reachable = switch_row(
            "machines-keep-reachable",
            "machines-keep-reachable",
            "Keep this machine reachable when Koko is closed",
            "",
            "network.keep_reachable",
            json_switch(status, "keep_reachable"),
        );
        reachable.action = "machinesKeepReachable".to_string();
        code_rows.push(reachable);
        sections.push(SettingsSection::new(
            "add-by-code",
            "Add by code",
            code_rows,
        ));

        let outbox: Vec<&Json> = status
            .get("outbox")
            .and_then(Json::as_array)
            .map(|list| list.iter().collect())
            .unwrap_or_default();
        if !outbox.is_empty() {
            let mut rows = Vec::new();
            for entry in &outbox {
                let id = json_str(entry, "id");
                rows.push(button_row(
                    &format!("outbox-{id}"),
                    &format!("outbox-copy-{id}"),
                    &json_str(entry, "summary"),
                    "",
                    "Retry",
                    "outboxRetry",
                    &id,
                ));
            }
            let mut section = SettingsSection::new("outbox", "Outbox", rows);
            section.accessory = format!("{} waiting", outbox.len());
            sections.push(section);
        }

        let mut update_rows = vec![switch_row(
            "machines-follow-updates",
            "machines-follow-updates",
            "Keep all machines on the same version",
            "A machine updates itself, once it is idle, when another one runs a newer version. A deb or rpm install shows the command to run instead.",
            "network.follow_updates",
            json_switch(status, "follow_updates"),
        )];
        update_rows[0].action = "machinesFollowUpdates".to_string();
        let mut updates = SettingsSection::new("machine-updates", "Updates", update_rows);
        updates.accessory = "Update all machines".to_string();
        updates.accessory_test_id = "machines-update-all".to_string();
        updates.accessory_action = "machinesUpdateAll".to_string();
        sections.push(updates);
        let _ = ctx;
        sections
    }

    pub(super) fn devices_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let env = if ctx.machine_name.is_empty() {
            "this machine"
        } else {
            &ctx.machine_name
        };
        let mut rows = vec![button_row(
            "paired-devices-open",
            "paired-devices-open",
            "Pair a device",
            "Give a phone access to this machine. When it is in your network, the phone reaches your other machines through it too. You can remove it here at any time.",
            "Pair a device",
            "pairingOpen",
            "",
        )];
        rows[0].disabled = !ctx.connected;
        if self.pairing.open {
            rows.extend(self.pairing_rows(env, ctx.privacy));
        }
        let mut token_rows = Vec::new();
        if !self.tokens_problem.is_empty() {
            token_rows.push(note_row("tokens-problem", &self.tokens_problem, ""));
        }
        if !self.tokens_loaded {
            token_rows.push(note_row(
                "tokens-loading",
                "Loading paired devices\u{2026}",
                "",
            ));
        } else {
            let visible: Vec<&AccessToken> = self
                .tokens
                .iter()
                .filter(|token| token.label != "bootstrap")
                .collect();
            if visible.is_empty() {
                token_rows.push(note_row(
                    "tokens-empty",
                    "Create an invitation, then open it on the device you want to connect.",
                    "",
                ));
            } else {
                let mut revoke_all = button_row(
                    "revoke-all",
                    "revoke-all",
                    "Revoke all",
                    "",
                    "Revoke all",
                    "tokenRevokeAll",
                    "",
                );
                revoke_all.disabled = self.tokens_revoke_all_busy;
                token_rows.push(revoke_all);
            }
            for token in visible {
                let label = if token.label.is_empty() {
                    "Device".to_string()
                } else {
                    token.label.clone()
                };
                let role = token.role.clone().unwrap_or_else(|| "agent".to_string());
                let mut row = SettingsRow::new(
                    &format!("token-{}", token.id),
                    &format!("token-{}", token.id),
                    &format!("{label} \u{b7} {role}"),
                    "device",
                )
                .fires("tokenRevoke", &token.id);
                row.value = if token.revoked {
                    "Revoked"
                } else {
                    "Revoke access"
                }
                .to_string();
                row.disabled = token.revoked;
                row.danger = !token.revoked;
                row.test_id = format!("revoke-{}", token.id);
                token_rows.push(row);
            }
        }
        vec![
            SettingsSection::new("paired-devices", "Paired devices", rows),
            SettingsSection::new("devices-list", "Devices", token_rows),
        ]
    }

    pub(super) fn pairing_rows(&self, env: &str, privacy: PrivacyMask) -> Vec<SettingsRow> {
        let mut rows = Vec::new();
        let empty = json!({});
        let exposure = self.exposure.as_ref().unwrap_or(&empty);
        let mut tailscale_row = switch_row(
            "environment-tailscale",
            "environment-tailscale",
            "Reachable over Tailscale",
            &tailscale_hint(exposure),
            "exposure.tailscale",
            json_switch(exposure, "tailscale"),
        );
        tailscale_row.action = "exposureToggle".to_string();
        rows.push(tailscale_row);
        let mut mode = SettingsRow::new(
            "environment-tailscale-mode",
            "environment-tailscale-mode",
            "Connection mode",
            "segmented",
        )
        .desc(tailscale_mode_caption(exposure))
        .fires("exposureMode", "");
        mode.value = json_str(exposure, "tailscale_mode");
        if mode.value.is_empty() {
            mode.value = "magic_dns_https".to_string();
        }
        mode.options = vec![
            SettingsOption::new("magic_dns_https", "MagicDNS HTTPS"),
            SettingsOption::new("magic_dns_ws", "MagicDNS WS"),
            SettingsOption::new("tailscale_ip_ws", "Tailscale IP"),
        ];
        rows.push(mode);
        if !self.exposure_problem.is_empty() {
            rows.push(note_row(
                "environment-tailscale-error",
                &privacy.display(&self.exposure_problem),
                "",
            ));
        }
        let mut role = SettingsRow::new("pairing-role", "pairing-role", "Access role", "segmented")
            .desc("Agent access can operate threads and invoke their configured tools, but cannot use direct terminal RPCs or administer accounts, the network, or paired devices. This is not OS-level isolation.")
            .fires("pairingRole", "");
        role.value = self.pairing.role.clone();
        role.options = vec![
            SettingsOption::new("viewer", "Viewer"),
            SettingsOption::new("agent", "Agent"),
            SettingsOption::new("operator", "Operator"),
            SettingsOption::new("admin", "Admin"),
        ];
        rows.push(role);
        if matches!(self.pairing.role.as_str(), "operator" | "admin") {
            let suffix = if self.pairing.role == "admin" {
                ", accounts, and network administration"
            } else {
                ""
            };
            let mut elevated = SettingsRow::new(
                "pairing-allow-elevated",
                "pairing-allow-elevated",
                &format!(
                    "I explicitly approve this elevated role. It can access terminal operations{suffix}."
                ),
                "switch",
            )
            .fires("pairingElevated", "");
            elevated.flag = self.pairing.allow_elevated;
            rows.push(elevated);
        }
        let mut expiry =
            SettingsRow::new("pairing-expiry", "pairing-expiry", "Token expiry", "select")
                .fires("pairingExpiry", "");
        expiry.value = self.pairing.expiry_secs.to_string();
        expiry.options = vec![
            SettingsOption::new("0", "No expiry"),
            SettingsOption::new("3600", "1 hour"),
            SettingsOption::new("86400", "24 hours"),
            SettingsOption::new("604800", "7 days"),
            SettingsOption::new("2592000", "30 days"),
        ];
        rows.push(expiry);
        let mut create = button_row(
            "pairing-create",
            "pairing-create",
            &format!("Give another device access to {env}"),
            "",
            if self.pairing.code.is_empty() {
                "Create pairing invitation"
            } else {
                "Create new invitation"
            },
            "pairingCreate",
            "",
        );
        create.disabled = self
            .state_view(&SettingsCtx::default())
            .pairing_create_disabled;
        rows.push(create);
        if !self.pairing.code.is_empty() {
            let mut code = note_row(
                "pairing-code",
                &privacy.display_secret(&self.pairing.code),
                "Scan with the Koko mobile app, or copy the invitation below.",
            );
            code.test_id = "pairing-code".to_string();
            code.mono = true;
            code.status = self.pairing_expiry_hint();
            rows.push(code);
            let mut address = SettingsRow::new(
                "pairing-address",
                "pairing-address",
                "Connection address",
                "text",
            )
            .desc("Enter an address the other device can reach, such as your Tailscale HTTPS address or SSH tunnel address.")
            .fires("pairingAddress", "");
            address.value = self.pairing.address.clone();
            address.mono = true;
            rows.push(address);
            rows.push(button_row(
                "pairing-copy",
                "pairing-copy",
                "Copy invitation",
                "",
                "Copy invitation",
                "pairingCopy",
                "",
            ));
        }
        rows
    }
}
