//! Attachment add/paste/upload pipeline.

use super::*;

/// Whether an upload job still owns this attachment.
/// Labels are per-draft and reused the moment one is
/// removed, so label alone lets a removed file's upload
/// settle (Ready/Failed, or upload its bytes under the
/// new name) the different file re-added under the same
/// label, or the fresh pick reattached over it. The
/// local copy path is unique per add/reattach and is
/// the identity; a job naming no copy path (none the
/// pipeline itself queues) keeps the label-only match.
fn job_owns(job: &UploadJob, attachment: &DraftAttachment) -> bool {
    attachment.label == job.label
        && (job.local_path.is_empty()
            || attachment.local_path.as_deref() == Some(job.local_path.as_str()))
}

impl Koko {
    /// Whether the job's own attachment is still in its
    /// draft (not removed/replaced since it queued).
    fn upload_job_live(&self, job: &UploadJob) -> bool {
        self.composer
            .drafts
            .get(&job.key)
            .is_some_and(|draft| draft.attachments.iter().any(|a| job_owns(job, a)))
    }

    /// Adds a picked/dropped/pasted file to the draft.
    pub fn add_attachment(
        &mut self,
        store: &Store,
        path: &str,
        name: &str,
        size: u64,
        media_type: &str,
    ) -> Vec<String> {
        let key = self.composer_key();
        let media = if media_type.is_empty() {
            media_type_for(name)
        } else {
            media_type.to_string()
        };
        // Duplicate content/path refused with feedback. The
        // draft's local_path is the app-storage copy, never the
        // picked source, so the source path only matches a
        // queued/in-flight upload job; without that check the
        // same file re-adds while its first upload is pending
        // whenever the size is unknown (0) or changed.
        let duplicate = self.draft().is_some_and(|d| {
            d.attachments.iter().any(|a| {
                a.local_path.as_deref() == Some(path)
                    || (a.name == name && a.size == size && size > 0)
            })
        }) || (!path.is_empty()
            && self
                .composer
                .uploads
                .iter()
                .chain(self.composer.upload_in_flight.iter())
                // A job whose attachment was removed while
                // it ran owns nothing: re-adding that file
                // is a fresh pick, not a duplicate of a
                // file no longer attached.
                .any(|job| job.key == key && job.source == path && self.upload_job_live(job)));
        if duplicate {
            self.composer.feedback = "That file is already attached.".to_string();
            return Vec::new();
        }
        let upload_id = self.next_id(store);
        let draft = self.draft_mut();
        if let Some(refusal) = draft.budget_refusal(size) {
            self.composer.feedback = refusal;
            return Vec::new();
        }
        let label = next_attachment_label(&media, &draft.taken_labels());
        let local_path = format!(
            "app:/data/attachments/{}-{}",
            upload_id,
            sanitize_name(name)
        );
        draft.attachments.push(DraftAttachment {
            label: label.clone(),
            asset_id: None,
            name: name.to_string(),
            media_type: media,
            size,
            state: koko_core::composer::AttachmentState::Uploading,
            local_path: Some(local_path.clone()),
            content_hash: String::new(),
        });
        self.composer.uploads.push_back(UploadJob {
            key,
            label,
            stage: 0,
            source: path.to_string(),
            local_path,
            text: String::new(),
        });
        self.composer.feedback.clear();
        self.composer.persist_dirty = true;
        Vec::new()
    }

    /// Large text paste → `pasted-text.txt` attachment.
    pub fn paste_large(&mut self, store: &Store, text: &str) -> Vec<String> {
        if text.len() < LARGE_PASTE_BYTES {
            return Vec::new();
        }
        let key = self.composer_key();
        let upload_id = self.next_id(store);
        let draft = self.draft_mut();
        if let Some(refusal) = draft.budget_refusal(text.len() as u64) {
            self.composer.feedback = refusal;
            return Vec::new();
        }
        let label = next_attachment_label("text/plain", &draft.taken_labels());
        let local_path = format!("app:/data/attachments/{}-pasted-text.txt", upload_id);
        draft.attachments.push(DraftAttachment {
            label: label.clone(),
            asset_id: None,
            name: "pasted-text.txt".to_string(),
            media_type: "text/plain".to_string(),
            size: text.len() as u64,
            state: koko_core::composer::AttachmentState::Uploading,
            local_path: Some(local_path.clone()),
            content_hash: String::new(),
        });
        self.composer.uploads.push_back(UploadJob {
            key,
            label,
            stage: 2,
            source: String::new(),
            local_path,
            text: text.to_string(),
        });
        self.composer.feedback = "Pasted as a file attachment.".to_string();
        self.composer.persist_dirty = true;
        Vec::new()
    }

