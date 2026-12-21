//! Transcript values, image fetch, and persisted sidebar UI state (split from `lib.rs`).

use crate::*;
use serde::Deserialize;

impl Koko {
    pub(crate) fn fold_event(&mut self, event: &koko_protocol::model::RawEvent) -> Vec<String> {
        let mut frames = Vec::new();
        self.fold_composer_event(event);
        // Transcript fold for the open thread.
        if let Some(state) = &mut self.transcript
            && event
                .thread_id
                .as_deref()
                .is_some_and(|id| same_id(id, &state.thread_id))
        {
            let decoded = koko_protocol::transcript::decode_event(&event.body);
            // A padded turn id keys the same turn; a blank
            // one names no turn at all.
            let turn_id = event
                .body
                .get("turn_id")
                .and_then(serde_json::Value::as_str)
                .and_then(canonical_id);
            let changed = state.apply_event(
                event.seq,
                turn_id.as_deref(),
                event.at.as_deref().unwrap_or_default(),
                &decoded,
            );
            if changed {
                self.transcript_dirty = true;
                let toasts = self.requests_sync();
                let _ = toasts; // shell event toasts cover arrivals
                match &decoded {
                    koko_protocol::transcript::TranscriptEvent::TurnCompleted { .. }
                    | koko_protocol::transcript::TranscriptEvent::TurnFailed { .. } => {
                        frames.extend(self.request_missing_diffs());
                        frames.extend(self.request_pr_details());
                    }
                    _ => {}
                }
            }
        }
        let kind = event.kind.as_deref().unwrap_or_default().trim();
        match kind {
            "thread_created" | "thread_updated" => {
                if let Some(raw) = event.body.get("thread")
                    && let Ok(org) = koko_protocol::projects::ThreadOrg::deserialize(raw)
                {
                    self.m8.fold_thread_org(canonical_org(org));
                }
                if let Some(thread) = event.thread_payload() {
                    frames.extend(self.upsert_thread(thread, ThreadSource::Event));
                }
                self.announce();
                frames
            }
            "thread_archived" => {
                if let Some(id) = &event.thread_id {
                    self.remove_thread(id);
                }
                self.announce();
                // Counts change with archiving; refresh for exactness.
                frames.extend(self.request_refresh());
                frames
            }
            // Activity, pending requests, and reply previews move with
            // these; an incremental list read keeps glyphs exact.
            "runtime_task_updated"
            | "turn_started"
            | "turn_completed"
            | "turn_failed"
            | "request_created"
            | "request_resolved"
            | "message_queued"
            | "message_removed"
            | "message_queue_updated" => {
                frames.extend(self.request_refresh());
                frames
            }
            _ => frames,
        }
    }

