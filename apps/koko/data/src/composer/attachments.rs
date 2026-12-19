//! Attachment add/paste/upload pipeline.

use super::*;

impl Koko {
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
        // Duplicate content/path refused with feedback.
        let duplicate = self.draft().is_some_and(|d| {
            d.attachments.iter().any(|a| {
                a.local_path.as_deref() == Some(path)
                    || (a.name == name && a.size == size && size > 0)
            })
        });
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
                let endpoint = self.endpoint().ok()?.clone();
                let base = endpoint
                    .ws_url
                    .replacen("ws://", "http://", 1)
                    .replacen("wss://", "https://", 1)
                    .trim_end_matches("/ws")
                    .to_string();
                let draft = self.composer.drafts.get(&job.key)?;
                let attachment = draft.attachments.iter().find(|a| a.label == job.label)?;
                Request::post_json(&format!("{base}/assets"), "")
                    .header("Authorization", &format!("Bearer {}", endpoint.token))
                    .header("Content-Type", &attachment.media_type)
                    .header("x-koko-filename", &attachment.name)
                    .body_from(job.local_path.clone())
                    .timeout(120_000)
            }
        };
        self.composer.upload_in_flight = Some(job);
        Some(request)
    }

    /// Folds an upload outcome; returns the next request, if any.
    pub fn fold_upload(&mut self, outcome: Outcome) -> Option<Request> {
        let job = self.composer.upload_in_flight.take()?;
        match job.stage {
            0 | 2 => {
                if crate::host::storage_response(outcome).is_ok() {
                    let mut next = job.clone();
                    next.stage = 1;
                    self.composer.uploads.push_front(next);
                } else {
                    self.fail_attachment(&job, "Couldn't read that file.");
                }
            }
            _ => {
                let resolved = match outcome {
                    Outcome::Response(resp) if resp.status == 200 || resp.status == 201 => {
                        serde_json::from_slice::<koko_protocol::composer::AssetInfo>(&resp.body)
                            .ok()
                    }
                    Outcome::Response(resp) if resp.status == 413 => None,
                    _ => None,
                };
                match resolved {
                    Some(asset) => {
                        if let Some(draft) = self.composer.drafts.get_mut(&job.key)
                            && let Some(a) =
                                draft.attachments.iter_mut().find(|a| a.label == job.label)
                        {
                            a.asset_id = Some(asset.id.clone());
                            a.size = asset.size;
                            a.state = koko_core::composer::AttachmentState::Ready;
                        }
                        // Preview fetch for image tiles.
                        let _ = asset;
                    }
                    None => {
                        // Pasted-text failure puts the text back inline.
                        if !job.text.is_empty() {
                            let caret = self.composer.caret;
                            let draft = self.composer.drafts.entry(job.key.clone()).or_default();
                            draft.attachments.retain(|a| a.label != job.label);
                            let byte = koko_core::composer::utf16_to_byte(&draft.text, caret);
                            draft.text.insert_str(byte, &job.text);
                            let text = draft.text.clone();
                            self.restore_editor(text, caret + utf16_len(&job.text));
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
            && let Some(a) = draft.attachments.iter_mut().find(|a| a.label == job.label)
        {
            a.state = koko_core::composer::AttachmentState::Failed(message.to_string());
        }
    }

    /// Removes an attachment from the draft.
    pub fn remove_attachment(&mut self, label: &str) {
        let key = self.composer_key();
        if let Some(draft) = self.composer.drafts.get_mut(&key) {
            draft.attachments.retain(|a| a.label != label);
        }
        self.composer.uploads.retain(|j| j.label != label);
        self.composer.persist_dirty = true;
    }

    /// Re-attaches a stale/failed attachment from a fresh pick.
    pub fn reattach(&mut self, label: &str, path: &str, name: &str, size: u64, media: &str) {
        let key = self.composer_key();
        let local_path = format!("app:/data/attachments/{}-{}", label, sanitize_name(name));
        if let Some(draft) = self.composer.drafts.get_mut(&key)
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
        }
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
