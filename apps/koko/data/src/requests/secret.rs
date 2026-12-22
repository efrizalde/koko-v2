//! Secret-catch card handlers.

use super::*;

impl Koko {
    /// Updates the secret-card value draft.
    pub fn secret_value(&mut self, text: String) {
        self.requests.secret_value = text;
        self.announce();
    }

    /// Toggles secret-card value reveal.
    pub fn secret_toggle_reveal(&mut self) {
        self.requests.secret_revealed = !self.requests.secret_revealed;
        self.announce();
    }

    /// Submits the secret/askpass card.
    pub fn secret_submit(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        let value = self.requests.secret_value.clone();
        if value.is_empty() {
            return Vec::new();
        }
        let response = if request
            .input
            .get("confirm")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            serde_json::json!({ "confirmed": true })
        } else if request
            .input
            .get("mode")
            .and_then(serde_json::Value::as_str)
            == Some("value")
        {
            serde_json::json!({ "value": value })
        } else {
            serde_json::json!({ "secret": value })
        };
        let frames = self.respond(&request.id, ApprovalDecision::Submit { response });
        // The draft clears only once a frame actually
        // issued: the answer floor, an answer already
        // sending, or a dropped offline frame refuses
        // the submit, and clearing first lost the typed
        // secret with nothing sent. On settle the card
        // fold clears it either way.
        if !frames.is_empty() {
            self.requests.secret_value.clear();
        }
        frames
    }

    /// Composer text changed: scan for a caught secret.
    pub fn secret_scan_text(&mut self, previous: &str, next: &str) {
        if let Some(catch) = &self.requests.secret_catch {
            self.requests.secret_catch = catch.relocate(next);
            if self.requests.secret_catch.is_some() {
                return;
            }
        }
        let kept = self.requests.secret_kept.clone();
        self.requests.secret_catch = SecretCatch::scan(previous, next, &kept);
        if let Some(catch) = &self.requests.secret_catch {
            self.requests.secret_name = catch.secret.name.clone();
        }
    }

    /// `Keep as text` on the secret-catch strip.
    pub fn secret_keep(&mut self) {
        if let Some(catch) = self.requests.secret_catch.take() {
            self.requests.secret_kept = catch.keep_as_text();
        }
        self.announce();
    }

    /// Opens the manual add-secret strip (palette entry).
    pub fn secret_manual_open(&mut self) {
        self.requests.manual_secret = true;
        self.requests.manual_value.clear();
        // A target check from an earlier strip must not veto
        // this one before its own target is checked, and an
        // earlier store's answer must not clear this strip.
        self.requests.secret_check = None;
        self.invalidate_surface("secrets.target");
        self.invalidate_surface("secrets.store");
        self.requests.secret_storing = false;
        if self.requests.secret_file.is_empty() {
            self.requests.secret_file = ".env.local".to_string();
        }
        self.announce();
    }

    /// Manual secret value draft.
    pub fn secret_manual_value_set(&mut self, text: String) {
        self.requests.manual_value = text;
        self.announce();
    }

    /// Closes the manual add-secret strip.
    pub fn secret_manual_cancel(&mut self) {
        self.invalidate_surface("secrets.target");
        self.invalidate_surface("secrets.store");
        self.requests.secret_storing = false;
        self.requests.manual_secret = false;
        self.requests.manual_value.clear();
        self.requests.secret_check = None;
        self.announce();
    }

    /// `Store privately` on the secret-catch strip.
    pub fn secret_store_open(&mut self) {
        if let Some(catch) = &mut self.requests.secret_catch {
            catch.open_name_form();
        }
        self.requests.secret_check = None;
        self.invalidate_surface("secrets.target");
        self.invalidate_surface("secrets.store");
        self.requests.secret_storing = false;
        if self.requests.secret_file.is_empty() {
            self.requests.secret_file = ".env.local".to_string();
        }
        self.announce();
    }

    /// Back from the secret name form.
    pub fn secret_store_cancel(&mut self) {
        if let Some(catch) = &mut self.requests.secret_catch {
            catch.cancel_name_form();
        }
        self.announce();
    }

    /// Secret-catch name draft.
    pub fn secret_name(&mut self, text: String) {
        self.requests.secret_name = text;
        // The check on file was for the old name (exists /
        // replaces are per name); it must not gate this one.
        self.requests.secret_check = None;
        self.invalidate_surface("secrets.target");
        self.announce();
    }

    /// Secret-catch target file draft; re-checks the target.
    pub fn secret_file(&mut self, store: &Store, text: String) -> Vec<String> {
        let _ = store;
        self.requests.secret_file = text;
        self.secret_check_target()
    }

    /// The canonical secret-store target, or `None` when it
    /// names nothing: padding is not part of the env name or
    /// the file, a blank name/file stores nowhere, and a name
    /// with inner whitespace is no env name (the `$NAME`
    /// replacement token would break). The drafts keep what
    /// was typed; only the wire/feedback spelling folds.
    fn secret_target(&self) -> Option<(String, String)> {
        let name = self.requests.secret_name.trim();
        let file = self.requests.secret_file.trim();
        if name.is_empty() || file.is_empty() || name.chars().any(char::is_whitespace) {
            return None;
        }
        Some((name.to_string(), file.to_string()))
    }

    /// Asks the daemon whether the secret target file is safe.
    pub fn secret_check_target(&mut self) -> Vec<String> {
        let target = self
            .composer_project()
            .and_then(|project| crate::canonical_id(&project))
            .zip(self.secret_target());
        let Some((project, (name, file))) = target else {
            // No check is issued for a blank target: the
            // previous verdict must not keep gating it.
            self.requests.secret_check = None;
            self.invalidate_surface("secrets.target");
            return Vec::new();
        };
        let tag = self.tagged_surface("secrets.target");
        self.link
            .surface_call(
                &tag,
                "secrets.target",
                serde_json::json!({
                    "project_id": project,
                    "file": file,
                    "name": name,
                }),
            )
            .send
    }

    /// Confirms storing the caught secret; replaces it in the
    /// draft with its `$NAME` token on success (the Surface event
    /// carries the outcome; see `requests_on_surface`).
    pub fn secret_confirm(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        // A second confirm while the first store is in
        // flight would write the same secret again; the
        // strip stays live until its answer folds, so
        // the guard lives here, not only in can_store.
        if self.requests.secret_storing {
            return Vec::new();
        }
        if self.requests.secret_check.is_some_and(|c| c.blocked()) {
            return Vec::new();
        }
        let Some(project) = self
            .composer_project()
            .and_then(|project| crate::canonical_id(&project))
        else {
            return Vec::new();
        };
        // A blank/junk target stores nowhere, whatever the
        // strip's can-store gate said when it rendered.
        let Some((name, file)) = self.secret_target() else {
            return Vec::new();
        };
        let value = if self.requests.manual_secret {
            if self.requests.manual_value.trim().is_empty() {
                return Vec::new();
            }
            self.requests.manual_value.clone()
        } else {
            let Some(catch) = &self.requests.secret_catch else {
                return Vec::new();
            };
            if catch.phase != SecretCatchPhase::Name {
                return Vec::new();
            }
            catch.secret.value.clone()
        };
        // Adopt the canonical spelling so the stored
        // feedback and `$NAME` replacement name the same
        // target the daemon was asked to write.
        self.requests.secret_name = name.clone();
        self.requests.secret_file = file.clone();
        let tag = self.tagged_surface("secrets.store");
        let frames = self
            .link
            .surface_call(
                &tag,
                "secrets.store",
                serde_json::json!({
                    "project_id": project,
                    "file": file,
                    "name": name,
                    "value": value,
                }),
            )
            .send;
        // Hold the guard only when a frame actually
        // issued: an offline confirm drops unsent and
        // must not wedge the strip until reconnect.
        self.requests.secret_storing = !frames.is_empty();
        frames
    }
}
