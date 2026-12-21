//! Persisted composer state load/save.

use super::*;

/// A draft key names a surface only as `{kind}:{id}` with a
/// canonical id half: `thread: t1` passes a whole-string
/// padding check yet matches no composer key, so the draft
/// would never show and re-persist forever. An unknown
/// prefix names no surface either.
fn is_draft_key(key: &str) -> bool {
    ["thread:", "project:", "coordinator:"]
        .iter()
        .find_map(|prefix| key.strip_prefix(prefix))
        .is_some_and(crate::is_canonical_id)
}

/// Restored attachments, first label wins: remove/reattach
/// address an attachment by label, so a blank/padded label
/// names none and a duplicate makes one copy unreachable
/// yet re-persisted (and a remove would take both). Name,
/// media type, and local path fold trimmed like the wire
/// part does; a blank media type derives from the name as
/// a fresh pick's does, and a blank local path is none.
fn load_attachments(value: Option<&serde_json::Value>) -> Vec<DraftAttachment> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let Some(items) = value.and_then(|a| a.as_array()) else {
        return out;
    };
    for a in items {
        let label = str_field(a, "label");
        if !crate::is_canonical_id(&label) || !seen.insert(label.clone()) {
            continue;
        }
        let name = str_field(a, "name").trim().to_string();
        let media = str_field(a, "mediaType").trim().to_string();
        let asset_id = a
            .get("assetId")
            .and_then(|x| x.as_str())
            .filter(|s| crate::is_canonical_id(s))
            .map(str::to_string);
        out.push(DraftAttachment {
            label,
            state: if asset_id.is_some() {
                koko_core::composer::AttachmentState::Ready
            } else {
                koko_core::composer::AttachmentState::Stale
            },
            asset_id,
            media_type: if media.is_empty() {
                media_type_for(&name)
            } else {
                media
            },
            name,
            size: a
                .get("size")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0),
            local_path: a
                .get("localPath")
                .and_then(|x| x.as_str())
                .and_then(crate::canonical_id),
            content_hash: String::new(),
        });
    }
    out
}

/// Restored quote chips through the chip constructor, so a
/// blank/over-cap text, padded id/source, or negative seq
/// in the file cannot bypass the invariants a fresh
/// selection gets. First id wins, as with attachments.
fn load_quotes(value: Option<&serde_json::Value>) -> Vec<koko_core::composer::QuoteChip> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let Some(items) = value.and_then(|q| q.as_array()) else {
        return out;
    };
    for q in items {
        // Identity drops junk like the other restore arms;
        // the constructor trims nested fields (source, text).
        if !crate::is_canonical_id(&str_field(q, "id")) {
            continue;
        }
        let Some(mut chip) = koko_core::composer::QuoteChip::new(
            str_field(q, "id"),
            &str_field(q, "text"),
            str_field(q, "sourceThreadId"),
            q.get("sourceSeq")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
        ) else {
            continue;
        };
        if !crate::is_canonical_id(&chip.id) || !seen.insert(chip.id.clone()) {
            continue;
        }
        chip.truncated |= q
            .get("truncated")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        chip.comment = str_field(q, "comment");
        out.push(chip);
    }
    out
}

