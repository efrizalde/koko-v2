//! Pairing/token/exposure/storage/machine domain mutations.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    Answer, ContractValue, DataError, Json, Koko, StoragePhase, Store, Value, arg_bool_opt,
    arg_str, arg_str_opt, arg_u64, json, json_bool, json_str, methods, shapes,
};

impl Koko {
    pub(super) fn settings_domain_machine_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        match source {
            "pairingOpen" => {
                self.settings_page.pairing.open = true;
                self.settings_fetch_tab(store);
                self.announce();
            }
            "pairingClose" => {
                self.settings_page.pairing.open = false;
                self.announce();
            }
            "pairingRole" => {
                // Only the segmented row's roles exist; a bogus
                // role would ride to the daemon verbatim on
                // create. Changing role also drops the elevated
                // approval: it was given for the previous role's
                // scope, not whichever role is picked next.
                let role = arg_str(args, 0);
                if matches!(role.as_str(), "viewer" | "agent" | "operator" | "admin")
                    && role != self.settings_page.pairing.role
                {
                    self.settings_page.pairing.role = role;
                    self.settings_page.pairing.allow_elevated = false;
                }
                self.announce();
            }
            "pairingElevated" => {
                // The elevated approval only moves on a real
                // switch reading, never a bogus arg read as off.
                if let Some(on) = arg_bool_opt(args, 0) {
                    self.settings_page.pairing.allow_elevated = on;
                }
                self.announce();
            }
            "pairingExpiry" => {
                // Only the select row's expiries exist; a bogus
                // number cast to u64 saturates infinity to
                // u64::MAX seconds sent as expires_in_secs.
                if let Some(expiry) = arg_u64(args, 0)
                    && matches!(expiry, 0 | 3_600 | 86_400 | 604_800 | 2_592_000)
                {
                    self.settings_page.pairing.expiry_secs = expiry;
                }
                self.announce();
            }
            "pairingAddress" => {
                if let Some(address) = arg_str_opt(args, 0) {
                    self.settings_page.pairing.address = address;
                }
                self.announce();
            }
            "pairingCreate" => {
                // A second create while the first is in
                // flight would mint a second invitation;
                // the button stays live until its answer
                // folds. An offline create drops unsent
                // and holds no guard.
                if !self.settings_page.pairing.creating {
                    let pairing = self.settings_page.pairing.clone();
                    let mut params = json!({
                        "role": pairing.role,
                        "allow_elevated": pairing.allow_elevated,
                    });
                    if pairing.expiry_secs > 0 {
                        params["expires_in_secs"] = json!(pairing.expiry_secs);
                    }
                    self.settings_page.pairing.creating = self.link.is_live();
                    self.surface_call_tagged(
                        store,
                        "settings.pairing.create",
                        methods::access::PAIRING_CREATE,
                        params,
                    );
                }
                self.announce();
            }
            "pairingCopy" => {
                self.settings_page
                    .toast("pairing-copy", "Copied pairing invitation", "");
                self.announce();
            }
            "tokenRevoke" => {
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.tokens.changed",
                        methods::access::TOKENS_REVOKE,
                        json!({ "token_id": id }),
                    );
                }
                self.announce();
            }
            "tokenRevokeAll" => {
                // No busy slot: a second dispatch sent a
                // twin revoke-all. Its own tag keeps a
                // single revoke (a different row, still
                // allowed) from superseding this answer
                // or settling its guard. An offline press
                // drops unsent and holds no guard.
                if !self.settings_page.tokens_revoke_all_busy {
                    self.settings_page.tokens_revoke_all_busy = self.link.is_live();
                    self.surface_call_tagged(
                        store,
                        "settings.tokens.revoke_all",
                        methods::access::TOKENS_REVOKE_ALL,
                        json!({ "except_self": true }),
                    );
                }
                self.announce();
            }
            "exposureToggle" => {
                // A bogus switch read as off and
                // disconnected Tailscale exposure.
                if let Some(on) = arg_bool_opt(args, 0) {
                    self.surface_call_tagged(
                        store,
                        "settings.exposure",
                        "access.exposure.set",
                        json!({ "tailscale": on }),
                    );
                }
                self.announce();
            }
            "exposureMode" => {
                if let Some(mode) = arg_str_opt(args, 0).filter(|mode| {
                    matches!(
                        mode.as_str(),
                        "magic_dns_https" | "magic_dns_ws" | "tailscale_ip_ws"
                    )
                }) {
                    self.surface_call_tagged(
                        store,
                        "settings.exposure",
                        "access.exposure.set",
                        json!({ "tailscale": true, "mode": mode }),
                    );
                }
                self.announce();
            }
            "storageRefresh" => {
                // A refresh while sizes are already
                // reading is a twin ask, and one while a
                // reclaim runs would supersede the
                // reclaim's answer and repaint the phase
                // Ready mid-compaction, re-enabling the
                // reclaim row. An offline refresh drops
                // unsent and must not wedge the section
                // on "Reading sizes\u{2026}".
                if self.link.is_live()
                    && !matches!(
                        self.settings_page.storage_phase,
                        StoragePhase::Loading | StoragePhase::Reclaiming
                    )
                {
                    self.settings_page.storage_phase = StoragePhase::Loading;
                    self.surface_call_tagged(
                        store,
                        "settings.storage.stats",
                        methods::storage::STATS,
                        json!({}),
                    );
                }
                self.announce();
            }
            "storageReclaim" => {
                // The row disables while reclaiming (and
                // while images move), but the arm never
                // checked: a second dispatch started a
                // twin compaction. An offline reclaim
                // drops unsent and holds no phase.
                if self.link.is_live()
                    && !matches!(
                        self.settings_page.storage_phase,
                        StoragePhase::Reclaiming | StoragePhase::Moving
                    )
                {
                    self.settings_page.storage_phase = StoragePhase::Reclaiming;
                    self.surface_call_tagged(
                        store,
                        "settings.storage.reclaim",
                        methods::storage::RECLAIM,
                        json!({}),
                    );
                }
                self.announce();
            }
            "daemonUpdateCheck" => {
                // The row disables while busy, but the
                // arm never checked: a second dispatch
                // sent a twin check (or a check over a
                // running update, superseding its
                // answer). An offline check drops unsent
                // and holds no busy guard.
                if !self.settings_page.daemon_update_busy {
                    self.settings_page.daemon_update_busy = self.link.is_live();
                    self.surface_call_tagged(
                        store,
                        "settings.daemon_update.check",
                        methods::daemon_update::CHECK,
                        json!({}),
                    );
                }
                self.announce();
            }
            "daemonUpdateRun" => {
                // A run may supersede a check still in
                // flight, but never itself: a second
                // dispatch started a twin update. An
                // offline run drops unsent and holds no
                // busy guard.
                if !self.settings_page.daemon_update_running {
                    self.settings_page.daemon_update_busy = self.link.is_live();
                    self.settings_page.daemon_update_running = self.link.is_live();
                    self.surface_call_tagged(
                        store,
                        "settings.daemon_update.run",
                        methods::daemon_update::RUN,
                        json!({}),
                    );
                }
                self.announce();
            }
            "harnessUpdate" => {
                let Some(kind) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                // The row disables while its agent is
                // busy, but the arm never checked: a
                // second dispatch pushed a twin busy
                // entry and started a twin update of
                // the same agent. A different agent
                // still runs. An offline press drops
                // unsent and holds no busy entry.
                if self.settings_page.harness_busy.contains(&kind) {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                if self.link.is_live() {
                    self.settings_page.harness_busy.push(kind.clone());
                }
                // The tag names the kind: a run supersedes
                // only this agent's answer, and its failure
                // settles only this agent's busy row.
                let tag = format!("settings.harness_run:{kind}");
                self.surface_call_tagged(
                    store,
                    &tag,
                    "harness_updates.run",
                    json!({ "kind": kind }),
                );
                self.announce();
            }
            "harnessUpdateAll" => {
                // The accessory has no busy slot: a second
                // dispatch started a twin run-all. A
                // single agent's update is a different
                // row and still goes through. An offline
                // press drops unsent and holds no guard.
                if !self.settings_page.harness_update_all_busy {
                    self.settings_page.harness_update_all_busy = self.link.is_live();
                    self.surface_call_tagged(
                        store,
                        "settings.harness_run_all",
                        "harness_updates.run_all",
                        json!({}),
                    );
                }
                self.announce();
            }
            "machinesRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "machinesEnabled" => {
                // A bogus switch read as off and disabled
                // networking the user never turned off.
                if let Some(on) = arg_bool_opt(args, 0) {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.set_enabled",
                        json!({ "enabled": on, "only_if_unconfigured": false }),
                    );
                }
                self.announce();
            }
            "machinesFollowUpdates" => {
                // A bogus switch read as off and disabled
                // networking the user never turned off.
                if let Some(on) = arg_bool_opt(args, 0) {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.follow_updates.set",
                        json!({ "enabled": on }),
                    );
                }
                self.announce();
            }
            "machinesKeepReachable" => {
                // A bogus switch read as off and disabled
                // networking the user never turned off.
                if let Some(on) = arg_bool_opt(args, 0) {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.keep_reachable.set",
                        json!({ "enabled": on }),
                    );
                }
                self.announce();
            }
            "machinePause" => {
                // A bogus/stale id read as not-paused and
                // sent a pause for no machine.
                let Some((id, paused)) = arg_str_opt(args, 0).and_then(|id| {
                    self.settings_page
                        .network_status
                        .as_ref()
                        .and_then(|status| status.get("members"))
                        .and_then(Json::as_array)
                        .and_then(|members| {
                            members
                                .iter()
                                .find(|member| json_str(member, "machine_id") == id)
                                .map(|member| (id, json_bool(member, "paused")))
                        })
                }) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                self.surface_call_tagged(
                    store,
                    "settings.network.changed",
                    "network.pause",
                    json!({ "machine_id": id, "paused": !paused }),
                );
                self.announce();
            }
            "machineRename" => {
                // Bogus or blank text renamed the machine
                // to "" (or whitespace).
                if let (Some(id), Some(name)) = (
                    arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)),
                    arg_str_opt(args, 1).filter(|name| !name.trim().is_empty()),
                ) {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.rename",
                        json!({ "machine_id": id, "name": name }),
                    );
                }
                self.announce();
            }
            "machineRemoveOpen" => {
                // A bogus id cleared the pending target
                // and the stolen checkbox with it.
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.settings_page.remove_machine = id;
                    self.settings_page.remove_stolen = false;
                }
                self.announce();
            }
            "machineRemoveStolen" => {
                if let Some(on) = arg_bool_opt(args, 0) {
                    self.settings_page.remove_stolen = on;
                }
                self.announce();
            }
            "machineRemoveConfirm" => {
                let id = self.settings_page.remove_machine.clone();
                if !id.is_empty() {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.remove",
                        json!({ "machine_id": id, "stolen": self.settings_page.remove_stolen, "also_remove": true }),
                    );
                    self.settings_page.remove_machine.clear();
                }
                self.announce();
            }
            "machineDoctor" => {
                // The row disables while busy, but the
                // arm never checked: a second dispatch
                // sent a twin check. An offline press
                // drops unsent and holds no busy guard.
                if self.settings_page.doctor_busy {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                self.settings_page.doctor_busy = self.link.is_live();
                self.surface_call_tagged(
                    store,
                    "settings.network.doctor",
                    "network.doctor",
                    json!({}),
                );
                self.announce();
            }
            "machineShowCode" => {
                // A status/mutation answer asked before
                // this code must not clear it when it lands.
                self.invalidate_surface("settings.network.status");
                self.surface_call_tagged(
                    store,
                    "settings.network.code",
                    "network.code.create",
                    json!({}),
                );
                self.announce();
            }
            "machineJoinField" => {
                // An unknown field defaulted to the address
                // and overwrote it; bogus text wiped either
                // draft.
                if let (Some(field), Some(text)) = (arg_str_opt(args, 0), arg_str_opt(args, 1)) {
                    match field.as_str() {
                        "code" => self.settings_page.join_code = text,
                        "address" => self.settings_page.join_address = text,
                        _ => {}
                    }
                }
                self.announce();
            }
            "machineJoin" => {
                // The Add button is always enabled: with
                // blank code/address it sent network.join
                // naming nothing. Both are required (the
                // row copy says enter the code and its
                // address).
                if self.settings_page.join_code.trim().is_empty()
                    || self.settings_page.join_address.trim().is_empty()
                {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                // The Add button stays live in flight: a
                // second dispatch sent a twin join with
                // the same code. Its own tag keeps a
                // status fetch or another network row
                // from superseding this answer or
                // settling its guard. An offline press
                // drops unsent and holds no guard.
                if self.settings_page.machine_join_busy {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                self.settings_page.machine_join_busy = self.link.is_live();
                self.surface_call_tagged(
                    store,
                    "settings.network.join",
                    "network.join",
                    json!({ "code": self.settings_page.join_code, "address": self.settings_page.join_address }),
                );
                self.announce();
            }
            "machineAddFound" => {
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.add",
                        json!({ "found_id": id }),
                    );
                }
                self.announce();
            }
            "machineMergeFound" => {
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.merge",
                        json!({ "found_id": id }),
                    );
                }
                self.announce();
            }
            "machinesUpdateAll" => {
                self.surface_call_tagged(
                    store,
                    "settings.network.changed",
                    "network.update_all",
                    json!({}),
                );
                self.announce();
            }
            "machinesTailscale" => {
                self.settings_page.toast(
                    "tailscale",
                    "Install Tailscale so your machines can find each other.",
                    "",
                );
                self.announce();
            }
            "machinesIntro" => {
                self.settings_page.toast(
                    "machines-intro",
                    "Your machines form one network: threads, projects and settings follow you between them.",
                    "",
                );
                self.announce();
            }
            "outboxRetry" => {
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.outbox.retry",
                        json!({ "id": id }),
                    );
                }
                self.announce();
            }
            "outboxCancel" => {
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.network.changed",
                        "network.outbox.cancel",
                        json!({ "id": id }),
                    );
                }
                self.announce();
            }
            "outboxCopy" => {
                self.settings_page.toast("outbox-copy", "Edit copied", "");
                self.announce();
            }
            _ => return None,
        }
        Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())))
    }
}