    /// Starts the next upload step, when idle. Returns the
    /// request to answer `Later` with.
    pub fn next_upload_request(&mut self) -> Option<Request> {
        if self.composer.upload_in_flight.is_some() {
            return None;
        }
        loop {
            let job = self.composer.uploads.pop_front()?;
            let request = match job.stage {
                0 => crate::host::storage_request(
                    "copyFile",
                    json!({ "from": job.source, "to": job.local_path }),
                ),
                2 => crate::host::storage_request(
                    "fs.atomicWriteFile",
                    json!({ "path": job.local_path, "text": job.text }),
                ),
                _ => {
                    // A job whose attachment was removed while it
                    // queued is dead; drop it and move on instead
                    // of losing every job behind it. A missing
                    // endpoint is transient: keep the job queued
                    // rather than stranding its attachment in
                    // Uploading with nothing left to drive it.
                    let Some((media_type, name)) = self
                        .composer
                        .drafts
                        .get(&job.key)
                        .and_then(|d| d.attachments.iter().find(|a| job_owns(&job, a)))
                        .map(|a| (a.media_type.clone(), a.name.clone()))
                    else {
                        continue;
                    };
                    let Ok(endpoint) = self.endpoint().cloned() else {
                        self.composer.uploads.push_front(job);
                        return None;
                    };
                    // Exactly one trailing `/ws` segment drops,
                    // as for the ticket/image HTTP bases.
                    let base = crate::daemon_http_base(&endpoint.ws_url);
                    Request::post_json(&format!("{base}/assets"), "")
                        .header("Authorization", &format!("Bearer {}", endpoint.token))
                        .header("Content-Type", &media_type)
                        .header("x-koko-filename", &name)
                        .body_from(job.local_path.clone())
                        .timeout(120_000)
                }
            };
            self.composer.upload_in_flight = Some(job);
            return Some(request);
        }
    }

    /// Folds an upload outcome; returns the next request, if any.
    pub fn fold_upload(&mut self, outcome: Outcome) -> Option<Request> {
        let job = self.composer.upload_in_flight.take()?;
        match job.stage {
            0 | 2 => {
                if crate::host::storage_response(outcome).is_ok() {
                    // Removed/replaced while copying: the
                    // copy is dead, queueing its upload
                    // would send the old file's bytes for
                    // whatever now holds the label.
                    if self.upload_job_live(&job) {
                        let mut next = job.clone();
                        next.stage = 1;
                        self.composer.uploads.push_front(next);
                    }
                } else {
                    self.fail_attachment(&job, "Couldn't read that file.");
                }
            }
            _ => {
                let resolved = match outcome {
                    Outcome::Response(resp) if resp.status == 200 || resp.status == 201 => {
                        // A blank asset id names no upload:
                        // Ready over it sends a junk id and
                        // restores as stale. Padded folds.
                        serde_json::from_slice::<koko_protocol::composer::AssetInfo>(&resp.body)
                            .ok()
                            .and_then(|mut asset| {
                                asset.id = canonical_id(&asset.id)?;
                                Some(asset)
                            })
                    }
                    Outcome::Response(resp) if resp.status == 413 => None,
                    _ => None,
                };
                match resolved {
                    Some(asset) => {
                        if let Some(draft) = self.composer.drafts.get_mut(&job.key)
                            && let Some(a) =
                                draft.attachments.iter_mut().find(|a| job_owns(&job, a))
                        {
                            a.asset_id = Some(asset.id.clone());
                            a.size = asset.size;
                            a.state = koko_core::composer::AttachmentState::Ready;
                        }
                        // Preview fetch for image tiles.
                        let _ = asset;
                    }
                    None => {
                        // Pasted-text failure puts the text back
                        // inline, unless the attachment was removed
                        // while the upload was in flight.
                        let still_attached = self.upload_job_live(&job);
                        if !job.text.is_empty() && still_attached {
                            // The caret and the editor belong
                            // to the draft now open: pasting
                            // back into a draft since left
                            // must neither splice at that
                            // draft's caret offset nor paint
                            // its text over the open editor.
                            // It appends to its own draft,
                            // where switching back finds it.
                            let active = self.composer_key() == job.key;
                            let caret = self.composer.caret;
                            let draft = self.composer.drafts.entry(job.key.clone()).or_default();
                            draft.attachments.retain(|a| !job_owns(&job, a));
                            let byte = if active {
                                koko_core::composer::utf16_to_byte(&draft.text, caret)
                            } else {
                                draft.text.len()
                            };
                            draft.text.insert_str(byte, &job.text);
                            if active {
                                let text = draft.text.clone();
                                self.restore_editor(text, caret + utf16_len(&job.text));
                            }
                        } else {
                            self.fail_attachment(&job, "Upload failed. Try again.");
                        }
                    }
                }
            }
        }
        self.composer.persist_dirty = true;
        self.announce();
        self.next_upload_request()
    }

