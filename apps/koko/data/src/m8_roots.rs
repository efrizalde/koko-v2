//! M8 roots/browse/scan row values and scan selection (split from `lib.rs`).

use crate::*;

impl Koko {
    pub(crate) fn roots_rows_value(&self) -> Value {
        if self.m8_editor.kind != "roots" {
            return Value::list(vec![]);
        }
        Value::list(
            self.m8_editor
                .roots
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    shapes::RootRow {
                        key: i.to_string(),
                        id: r.id.clone().unwrap_or_default(),
                        alias: r.alias.clone().unwrap_or_default(),
                        path: r.path.clone(),
                        access: match r.access {
                            koko_protocol::projects::RootAccess::ReadWrite => "read/write",
                            _ => "read-only",
                        }
                        .to_string(),
                        problem: self
                            .m8_editor
                            .roots_problems
                            .get(i)
                            .cloned()
                            .unwrap_or_default(),
                        icon: self.row_icon(&r.path, RowEntry::Folder),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Folds a `projects.roots.preview` answer into the open
    /// folders editor: revision for the guarded apply, the
    /// candidate appended to the draft at the daemon-suggested
    /// access, or its problem shown. Answers for a different
    /// (or closed) editor drop instead of landing in it.
    pub(crate) fn fold_roots_preview(
        &mut self,
        preview: &koko_protocol::projects::ProjectsRootsPreviewResult,
    ) {
        if self.m8_editor.kind != "roots"
            || self.m8_editor.roots_preview_project != self.m8_editor.id
            || self.m8_editor.id.is_empty()
        {
            return;
        }
        self.m8_editor.roots_preview_project.clear();
        self.m8_editor.roots_revision = preview.revision;
        match preview.candidates.first() {
            Some(c) if c.problem.is_none() => {
                // Nested candidate identities fold canonical:
                // a padded path twins the drafted root and
                // appends a second draft at the suggested
                // (possibly wider) access; a blank path
                // names no folder and drafts nothing.
                let path = c
                    .canonical
                    .as_deref()
                    .and_then(canonical_id)
                    .or_else(|| canonical_id(&c.path));
                let Some(path) = path else {
                    self.m8_editor.preview.clear();
                    self.m8_editor.problems =
                        "The daemon returned no folder candidate.".to_string();
                    return;
                };
                let existing_id = c.existing_root_id.as_deref().and_then(canonical_id);
                let alias = canonical_id(&c.alias);
                // Already drafted (by saved id or path): keep the
                // draft row, whose access may already be narrower
                // than the preview suggests. Never widen silently.
                let drafted = self.m8_editor.roots.iter().any(|r| {
                    r.path.trim() == path
                        || (existing_id.is_some()
                            && r.id.as_deref().and_then(canonical_id) == existing_id)
                });
                if drafted {
                    self.m8_editor.preview = format!("{} is already in the folder list.", c.alias);
                } else {
                    self.m8_editor
                        .roots
                        .push(koko_protocol::projects::RootDraft {
                            id: existing_id,
                            path,
                            alias,
                            access: c.access,
                        });
                    self.m8_editor.preview = format!(
                        "Added {} ({}). Save folders to apply.",
                        c.alias,
                        if c.is_git { "git" } else { "folder" }
                    );
                }
                self.m8_editor.body.clear();
                self.m8_editor.problems.clear();
            }
            Some(c) => {
                self.m8_editor.preview.clear();
                self.m8_editor.problems = c
                    .problem
                    .as_ref()
                    .map(|p| p.message.clone())
                    .unwrap_or_default();
            }
            None => {
                self.m8_editor.preview.clear();
                self.m8_editor.problems = "The daemon returned no folder candidate.".to_string();
            }
        }
    }

    pub(crate) fn browse_rows(&self) -> Vec<shapes::BrowseRow> {
        if self.m8_editor.kind != "roots" {
            return Vec::new();
        }
        match &self.m8_browse {
            Some(browse) => browse
                .directories
                .iter()
                .enumerate()
                .map(|(i, d)| shapes::BrowseRow {
                    key: i.to_string(),
                    name: d.name.clone(),
                    path: d.path.clone(),
                    icon: self.row_icon(&d.name, RowEntry::Folder),
                })
                .collect(),
            None => Vec::new(),
        }
    }

    pub(crate) fn scan_rows(&self) -> Vec<shapes::ScanRow> {
        if self.m8_editor.kind != "roots" {
            return Vec::new();
        }
        let Some(scan) = &self.m8_scan else {
            return Vec::new();
        };
        let mut rows: Vec<shapes::ScanRow> = scan
            .candidates
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let mut detail = c.path.clone();
                if let Some(branch) = &c.branch {
                    detail.push_str(&format!(
                        " \u{b7} {branch}{}",
                        if c.detached { " (detached)" } else { "" }
                    ));
                }
                let badge = if let Some(parent) = &c.submodule_of {
                    format!("submodule of {parent}")
                } else if c.project_id.is_some() {
                    "already a project".to_string()
                } else if c.added {
                    "added".to_string()
                } else {
                    String::new()
                };
                shapes::ScanRow {
                    key: i.to_string(),
                    name: c.name.clone(),
                    path: c.path.clone(),
                    detail,
                    badge,
                    // Submodules are listed, not selectable.
                    pickable: c.submodule_of.is_none(),
                    selected: self.m8_scan_selected.iter().any(|p| p == &c.path),
                    icon: self.row_icon(&c.name, RowEntry::Folder),
                }
            })
            .collect();
        rows.extend(
            scan.rejected
                .iter()
                .enumerate()
                .map(|(i, r)| shapes::ScanRow {
                    key: format!("rejected-{i}"),
                    name: r.path.clone(),
                    path: r.path.clone(),
                    detail: r.reason.clone(),
                    badge: "rejected".to_string(),
                    pickable: false,
                    selected: false,
                    icon: self.row_icon(&r.path, RowEntry::Folder),
                }),
        );
        rows
    }

    pub(crate) fn scan_summary(&self) -> String {
        if self.m8_editor.kind != "roots" {
            return String::new();
        }
        match &self.m8_scan {
            Some(scan) => {
                let mut out = format!("{} \u{b7} {}", scan.name, scan.path);
                if scan.is_git {
                    out.push_str(" \u{b7} git");
                }
                if scan.existing_project_id.is_some() {
                    out.push_str(" \u{b7} already a project");
                }
                if scan.truncated {
                    out.push_str(" \u{b7} scan truncated");
                }
                out
            }
            None => String::new(),
        }
    }

    /// The editor project when a scan can select its group
    /// members: a group project whose own folder was scanned
    /// (member paths are relative to it). `projects.update`
    /// replaces members for groups only, so a single project
    /// cannot be converted from a scan here.
    pub(crate) fn scan_group_project(&self) -> Option<&koko_protocol::projects::ProjectDetail> {
        use koko_protocol::projects::ProjectKind;
        if self.m8_editor.kind != "roots" {
            return None;
        }
        let scan = self.m8_scan.as_ref()?;
        let project = self
            .m8
            .projects
            .iter()
            .find(|p| p.id == self.m8_editor.id)?;
        let same = scan.path.trim_end_matches('/') == project.path.trim_end_matches('/');
        (project.kind == ProjectKind::Group && same).then_some(project)
    }

    /// Whether this scan can create a new group project:
    /// the folder is not already a project (daemon-reported or
    /// a known project path) and has at least two member
    /// candidates. Single-to-group conversion has no wire
    /// call, so an existing single project's folder never
    /// qualifies.
    pub(crate) fn scan_can_create_group(&self) -> bool {
        if self.m8_editor.kind != "roots" {
            return false;
        }
        let Some(scan) = &self.m8_scan else {
            return false;
        };
        let known =
            self.m8.projects.iter().any(|project| {
                project.path.trim_end_matches('/') == scan.path.trim_end_matches('/')
            });
        !known && koko_core::projects::scan_can_create_group(scan)
    }

    /// Member selection is live for a group project's own scan
    /// (apply replaces members) and for a new-folder scan
    /// (confirm creates the group project).
    pub(crate) fn scan_selection_eligible(&self) -> bool {
        self.scan_group_project().is_some() || self.scan_can_create_group()
    }

    pub(crate) fn scan_members_note(&self) -> String {
        use koko_protocol::projects::ProjectKind;
        if self.m8_editor.kind != "roots" || self.m8_scan.is_none() {
            return String::new();
        }
        let Some(scan) = self.m8_scan.as_ref() else {
            return String::new();
        };
        let count = self.m8_scan_selected.len();
        let need = if count < 2 {
            " Select at least 2 members."
        } else {
            ""
        };
        if self.scan_group_project().is_some() {
            return format!(
                "{count} selected \u{b7} applying replaces the member list; \
                 current members outside this scan stay selected.{need}"
            );
        }
        if self.scan_can_create_group() {
            return format!(
                "{count} selected \u{b7} confirming creates a new group \
                 project at {} with these members.{need}",
                scan.path
            );
        }
        let existing = self.m8.projects.iter().find(|project| {
            scan.existing_project_id.as_deref() == Some(project.id.as_str())
                || project.path.trim_end_matches('/') == scan.path.trim_end_matches('/')
        });
        match existing {
            Some(project) if project.kind == ProjectKind::Group => format!(
                "This folder is already the group project {}; open its \
                 folders editor to change members. Picks here only fill \
                 the folder path.",
                project.name
            ),
            Some(_) => "This folder is already a single project; converting \
                        it to a group is not supported by the daemon \
                        protocol. Picks here only fill the folder path."
                .to_string(),
            None if scan.existing_project_id.is_some() => {
                "This folder is already a project; converting a single \
                 project to a group is not supported by the daemon \
                 protocol. Picks here only fill the folder path."
                    .to_string()
            }
            None => "Fewer than 2 member candidates here, so no group \
                     project can be created from this scan. Picks only \
                     fill the folder path."
                .to_string(),
        }
    }

    pub(crate) fn scan_can_apply_members(&self) -> bool {
        self.scan_group_project().is_some() && self.m8_scan_selected.len() >= 2
    }

    pub(crate) fn scan_can_confirm_group(&self) -> bool {
        self.scan_can_create_group() && self.m8_scan_selected.len() >= 2
    }

    /// Toggles one scan candidate in the member selection.
    /// Submodules and ineligible scans never toggle.
    pub(crate) fn toggle_scan_member(&mut self, path: &str) {
        if !self.scan_selection_eligible() {
            return;
        }
        let Some(scan) = &self.m8_scan else { return };
        let pickable = scan
            .candidates
            .iter()
            .any(|c| c.path == path && c.submodule_of.is_none());
        if !pickable {
            return;
        }
        if let Some(i) = self.m8_scan_selected.iter().position(|p| p == path) {
            self.m8_scan_selected.remove(i);
        } else {
            self.m8_scan_selected.push(path.to_string());
        }
    }

    /// Apply request for the scan selection, primary first
    /// (scan candidate order), then preserved members the scan
    /// did not list, in their previous order.
    pub(crate) fn scan_apply_members_request(&self) -> Option<projects::Request> {
        if !self.scan_can_apply_members() {
            return None;
        }
        let scan = self.m8_scan.as_ref()?;
        let mut members: Vec<String> = scan
            .candidates
            .iter()
            .filter(|c| self.m8_scan_selected.contains(&c.path))
            .map(|c| c.path.clone())
            .collect();
        for path in &self.m8_scan_selected {
            if !members.contains(path) {
                members.push(path.clone());
            }
        }
        projects::projects_update_members(&self.m8_editor.id, members)
    }

    /// Create-group request for a new-folder scan selection
    /// (`projects.add {kind: group, members}`).
    pub(crate) fn scan_create_group_request(&self) -> Option<projects::Request> {
        if !self.scan_can_confirm_group() {
            return None;
        }
        let scan = self.m8_scan.as_ref()?;
        projects::projects_add_group(scan, &self.m8_scan_selected)
    }

    /// Confirm request for the scan selection: replace a group
    /// project's members, or create the group project.
    pub(crate) fn scan_confirm_request(&self) -> Option<projects::Request> {
        self.scan_apply_members_request()
            .or_else(|| self.scan_create_group_request())
    }

    /// Folds a `projects.add` answer: upserts the project row
    /// and clears the scan that created it, so the same
    /// selection cannot be confirmed twice.
    pub(crate) fn fold_project_added(
        &mut self,
        mut project: koko_protocol::projects::ProjectDetail,
    ) {
        // The create answered, readable or not: settle
        // its counted call, or the scan-apply guard would
        // block every later confirm for that folder.
        self.settle_m8_mutation_call("projects.add");
        // A blank id names no project and lists no junk row;
        // a padded spelling updates the canonical row. A
        // junk answer also confirms nothing: it must not
        // clear the scan selection it never created.
        let Some(id) = canonical_id(&project.id) else {
            return;
        };
        // The added row stores the same nested identities
        // the list fold canonicalizes; storing it raw left
        // padded members/roots/coordinator overrides in
        // state until the next list answer replaced it.
        project = canonical_project_detail(project);
        project.id = id.clone();
        let added_path = project.path.clone();
        if let Some(existing) = self.m8.projects.iter_mut().find(|p| same_id(&p.id, &id)) {
            *existing = project;
        } else {
            self.m8.projects.push(project);
        }
        // Only the scan that created this project clears:
        // a scan of another folder opened since the confirm
        // (with its member selection) is not this answer's
        // to yank, and neither is an error shown since.
        if self
            .m8_scan
            .as_ref()
            .is_none_or(|scan| crate::helpers::canonical_folder_path(&scan.path) == added_path)
        {
            self.m8_scan = None;
            self.m8_scan_selected.clear();
            self.m8_error.clear();
        }
        self.announce();
    }

    /// Retry request; copy-large only after the confirm step.
    pub(crate) fn members_retry_request(
        &mut self,
        large: projects::LargeCopy,
    ) -> Option<projects::Request> {
        if !self.detail_can_retry()
            || (large == projects::LargeCopy::Copy && !self.m8_retry_confirm)
        {
            return None;
        }
        self.m8_retry_confirm = false;
        projects::projects_members_retry(&self.m8_detail_project, large)
    }
}