    /// Requests turn diffs for settled turns that lack one
    /// (newest first, bounded).
    pub(crate) fn request_missing_diffs(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        // The link drops calls made before it is live; marking
        // turns requested anyway would suppress the fetch for
        // good (the reconnect snapshot fold is the retry path).
        if !self.link.is_live() {
            return frames;
        }
        let Some(state) = &mut self.transcript else {
            return frames;
        };
        let thread_id = state.thread_id.clone();
        // A blank turn id names no diff: the link drops
        // that call, so marking it requested wedged the
        // entry and spent one of the bounded slots a real
        // turn needed. Padded/repeated spellings are the
        // one turn the answer folds under.
        let mut seen = std::collections::HashSet::new();
        let mut turns: Vec<String> = state
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::TurnEnd { turn_id, .. } => crate::canonical_id(turn_id),
                _ => None,
            })
            .filter(|turn_id| seen.insert(turn_id.clone()))
            .collect();
        turns.reverse();
        let mut requested = 0;
        for turn_id in turns {
            if requested >= 10 {
                break;
            }
            let entry = state.diffs.entry(turn_id.clone()).or_default();
            if !entry.requested {
                entry.requested = true;
                requested += 1;
                let out = self
                    .link
                    .turn_diff(&thread_id, &turn_id, PatchInclusion::Omit);
                frames.extend(out.send);
            }
        }
        frames
    }

    /// The project the open transcript belongs to: its own
    /// thread's, never whichever thread is selected now (a
    /// PR number names a different PR in another project).
    pub(crate) fn transcript_project_id(&self) -> Option<String> {
        let thread_id = &self.transcript.as_ref()?.thread_id;
        let thread = self
            .threads
            .iter()
            .find(|thread| crate::same_id(&thread.id, thread_id))
            .or_else(|| {
                self.shell
                    .archived_selected
                    .as_ref()
                    .filter(|thread| crate::same_id(&thread.id, thread_id))
            })?;
        crate::canonical_id(&thread.project_id)
    }

    /// Fetches `github.pr.detail` for PR markers lacking one.
    pub(crate) fn request_pr_details(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        // Same offline guard as `request_missing_diffs`: never
        // mark a PR requested for a call the link will drop.
        if !self.link.is_live() {
            return frames;
        }
        let Some(state) = &self.transcript else {
            return frames;
        };
        // No known project, no ask: an empty `project_id`
        // fetched some other repo's PR under this number
        // and cached it there. Unmarked, so the fold that
        // lands the thread list retries with the project.
        let Some(project_id) = self.transcript_project_id() else {
            return frames;
        };
        let mut numbers: Vec<u64> = Vec::new();
        for block in &state.blocks {
            if let Block::Marker {
                kind: koko_core::transcript::MarkerKind::PullRequest { link },
                ..
            } = block
                && link.number > 0
                && !numbers.contains(&link.number)
                && !self
                    .pr_requested
                    .contains(&(project_id.clone(), link.number))
            {
                numbers.push(link.number);
            }
        }
        for number in numbers {
            self.pr_requested.insert((project_id.clone(), number));
            // Generation-tagged per (project, number): a
            // retry after a failure/disconnect supersedes
            // the earlier ask, whose late answer (or late
            // failure clearing the retry's marker) drops.
            let tag = self.tagged_surface(&format!("pr.detail:{project_id}:{number}"));
            frames.extend(
                self.link
                    .surface_call(
                        &tag,
                        koko_protocol::methods::github::PR_DETAIL,
                        json!({ "project_id": project_id, "number": number }),
                    )
                    .send,
            );
        }
        frames
    }

    /// Transcript rows for the shell, with image sources resolved
    /// through the cache (`extra` becomes a data URL or error
    /// marker). Returns the first unfetched image key, if any.
    pub(crate) fn transcript_value(&self, store: &Store) -> (Value, Option<String>) {
        let Some(state) = &self.transcript else {
            return (Value::list(vec![]), None);
        };
        let ctx = RowContext {
            now_ms: crate::host::unix_ms(store) as i64,
            utc_offset_min: self.utc_offset_min,
            provider_label: self.selected_thread().map_or_else(String::new, |t| {
                koko_core::sidebar::provider_label(&t.provider.kind).to_string()
            }),
            machine: None,
            pending: self
                .pending_sends
                .for_thread(&state.thread_id)
                .into_iter()
                .cloned()
                .collect(),
            thread_is_subagent: self
                .selected_thread()
                .is_some_and(|t| t.subagent.is_some() || t.parent_thread_id.is_some()),
            selected_thread_id: state.thread_id.clone(),
        };
        let mut missing = None;
        // Bottom spacer room: the composer floats over the tail;
        // the request stack and queue tray float with it.
        let spacer_height = 188.0 + self.composer_overlay_extra();
        // Find highlights: hit block seq -> current hit offset
        // in that block. Rows of a hit block render word
        // segments with painted matches (atoms do not paint on
        // Linux/Windows/Android readers).
        let find = &self.shell.find;
        let find_active = find.open && !find.state.query.is_empty() && !find.state.hits.is_empty();
        let mut find_blocks: HashMap<i64, Option<usize>> = HashMap::new();
        if find_active {
            let current = find.state.current();
            for hit in &find.state.hits {
                let entry = find_blocks.entry(hit.seq).or_default();
                if current == Some(hit) {
                    *entry = Some(hit.offset as usize);
                }
            }
        }
        let find_query = &find.state.query;
        let find_case = if find.state.case_sensitive {
            koko_core::find::CaseSensitivity::Sensitive
        } else {
            koko_core::find::CaseSensitivity::Insensitive
        };
        let mut find_cursors: HashMap<i64, usize> = HashMap::new();
        let rows = build_transcript_rows(state, &ctx)
            .into_iter()
            .map(|r| {
                // Substitute the PR detail row before extracting
                // detail/icon/extra, or its state word and URL
                // are shadowed by the marker row's.
                let r = if r.kind == "pr" {
                    match r.action_params.parse::<u64>().ok().and_then(|number| {
                        self.transcript_project_id()
                            .and_then(|project| self.pr_details.get(&(project, number)))
                    }) {
                        Some(detail) => {
                            let mut detail_row =
                                koko_core::transcript::pull_request_detail_row(detail);
                            detail_row.key = r.key;
                            detail_row
                        }
                        None => r,
                    }
                } else {
                    r
                };
                let mut extra = r.extra.clone();
                let mut icon = r.icon.to_string();
                let mut detail = r.detail.clone();
                if r.kind == "image" || r.kind == "userimage" {
                    match self.resolve_image(&extra) {
                        Some(resolved) => {
                            if let Some(status) = resolved.strip_prefix("error:") {
                                icon = "error".to_string();
                                detail = match status {
                                    "404" => "Image not found. Retry once the agent has saved it."
                                        .to_string(),
                                    "413" => "Image is over 50 MB.".to_string(),
                                    "toobig" => "Image is too large to display.".to_string(),
                                    "415" => "Unsupported image format.".to_string(),
                                    "401" | "403" => {
                                        "This computer's access was revoked. Pair it again."
                                            .to_string()
                                    }
                                    _ => "Couldn't load this image.".to_string(),
                                };
                                extra = String::new();
                            } else {
                                icon = "ready".to_string();
                                extra = resolved;
                            }
                        }
                        None => {
                            if missing.is_none() {
                                missing = Some(extra.clone());
                            }
                            icon = "loading".to_string();
                            extra = String::new();
                        }
                    }
                }
                if r.kind == "visual"
                    && let Some(url) = self.visual_urls.get(&r.action_params)
                {
                    extra = url.clone();
                }
                let text = r.text.clone();
                let find_segs = if find_active && matches!(r.kind, "prose" | "user") {
                    match crate::shell_ui::find_row_seq(&r, &state.blocks) {
                        Some(seq) if find_blocks.contains_key(&seq) => {
                            let current_offset = find_blocks[&seq];
                            let base = *find_cursors.get(&seq).unwrap_or(&0);
                            let segs =
                                find_segments(&r.text, find_query, find_case, current_offset, base);
                            find_cursors.insert(seq, base + r.text.chars().count());
                            segs
                        }
                        _ => Vec::new(),
                    }
                } else {
                    Vec::new()
                };
                let cells = if r.kind == "tablerow" {
                    r.text
                        .split('\t')
                        .map(|cell| CellRow {
                            text: cell.to_string(),
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                TranscriptRow {
                    kind: r.kind.to_string(),
                    key: r.key,
                    text,
                    detail,
                    meta: r.meta,
                    toggle: r.toggle,
                    expanded: r.expanded,
                    live: r.live,
                    error: r.error,
                    icon,
                    extra,
                    tone: r.tone.to_string(),
                    indent: r.indent,
                    action_id: r.action_id,
                    action_params: r.action_params,
                    secondary_id: r.secondary_id,
                    detail_text: r.detail_text,
                    hover_only: r.hover_only,
                    can_copy: r.can_copy,
                    can_save: r.can_save,
                    clamped: r.clamped,
                    depth: r.depth as f64,
                    find_segs,
                    cells,
                    height: if r.kind == "spacer" {
                        spacer_height
                    } else {
                        0.0
                    },
                }
                .to_value()
            })
            .collect();
        (Value::list(rows), missing)
    }

    /// Stores an image result under a byte cap, evicting the
    /// oldest entries first. Data URLs run to ~11 MB of
    /// base64 each; without a cap every image thread browsed
    /// stays resident for the session.
    pub(crate) fn cache_image(&mut self, source: String, value: String) {
        const IMAGE_CACHE_CAP_BYTES: usize = 48 * 1024 * 1024;
        if let Some(old) = self.image_cache.insert(source.clone(), value) {
            self.image_cache_bytes -= old.len();
            self.image_cache_order.retain(|key| key != &source);
        }
        self.image_cache_bytes += self.image_cache[&source].len();
        self.image_cache_order.push_back(source);
        while self.image_cache_bytes > IMAGE_CACHE_CAP_BYTES && self.image_cache_order.len() > 1 {
            let Some(oldest) = self.image_cache_order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.image_cache.remove(&oldest) {
                self.image_cache_bytes -= evicted.len();
            }
        }
    }

    /// Drops transport-failed image entries (`error:0`) so a
    /// reconnect retries them; daemon-answered errors
    /// (`error:{status}`, `error:toobig`) stay cached.
    pub(crate) fn drop_transient_image_errors(&mut self) {
        self.image_cache.retain(|_, value| value != "error:0");
        self.image_cache_order
            .retain(|key| self.image_cache.contains_key(key));
        self.image_cache_bytes = self.image_cache.values().map(String::len).sum();
    }

    /// Resolves an image source to a data URL / passthrough URL /
    /// error marker; `None` means a fetch is needed.
    pub(crate) fn resolve_image(&self, source: &str) -> Option<String> {
        if source.starts_with("data:")
            || source.starts_with("http://")
            || source.starts_with("https://")
        {
            return Some(source.to_string());
        }
        self.image_cache.get(source).cloned()
    }

    /// Builds the daemon HTTP request for an image source key
    /// (`asset:{id}` or a thread-file path).
    pub(crate) fn image_request(&mut self, source: &str) -> Option<Request> {
        let endpoint = self.endpoint().ok()?;
        let token = endpoint.token.clone();
        let base = daemon_http_base(&endpoint.ws_url);
        let url = if let Some(asset) = source.strip_prefix("asset:") {
            format!("{base}/assets/{}", url_encode(asset).replace('/', "%2F"))
        } else {
            let thread_id = self.transcript.as_ref()?.thread_id.clone();
            format!(
                "{base}/threads/{}/image?path={}",
                url_encode(&thread_id).replace('/', "%2F"),
                url_encode(source)
            )
        };
        Some(
            // Host-owned deadline (see link_state ticket request).
            Request::get(&url).header("Authorization", &format!("Bearer {token}")),
        )
    }

    pub(crate) fn ui_state_json(&self) -> String {
        json!({
            "collapsed": self.collapsed.iter().collect::<Vec<_>>(),
            "showAll": self.show_all.iter().collect::<Vec<_>>(),
            "olderOpen": self.older_open.iter().collect::<Vec<_>>(),
            "order": self.project_order,
            "filterKind": match self.filter.threads {
                ThreadFilterKind::All => "all",
                ThreadFilterKind::Pinned => "pinned",
                ThreadFilterKind::Working => "working",
            },
            "agent": self.filter.agent,
            "shell": self.shell_state_json(),
            "attentionDismissals": self.attention_dismissals,
            "childrenExpanded": self.children_expanded,
            "dismissedChildren": self.dismissed_children.iter().collect::<Vec<_>>(),
            "snoozeWokeSeen": self.snooze_woke_seen,
            "snoozeWokeBaseline": self.snooze_woke_baseline,
        })
        .to_string()
    }

    pub(crate) fn load_ui_state(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        // The action arms refuse blank/padded identities, so
        // a persisted one is junk from an older/corrupt file:
        // restoring it would re-persist it forever and match
        // no row. Drop it at the door, like the arms do.
        let set = |key: &str| -> HashSet<String> {
            v.get(key)
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str())
                        .filter(|x| is_canonical_id(x))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        self.collapsed = set("collapsed");
        self.show_all = set("showAll");
        self.older_open = set("olderOpen");
        // Same junk-identity drop as the sets, plus first
        // mention wins: a duplicated id must not ride along
        // (and re-persist) just because ranking tolerates it.
        self.project_order = v
            .get("order")
            .and_then(|a| a.as_array())
            .map(|a| {
                let mut order: Vec<String> = Vec::new();
                for id in a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .filter(|x| is_canonical_id(x))
                {
                    if !order.iter().any(|kept| kept == id) {
                        order.push(id.to_string());
                    }
                }
                order
            })
            .unwrap_or_default();
        // A persisted filter word folds trimmed: ` pinned `
        // reading as All would silently drop the chosen
        // filter on every restart.
        self.filter.threads = match v.get("filterKind").and_then(|k| k.as_str()).map(str::trim) {
            Some("pinned") => ThreadFilterKind::Pinned,
            Some("working") => ThreadFilterKind::Working,
            _ => ThreadFilterKind::All,
        };
        // Empty means no filter (the answer arm stores it as
        // `None`); a persisted "" must not become a filter no
        // agent row can match.
        self.filter.agent = v
            .get("agent")
            .and_then(|a| a.as_str())
            .filter(|a| is_canonical_id(a))
            .map(str::to_string);
        if let Some(shell) = v.get("shell") {
            self.shell_load_state(shell);
        }
        if let Some(map) = v.get("attentionDismissals").and_then(|m| m.as_object()) {
            self.attention_dismissals = map
                .iter()
                .filter(|(id, _)| is_canonical_id(id))
                // A negative seq names no message: it can
                // never suppress a signal, yet re-persists.
                .filter_map(|(id, seq)| {
                    seq.as_i64()
                        .filter(|seq| *seq >= 0)
                        .map(|seq| (id.clone(), seq))
                })
                .collect();
        }
        if let Some(map) = v.get("childrenExpanded").and_then(|m| m.as_object()) {
            self.children_expanded = map
                .iter()
                .filter(|(id, _)| is_canonical_id(id))
                .filter_map(|(id, open)| open.as_bool().map(|open| (id.clone(), open)))
                .collect();
        }
        self.dismissed_children = set("dismissedChildren");
        if let Some(map) = v.get("snoozeWokeSeen").and_then(|m| m.as_object()) {
            self.snooze_woke_seen = map
                .iter()
                .filter(|(id, _)| is_canonical_id(id))
                // The woke stamp compares verbatim against
                // the daemon's: a padded one never matches,
                // so the wake toast repeats every restart,
                // and a blank one matches nothing at all.
                .filter_map(|(id, woke)| {
                    woke.as_str()
                        .and_then(canonical_id)
                        .map(|woke| (id.clone(), woke))
                })
                .collect();
        }
        if let Some(baseline) = v.get("snoozeWokeBaseline").and_then(|b| b.as_bool()) {
            self.snooze_woke_baseline = baseline;
        }
    }

    pub(crate) fn persist_ui(&mut self) -> Answer {
        // Never write before the persisted state loads:
        // the sidebar toggle/move/filter arms persist
        // immediately, and writing the not-yet-loaded
        // state replaces the file (collapsed sets, dock
        // memory) the pending read is about to return.
        // The write stays owed on the tick instead.
        if !self.ui_loaded {
            self.shell.persist_dirty = true;
            return Answer::Now(Reply { ok: true }.to_value());
        }
        Answer::Later(crate::host::storage_request(
            "fs.atomicWriteFile",
            json!({ "path": SIDEBAR_STATE_PATH, "text": self.ui_state_json() }),
        ))
    }

    /// Loads persisted sidebar state without clobbering
    /// edits made while its read was in flight: a
    /// three-way merge of the untouched defaults, the
    /// live state, and the file. A field the live state
    /// moved off its default wins over the file; sets
    /// and maps union per entry, so collapsing one
    /// project pre-load keeps the file's other collapsed
    /// projects. An edit that returns a field exactly
    /// to its default (toggling twice, filtering back
    /// to all) is indistinguishable from untouched and
    /// the file's value stands — the same residue the
    /// composer load carries for picker memory.
    pub(crate) fn load_ui_state_merged(&mut self, text: &str) {
        let Ok(loaded) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        if !loaded.is_object() {
            return;
        }
        let parse = |text: String| {
            serde_json::from_str::<serde_json::Value>(&text).unwrap_or(serde_json::Value::Null)
        };
        let base = parse(Koko::default().ui_state_json());
        let current = parse(self.ui_state_json());
        // The live dock tabs are not in the persisted
        // JSON (only per-thread memory is): selecting a
        // thread pre-load leaves a lone chat tab live,
        // and switching away would park it over the
        // saved tabs the load just restored.
        let live_tabs_fresh = self.shell.dock.tabs.iter().all(|tab| {
            tab.kind == shell_ui::TabKind::Chat
                && self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| tab.ref_id == id)
        });
        let merged = merge_ui_value(&base, &current, &loaded, "");
        self.load_ui_state(&merged.to_string());
        if live_tabs_fresh
            && let Some(selected) = self.selected_id.clone()
            && let Some(saved) = self.shell.dock.per_thread.get(&selected).cloned()
            && !saved.tabs.is_empty()
        {
            self.shell.dock.tabs = saved.tabs;
            self.shell.dock.active_tab = saved.active_tab;
        }
    }

    pub(crate) fn toggle(set: &mut HashSet<String>, id: &str) {
        if !set.remove(id) {
            set.insert(id.to_string());
        }
    }
}

/// Three-way merge for [`Koko::load_ui_state_merged`]:
/// `base` is the untouched default, `current` the live
/// state, `loaded` the file. Untouched fields take the
/// file; moved fields keep the live value; objects
/// merge per key (a key absent on one side reads as
/// the base, so a partial/older file keeps the live
/// edit and a missing live entry keeps the file's);
/// arrays merge as sets — live additions join the
/// file's entries, live removals drop out — except a
/// pure reorder, which is the live order whole.
fn merge_ui_value(
    base: &serde_json::Value,
    current: &serde_json::Value,
    loaded: &serde_json::Value,
    path: &str,
) -> serde_json::Value {
    use serde_json::Value as Json;
    if current == base {
        return loaded.clone();
    }
    if loaded == base || current == loaded {
        return current.clone();
    }
    match (current, loaded) {
        (Json::Object(current_map), Json::Object(loaded_map)) => {
            let base_map = base.as_object();
            let mut keys: Vec<&String> = current_map.keys().chain(loaded_map.keys()).collect();
            keys.sort();
            keys.dedup();
            let mut out = serde_json::Map::new();
            for key in keys {
                let child_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                // A per-thread dock entry the live state
                // auto-created on select (lone chat tab,
                // no panels) is the base for that thread,
                // not an edit: merging against the empty
                // default would let its fresh fields win
                // over the saved entry field by field.
                let fresh_dock;
                let child_base = if path == "shell.dock_threads" {
                    fresh_dock = json!({
                        "open": false,
                        "panels": [],
                        "active_panel": "agents",
                        "tabs": [{
                            "kind": "chat",
                            "title": "Chat",
                            "ref_id": key,
                        }],
                        "active_tab": format!("chat:{key}"),
                    });
                    &fresh_dock
                } else {
                    base_map.and_then(|map| map.get(key)).unwrap_or(&Json::Null)
                };
                let child_current = current_map.get(key).unwrap_or(child_base);
                let child_loaded = loaded_map.get(key).unwrap_or(child_base);
                out.insert(
                    key.clone(),
                    merge_ui_value(child_base, child_current, child_loaded, &child_path),
                );
            }
            Json::Object(out)
        }
        (Json::Array(current_list), Json::Array(loaded_list)) => {
            // Project order is a ranking, not a set: a
            // pre-load move rewrites the whole list from
            // the live projects, and set-merging it
            // against the file would keep the file's
            // ranking and drop the move.
            if path == "order" {
                return current.clone();
            }
            let base_list = base.as_array().cloned().unwrap_or_default();
            let same_members = |a: &[Json], b: &[Json]| {
                a.len() == b.len() && a.iter().all(|entry| b.contains(entry))
            };
            if same_members(current_list, &base_list) {
                // Pure reorder of the default (dock panels
                // or tabs): the live order is the edit.
                return current.clone();
            }
            // Keep the file's entries except ones the
            // live state removed from the base.
            let mut out: Vec<Json> = loaded_list
                .iter()
                .filter(|entry| !(base_list.contains(entry) && !current_list.contains(entry)))
                .cloned()
                .collect();
            for entry in current_list {
                if !base_list.contains(entry) && !out.contains(entry) {
                    out.push(entry.clone());
                }
            }
            Json::Array(out)
        }
        _ => current.clone(),
    }
}
