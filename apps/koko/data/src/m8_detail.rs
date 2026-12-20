//! M8 project-detail row values: members, map, runs, search, tidy (split from `lib.rs`).

use crate::*;

impl Koko {
    /// Opens the members detail panel for one project and
    /// returns the status request to issue (the caller sends it
    /// through `send_m8`). Shared by the projects-page Members
    /// button and the sidebar Repositories menu action.
    pub(crate) fn begin_project_members(&mut self, id: &str) -> Option<projects::Request> {
        self.m8_retry_confirm = false;
        self.m8_detail_kind = "members".to_string();
        self.m8_detail_project = id.to_string();
        self.m8_members_project = id.to_string();
        self.m8_members = None;
        projects::projects_members_status(id)
    }

    pub(crate) fn member_rows(&self) -> Vec<shapes::MemberRow> {
        use koko_protocol::projects::MemberStatus;
        if self.m8_detail_kind != "members" || self.m8_members_project != self.m8_detail_project {
            return Vec::new();
        }
        let Some(status) = &self.m8_members else {
            return Vec::new();
        };
        let mut rows: Vec<shapes::MemberRow> = status
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let mut parts: Vec<String> = Vec::new();
                if let Some(branch) = &m.branch {
                    parts.push(format!(
                        "{branch}{}",
                        if m.detached { " (detached)" } else { "" }
                    ));
                }
                if m.dirty_files > 0 {
                    parts.push(format!("{} uncommitted", m.dirty_files));
                }
                if let Some(remote) = &m.remote_url {
                    parts.push(remote.clone());
                }
                if let Some(instructions) = &m.instructions {
                    parts.push(instructions.clone());
                }
                shapes::MemberRow {
                    key: i.to_string(),
                    name: m.name.clone(),
                    path: m.path.clone(),
                    status: match m.status {
                        MemberStatus::Ok => "ok",
                        MemberStatus::Missing => "missing",
                        MemberStatus::NotGit => "not a git repo",
                        MemberStatus::Unknown => "unknown",
                    }
                    .to_string(),
                    detail: parts.join(" \u{b7} "),
                    pending: false,
                    icon: self.row_icon(&m.name, RowEntry::Folder),
                }
            })
            .collect();
        rows.extend(status.pending.iter().enumerate().map(|(i, m)| {
            let mut parts: Vec<String> = Vec::new();
            if let Some(remote) = &m.remote_url {
                parts.push(remote.clone());
            }
            if let Some(message) = m
                .problem
                .as_ref()
                .and_then(|p| p.get("message"))
                .and_then(|v| v.as_str())
            {
                parts.push(message.to_string());
            }
            shapes::MemberRow {
                key: format!("pending-{i}"),
                name: m.name.clone(),
                path: m.path.clone(),
                status: "pending".to_string(),
                detail: parts.join(" \u{b7} "),
                pending: true,
                icon: self.row_icon(&m.name, RowEntry::Folder),
            }
        }));
        rows
    }

    /// Per-section caps on rendered map rows (80 total), so a
    /// long layout cannot starve commands/busy/removed; the
    /// summary says when any section was cut.
    const MAP_SECTION_CAPS: [usize; 5] = [20, 25, 15, 10, 10];

    pub(crate) fn map_rows(&self) -> Vec<shapes::MapRow> {
        if self.m8_detail_kind != "map" {
            return Vec::new();
        }
        let Some(result) = &self.m8_project_map else {
            return Vec::new();
        };
        if result.project_id != self.m8_detail_project {
            return Vec::new();
        }
        let map = &result.map;
        let mut sections: Vec<Vec<shapes::MapRow>> = vec![Vec::new(); 5];
        for repo in &map.repos {
            let mut detail = format!("{} \u{b7} {} files", repo.path, repo.files);
            if repo.truncated {
                detail.push_str(" (count truncated)");
            }
            if let Some(branch) = &repo.branch {
                detail.push_str(&format!(" \u{b7} {branch}"));
            }
            if let Some(default) = &repo.default_branch
                && repo.branch.as_deref() != Some(default.as_str())
            {
                detail.push_str(&format!(" \u{b7} lands on {default}"));
            }
            detail.push_str(&format!(
                " \u{b7} {}",
                repo.head.chars().take(7).collect::<String>()
            ));
            sections[0].push(shapes::MapRow {
                key: String::new(),
                title: repo.name.clone(),
                detail,
                badge: "repo".to_string(),
            });
        }
        for area in &map.layout {
            let mut detail = format!("{} \u{b7} {} files", area.repo, area.files);
            if let Some(manifest) = &area.manifest {
                detail.push_str(&format!(" \u{b7} {manifest}"));
            }
            if let Some(name) = &area.name {
                detail.push_str(&format!(" \u{b7} {name}"));
            }
            sections[1].push(shapes::MapRow {
                key: String::new(),
                title: area.path.clone(),
                detail,
                badge: "layout".to_string(),
            });
        }
        for command in &map.commands {
            sections[2].push(shapes::MapRow {
                key: String::new(),
                title: command.name.clone(),
                detail: format!(
                    "{} \u{b7} {} \u{b7} {}",
                    command.repo, command.source, command.run
                ),
                badge: "command".to_string(),
            });
        }
        for busy in &map.busy {
            sections[3].push(shapes::MapRow {
                key: String::new(),
                title: busy.path.clone(),
                detail: format!("{} \u{b7} {} commits in 30 days", busy.repo, busy.commits),
                badge: "busy".to_string(),
            });
        }
        for change in &map.removed {
            let mut detail = format!("{} \u{b7} {}", change.repo, change.date);
            if let Some(from) = &change.from {
                detail.push_str(&format!(" \u{b7} from {from}"));
            }
            detail.push_str(&format!(
                " \u{b7} {} \u{b7} {}",
                change.subject,
                change.commit.chars().take(7).collect::<String>()
            ));
            sections[4].push(shapes::MapRow {
                key: String::new(),
                title: change.path.clone(),
                detail,
                badge: change.kind.clone(),
            });
        }
        let mut rows: Vec<shapes::MapRow> = Vec::new();
        for (section, cap) in sections.into_iter().zip(Self::MAP_SECTION_CAPS) {
            for mut row in section.into_iter().take(cap) {
                row.key = format!("{}-{}", row.badge, rows.len());
                rows.push(row);
            }
        }
        rows
    }

    /// Runs panel rows: only the open schedule's folded history;
    /// a previous schedule's runs never show under a new title.
    pub(crate) fn schedule_run_rows(&self) -> Vec<shapes::ScheduleRunRow> {
        use koko_protocol::projects::{ScheduleRunOutcome as O, ScheduleRunTrigger as T};
        if self.m8_schedule_detail_id.is_empty()
            || self.m8_schedule_runs_for != self.m8_schedule_detail_id
        {
            return Vec::new();
        }
        self.m8_schedule_runs
            .iter()
            .map(|run| {
                let mut detail: Vec<String> = Vec::new();
                if run.occurrences > 1 {
                    detail.push(format!("{} occurrences", run.occurrences));
                }
                if run.queued {
                    detail.push("queued".to_string());
                }
                if !run.machine_name.is_empty() {
                    detail.push(run.machine_name.clone());
                }
                if let Some(reason) = &run.reason {
                    detail.push(reason.clone());
                }
                if let Some(late) = &run.late_note {
                    detail.push(late.clone());
                }
                if run.after_sleep {
                    detail.push("after sleep".to_string());
                }
                shapes::ScheduleRunRow {
                    key: run.id.clone(),
                    id: run.id.clone(),
                    outcome: match run.outcome {
                        O::Starting => "Starting",
                        O::Started => "Running",
                        O::Skipped => "Skipped",
                        O::Succeeded => "Succeeded",
                        O::Failed => "Failed",
                        O::Unknown => "Unknown",
                    }
                    .to_string(),
                    trigger: match run.trigger {
                        T::Scheduled => "scheduled",
                        T::CatchUp => "catch-up",
                        T::Manual => "manual",
                        T::Unknown => "unknown trigger",
                    }
                    .to_string(),
                    started_at: run.started_at.clone(),
                    detail: detail.join(" \u{b7} "),
                }
            })
            .collect()
    }

    pub(crate) fn schedule_runs_empty(&self) -> String {
        if self.m8_schedule_detail_id.is_empty() {
            return String::new();
        }
        if self.m8_schedule_runs_for != self.m8_schedule_detail_id {
            return "Loading run history\u{2026}".to_string();
        }
        if self.m8_schedule_runs.is_empty() {
            return "No runs recorded yet.".to_string();
        }
        String::new()
    }

    /// Notes search hits with the loaded note's title when known
    /// (a hit outside the loaded list keeps its id as title).
    pub(crate) fn note_search_rows(&self) -> Vec<shapes::NoteSearchRow> {
        if self.m8_note_search_query.trim().is_empty() {
            return Vec::new();
        }
        self.m8_note_search
            .iter()
            .map(|hit| shapes::NoteSearchRow {
                key: hit.id.clone(),
                id: hit.id.clone(),
                title: self
                    .m8
                    .notes
                    .iter()
                    .find(|n| n.id == hit.id)
                    .map_or_else(|| hit.id.clone(), |n| n.title.clone()),
                snippet: hit.snippet.clone(),
            })
            .collect()
    }

    /// Notes page empty line: loading copy before the first notes
    /// load lands, loaded-empty copy after; never "No notes yet."
    /// pre-load.
    pub(crate) fn notes_empty(&self) -> String {
        if !self.m8.notes_loaded {
            return "Loading notes\u{2026}".to_string();
        }
        if self.m8.notes.is_empty() {
            return "No notes yet.".to_string();
        }
        String::new()
    }

    pub(crate) fn note_search_empty(&self) -> String {
        if self.m8_note_search_query.trim().is_empty() {
            return String::new();
        }
        if self.m8_note_search_pending {
            return "Searching\u{2026}".to_string();
        }
        if self.m8_note_search.is_empty() {
            return "No notes match.".to_string();
        }
        String::new()
    }

    pub(crate) fn tidy_project_name(&self) -> String {
        if self.m8_tidy_project.is_empty() {
            return String::new();
        }
        self.m8
            .projects
            .iter()
            .find(|p| p.id == self.m8_tidy_project)
            .map_or_else(|| self.m8_tidy_project.clone(), |p| p.name.clone())
    }

    /// Tidy banner line; "" hides the banner. The offer buttons
    /// show only while the daemon says `offer`.
    pub(crate) fn tidy_summary(&self) -> String {
        if !self.m8_tidy_note.is_empty() {
            return self.m8_tidy_note.clone();
        }
        if self.m8_tidy_project.is_empty() {
            return String::new();
        }
        let name = self.tidy_project_name();
        match &self.m8_tidy_offer {
            None => format!("Checking stale notes in {name}\u{2026}"),
            Some(offer) if offer.offer => format!(
                "{} stale notes in {name} \u{2014} tidy them up?",
                offer.stale.len()
            ),
            Some(offer) => match &offer.snoozed_until {
                Some(until) => {
                    format!("Tidy for {name} snoozed until {until}.")
                }
                None if offer.stale.is_empty() => {
                    format!("No stale notes in {name}.")
                }
                None => format!(
                    "{} stale notes in {name}; no tidy offered yet.",
                    offer.stale.len()
                ),
            },
        }
    }

    pub(crate) fn detail_title(&self) -> String {
        if self.m8_detail_kind.is_empty() {
            return String::new();
        }
        let name = self
            .m8
            .projects
            .iter()
            .find(|p| p.id == self.m8_detail_project)
            .map_or_else(|| self.m8_detail_project.clone(), |p| p.name.clone());
        format!(
            "{name} {}",
            if self.m8_detail_kind == "map" {
                "map"
            } else {
                "members"
            }
        )
    }

    pub(crate) fn detail_summary(&self) -> String {
        match self.m8_detail_kind.as_str() {
            "members" => {
                if self.m8_members_project != self.m8_detail_project {
                    return "Loading\u{2026}".to_string();
                }
                match &self.m8_members {
                    Some(status) => {
                        let mut parts: Vec<String> = Vec::new();
                        if status.agents_md {
                            parts.push("AGENTS.md".to_string());
                        }
                        if status.claude_md {
                            parts.push("CLAUDE.md".to_string());
                        }
                        if !status.copy_candidates.is_empty() {
                            parts.push(format!(
                                "{} worktree-copy candidates",
                                status.copy_candidates.len()
                            ));
                        }
                        if !status.pending.is_empty() {
                            parts.push(format!("{} pending", status.pending.len()));
                        }
                        parts.join(" \u{b7} ")
                    }
                    None => "Loading\u{2026}".to_string(),
                }
            }
            "map" => match &self.m8_project_map {
                Some(result) if result.project_id == self.m8_detail_project => {
                    let map = &result.map;
                    let total = map.repos.len()
                        + map.layout.len()
                        + map.commands.len()
                        + map.busy.len()
                        + map.removed.len();
                    let mut out = format!(
                        "Built {} \u{b7} {} repos \u{b7} {} layout areas \u{b7} \
                         {} commands \u{b7} {} busy areas \u{b7} {} removed/renamed",
                        map.built_at,
                        map.repos.len(),
                        map.layout.len(),
                        map.commands.len(),
                        map.busy.len(),
                        map.removed.len()
                    );
                    let shown = self.map_rows().len();
                    if shown < total {
                        out.push_str(&format!(" \u{b7} showing {shown} of {total} rows"));
                    }
                    out
                }
                _ => "Loading\u{2026}".to_string(),
            },
            _ => String::new(),
        }
    }

    pub(crate) fn detail_can_retry(&self) -> bool {
        self.m8_detail_kind == "members"
            && self.m8_members_project == self.m8_detail_project
            && self
                .m8_members
                .as_ref()
                .is_some_and(|status| !status.pending.is_empty())
    }
}
