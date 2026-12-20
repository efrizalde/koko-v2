//! Persisted composer state load/save.

use super::*;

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
                // Draft keys are thread:/project: identities;
                // a blank/padded key names no surface, so the
                // draft would never show and re-persist forever.
                if !crate::is_canonical_id(key) {
                    continue;
                }
                let mut draft = ComposerDraft {
                    text: d
                        .get("text")
                        .and_then(|t| t.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    ..ComposerDraft::default()
                };
                if let Some(attachments) = d.get("attachments").and_then(|a| a.as_array()) {
                    for a in attachments {
                        draft.attachments.push(DraftAttachment {
                            label: str_field(a, "label"),
                            asset_id: a
                                .get("assetId")
                                .and_then(|x| x.as_str())
                                .filter(|s| crate::is_canonical_id(s))
                                .map(str::to_string),
                            name: str_field(a, "name"),
                            media_type: str_field(a, "mediaType"),
                            size: a
                                .get("size")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(0),
                            state: if a
                                .get("assetId")
                                .and_then(|x| x.as_str())
                                .is_some_and(crate::is_canonical_id)
                            {
                                koko_core::composer::AttachmentState::Ready
                            } else {
                                koko_core::composer::AttachmentState::Stale
                            },
                            local_path: a
                                .get("localPath")
                                .and_then(|x| x.as_str())
                                .map(str::to_string),
                            content_hash: String::new(),
                        });
                    }
                }
                if let Some(quotes) = d.get("quotes").and_then(|q| q.as_array()) {
                    for q in quotes {
                        draft.quotes.push(koko_core::composer::QuoteChip {
                            id: str_field(q, "id"),
                            text: str_field(q, "text"),
                            truncated: q
                                .get("truncated")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false),
                            source_thread_id: str_field(q, "sourceThreadId"),
                            source_seq: q
                                .get("sourceSeq")
                                .and_then(serde_json::Value::as_i64)
                                .unwrap_or(0),
                            comment: str_field(q, "comment"),
                        });
                    }
                }
                self.composer.drafts.insert(key.clone(), draft);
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
                let mut attachments = Vec::new();
                if let Some(items) = e.get("attachments").and_then(|a| a.as_array()) {
                    for a in items {
                        attachments.push(DraftAttachment {
                            label: str_field(a, "label"),
                            asset_id: a
                                .get("assetId")
                                .and_then(|x| x.as_str())
                                .filter(|s| crate::is_canonical_id(s))
                                .map(str::to_string),
                            name: str_field(a, "name"),
                            media_type: str_field(a, "mediaType"),
                            size: a
                                .get("size")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(0),
                            state: if a
                                .get("assetId")
                                .and_then(|x| x.as_str())
                                .is_some_and(crate::is_canonical_id)
                            {
                                koko_core::composer::AttachmentState::Ready
                            } else {
                                koko_core::composer::AttachmentState::Stale
                            },
                            local_path: a
                                .get("localPath")
                                .and_then(|x| x.as_str())
                                .map(str::to_string),
                            content_hash: String::new(),
                        });
                    }
                }
                let mut quotes = Vec::new();
                if let Some(items) = e.get("quotes").and_then(|q| q.as_array()) {
                    for q in items {
                        quotes.push(koko_core::composer::QuoteChip {
                            id: str_field(q, "id"),
                            text: str_field(q, "text"),
                            truncated: q
                                .get("truncated")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false),
                            source_thread_id: str_field(q, "sourceThreadId"),
                            source_seq: q
                                .get("sourceSeq")
                                .and_then(serde_json::Value::as_i64)
                                .unwrap_or(0),
                            comment: str_field(q, "comment"),
                        });
                    }
                }
                loaded.push(koko_core::composer::StashEntry {
                    id: str_field(e, "id"),
                    at: str_field(e, "at"),
                    text: str_field(e, "text"),
                    attachments,
                    quotes,
                    refs: DraftRefs::default(),
                    thread_id: e
                        .get("threadId")
                        .and_then(|x| x.as_str())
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
            self.composer.stash = koko_core::composer::PromptStash::new(loaded);
        }
        // Picker memory is a set/order, not a bag: duplicates
        // or empty entries in the file would render duplicate
        // rows and survive a favorite toggle (which removes
        // one copy). Recents keep the pick-time cap.
        let deduped = |entries: Vec<String>| -> Vec<String> {
            let mut seen = std::collections::HashSet::new();
            entries
                .into_iter()
                .filter(|entry| crate::is_canonical_id(entry) && seen.insert(entry.clone()))
                .collect()
        };
        self.composer.favorites = deduped(list("favorites"));
        self.composer.recents = deduped(list("recents"));
        self.composer.recents.truncate(8);
        if let Some(target) = v.get("draftTarget") {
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
                mode: target
                    .get("mode")
                    .and_then(|x| x.as_str())
                    .map_or(PermissionMode::Supervised, PermissionMode::parse),
                ..ComposerTarget::default()
            };
            if !crate::is_canonical_id(&self.composer.draft_target.provider.kind) {
                self.composer.draft_target.provider.kind = "claude-code".to_string();
            }
            if !crate::is_canonical_id(&self.composer.draft_target.provider.instance) {
                self.composer.draft_target.provider.instance = "default".to_string();
            }
        }
        self.composer.use_worktree = v
            .get("useWorktree")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        self.composer.base_branch = v
            .get("baseBranch")
            .and_then(|x| x.as_str())
            .filter(|branch| crate::is_canonical_id(branch))
            .map(str::to_string);
    }
}