    fn fail_attachment(&mut self, job: &UploadJob, message: &str) {
        if let Some(draft) = self.composer.drafts.get_mut(&job.key)
            && let Some(a) = draft.attachments.iter_mut().find(|a| job_owns(job, a))
        {
            a.state = koko_core::composer::AttachmentState::Failed(message.to_string());
        }
    }

    /// Removes an attachment from the draft.
    pub fn remove_attachment(&mut self, label: &str) {
        let key = self.composer_key();
        let mut removed = false;
        if let Some(draft) = self.composer.drafts.get_mut(&key) {
            let before = draft.attachments.len();
            draft.attachments.retain(|a| a.label != label);
            removed = draft.attachments.len() != before;
        }
        // Labels repeat across drafts (`image1` everywhere), so
        // only this draft's queued jobs are cancelled.
        let before = self.composer.uploads.len();
        self.composer
            .uploads
            .retain(|j| !(j.key == key && j.label == label));
        // A bogus label removes nothing and persists nothing.
        if removed || self.composer.uploads.len() != before {
            self.composer.persist_dirty = true;
        }
    }

    /// Re-attaches a stale/failed attachment from a fresh pick.
    pub fn reattach(&mut self, label: &str, path: &str, name: &str, size: u64, media: &str) {
        // An empty source path or name is no fresh pick:
        // applying it would wipe the attachment's name/size
        // and queue a copyFile from "".
        if path.trim().is_empty() || name.trim().is_empty() {
            return;
        }
        let key = self.composer_key();
        // Unique per reattach, as an add's copy path is:
        // a same-name reattach over an upload still in
        // flight would otherwise share its copy path and
        // let the old source settle the fresh pick.
        let seq = self.composer.upload_seq.wrapping_add(1);
        let local_path = format!(
            "app:/data/attachments/{}-{}-{}",
            label,
            seq,
            sanitize_name(name)
        );
        let found = if let Some(draft) = self.composer.drafts.get_mut(&key)
            && let Some(a) = draft.attachments.iter_mut().find(|a| a.label == label)
        {
            a.name = name.to_string();
            a.size = size;
            if !media.is_empty() {
                a.media_type = media.to_string();
            }
            a.asset_id = None;
            a.state = koko_core::composer::AttachmentState::Uploading;
            a.local_path = Some(local_path.clone());
            true
        } else {
            false
        };
        if !found {
            // Nothing to re-attach: queueing a job would upload
            // bytes for an attachment no draft owns.
            return;
        }
        self.composer.upload_seq = seq;
        // Replace any queued job for this attachment instead of
        // racing two uploads of it.
        self.composer
            .uploads
            .retain(|j| !(j.key == key && j.label == label));
        self.composer.uploads.push_back(UploadJob {
            key,
            label: label.to_string(),
            stage: 0,
            source: path.to_string(),
            local_path,
            text: String::new(),
        });
        self.composer.persist_dirty = true;
    }
}