impl Koko {
    pub(super) fn composer_state_json(&self) -> String {
        let drafts: serde_json::Map<String, serde_json::Value> = self
            .composer
            .drafts
            .iter()
            .filter(|(_, d)| !d.is_empty())
            .take(MAX_DRAFTS)
            .map(|(key, d)| {
                (
                    key.clone(),
                    json!({
                        "text": d.text,
                        "attachments": d.attachments.iter().map(|a| json!({
                            "label": a.label,
                            "assetId": a.asset_id,
                            "name": a.name,
                            "mediaType": a.media_type,
                            "size": a.size,
                            "localPath": a.local_path,
                        })).collect::<Vec<_>>(),
                        "quotes": d.quotes.iter().map(|q| json!({
                            "id": q.id,
                            "text": q.text,
                            "comment": q.comment,
                            "sourceThreadId": q.source_thread_id,
                            "sourceSeq": q.source_seq,
                            "truncated": q.truncated,
                        })).collect::<Vec<_>>(),
                    }),
                )
            })
            .collect();
        let stash: Vec<serde_json::Value> = self
            .composer
            .stash
            .entries()
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "at": entry.at,
                    "text": entry.text,
                    "threadId": entry.thread_id,
                    "attachments": entry.attachments.iter().map(|a| json!({
                        "label": a.label,
                        "assetId": a.asset_id,
                        "name": a.name,
                        "mediaType": a.media_type,
                        "size": a.size,
                        "localPath": a.local_path,
                    })).collect::<Vec<_>>(),
                    "quotes": entry.quotes.iter().map(|q| json!({
                        "id": q.id,
                        "text": q.text,
                        "comment": q.comment,
                        "sourceThreadId": q.source_thread_id,
                        "sourceSeq": q.source_seq,
                        "truncated": q.truncated,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "drafts": drafts,
            "stash": stash,
            "favorites": self.composer.favorites,
            "recents": self.composer.recents,
            "draftTarget": {
                "kind": self.composer.draft_target.provider.kind,
                "instance": self.composer.draft_target.provider.instance,
                "model": self.composer.draft_target.model,
                "effort": self.composer.draft_target.effort,
                "mode": self.composer.draft_target.mode.as_str(),
            },
            "useWorktree": self.composer.use_worktree,
            "baseBranch": self.composer.base_branch,
        })
        .to_string()
    }

    /// Loads persisted composer state.
    pub fn load_composer_state(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        if let Some(drafts) = v.get("drafts").and_then(|d| d.as_object()) {
            for (key, d) in drafts {
                if !is_draft_key(key) {
                    continue;
                }
                let draft = ComposerDraft {
                    text: d
                        .get("text")
                        .and_then(|t| t.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    attachments: load_attachments(d.get("attachments")),
                    quotes: load_quotes(d.get("quotes")),
                };
                // A draft touched while the read was in
                // flight is newer than the file's copy —
                // including one typed then cleared (or
                // sent, or stashed): its entry stands
                // empty as a tombstone, and reloading the
                // file's copy would resurrect text the
                // person already deleted. Only a key with
                // no entry at all was never touched.
                if !self.composer.drafts.contains_key(key) {
                    self.composer.drafts.insert(key.clone(), draft);
                }
            }
        }
        let list = |key: &str| -> Vec<String> {
            v.get(key)
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        if let Some(entries) = v.get("stash").and_then(|s| s.as_array()) {
            let mut loaded: Vec<koko_core::composer::StashEntry> = Vec::new();
            for e in entries {
                let attachments = load_attachments(e.get("attachments"));
                let quotes = load_quotes(e.get("quotes"));
                loaded.push(koko_core::composer::StashEntry {
                    id: str_field(e, "id"),
                    at: str_field(e, "at").trim().to_string(),
                    text: str_field(e, "text"),
                    attachments,
                    quotes,
                    refs: DraftRefs::default(),
                    // A padded/blank thread id names no thread
                    // the entry came from; restoring it would
                    // re-persist a junk origin forever.
                    thread_id: e
                        .get("threadId")
                        .and_then(|x| x.as_str())
                        .filter(|id| crate::is_canonical_id(id))
                        .map(str::to_string),
                    machine: String::new(),
                });
            }
            // Restore/remove address entries by id: a blank
            // or padded id names none, and a duplicate makes
            // the second copy unreachable yet re-persisted.
            let mut seen = std::collections::HashSet::new();
            loaded
                .retain(|entry| crate::is_canonical_id(&entry.id) && seen.insert(entry.id.clone()));
            // Entries stashed while the read was in flight
            // are newer than the file's: keep both, loaded
            // (older) first.
            for entry in self.composer.stash.entries() {
                if seen.insert(entry.id.clone()) {
                    loaded.push(entry.clone());
                }
            }
            self.composer.stash = koko_core::composer::PromptStash::new(loaded);
        }
        // Picker memory is a set/order, not a bag: duplicates
        // or empty entries in the file would render duplicate
        // rows and survive a favorite toggle (which removes
        // one copy). Entries are `kind:model`, so both halves
        // must be canonical: `claude-code: m1` passes a
        // whole-string check yet no toggle can ever match it.
        // Recents keep the pick-time cap.
        let deduped = |entries: Vec<String>| -> Vec<String> {
            let mut seen = std::collections::HashSet::new();
            entries
                .into_iter()
                .filter(|entry| crate::is_canonical_account_id(entry) && seen.insert(entry.clone()))
                .collect()
        };
        // Picks made while the read was in flight are
        // newer than the file's memory: union, current
        // first, instead of replacing them.
        let union = |current: &[String], loaded: Vec<String>| -> Vec<String> {
            let mut out: Vec<String> = current.to_vec();
            for entry in loaded {
                if !out.contains(&entry) {
                    out.push(entry);
                }
            }
            out
        };
        self.composer.favorites =
            union(&self.composer.favorites.clone(), deduped(list("favorites")));
        self.composer.recents = union(&self.composer.recents.clone(), deduped(list("recents")));
        self.composer.recents.truncate(8);
        // A target picked while the read was in flight is
        // newer than the file's; only the untouched
        // default takes the persisted one.
        if self.composer.draft_target == ComposerTarget::default()
            && let Some(target) = v.get("draftTarget")
        {
            self.composer.draft_target = ComposerTarget {
                provider: ProviderInstance {
                    kind: str_field(target, "kind"),
                    instance: str_field(target, "instance"),
                },
                model: target
                    .get("model")
                    .and_then(|x| x.as_str())
                    .filter(|s| crate::is_canonical_id(s))
                    .map(str::to_string),
                effort: target
                    .get("effort")
                    .and_then(|x| x.as_str())
                    .filter(|s| crate::is_canonical_id(s))
                    .map(str::to_string),
                // A persisted mode word folds trimmed, like
                // the backdrop word: ` auto ` parsing as
                // supervised would silently downgrade the
                // chosen mode on every restart.
                mode: target
                    .get("mode")
                    .and_then(|x| x.as_str())
                    .map_or(PermissionMode::Supervised, |mode| {
                        PermissionMode::parse(mode.trim())
                    }),
                ..ComposerTarget::default()
            };
            if !crate::is_canonical_id(&self.composer.draft_target.provider.kind) {
                self.composer.draft_target.provider.kind = "claude-code".to_string();
            }
            if !crate::is_canonical_id(&self.composer.draft_target.provider.instance) {
                self.composer.draft_target.provider.instance = "default".to_string();
            }
        }
        // As the target: a choice already made (worktree
        // on, a base branch picked) survives the load.
        if !self.composer.use_worktree {
            self.composer.use_worktree = v
                .get("useWorktree")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
        }
        if self.composer.base_branch.is_none() {
            self.composer.base_branch = v
                .get("baseBranch")
                .and_then(|x| x.as_str())
                .filter(|branch| crate::is_canonical_id(branch))
                .map(str::to_string);
        }
    }
}
