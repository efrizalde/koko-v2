//! Schedules: display status, ordering, timing labels, draft
//! validation, and templates. Split from `projects.rs`
//! verbatim; public paths are re-exported by the parent module.

use koko_protocol::projects::{
    Schedule, ScheduleDraft, ScheduleMachine, ScheduleRepoState, ScheduleTiming,
};

// ---- schedules ----

/// Display status of a schedule, most-actionable first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleStatus {
    /// Repository entry retired; history only.
    Retired,
    /// Repository entry invalid.
    Invalid,
    /// Needs approval (repo or chat proposal) before it runs.
    NeedsApproval,
    /// Auto-paused with a reason.
    Paused,
    /// Disabled by the person.
    Off,
    /// Waiting (busy kept thread, moved thread...).
    Waiting,
    /// Enabled and scheduled.
    Active,
}

impl ScheduleStatus {
    /// Wire/UI label (`needs-approval`, ...).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Waiting => "waiting",
            Self::Paused => "paused",
            Self::Off => "off",
            Self::NeedsApproval => "needs-approval",
            Self::Invalid => "invalid",
            Self::Retired => "retired",
        }
    }
}

/// Derives display status. Approval gates beat enabled: an
/// unapproved shared/proposed schedule never runs.
#[must_use]
pub fn schedule_status(schedule: &Schedule) -> ScheduleStatus {
    if let Some(repo) = &schedule.repo {
        match repo.state() {
            ScheduleRepoState::Retired => return ScheduleStatus::Retired,
            ScheduleRepoState::Invalid => return ScheduleStatus::Invalid,
            ScheduleRepoState::Pending | ScheduleRepoState::Changed => {
                return ScheduleStatus::NeedsApproval;
            }
            ScheduleRepoState::Approved => {}
        }
    }
    if schedule.proposal.as_ref().is_some_and(|p| !p.approved()) {
        return ScheduleStatus::NeedsApproval;
    }
    if schedule.paused_reason.is_some() {
        return ScheduleStatus::Paused;
    }
    if !schedule.enabled {
        return ScheduleStatus::Off;
    }
    if schedule.waiting_reason.is_some() || schedule.moved_thread.is_some() {
        return ScheduleStatus::Waiting;
    }
    ScheduleStatus::Active
}

/// Schedules in list order: needs-approval and paused first
/// (they want a decision), then active by next run, waiting,
/// off, retired last. Name breaks ties.
pub fn sort_schedules(schedules: &mut [&Schedule]) {
    fn rank(s: &Schedule) -> u8 {
        match schedule_status(s) {
            ScheduleStatus::NeedsApproval | ScheduleStatus::Invalid => 0,
            ScheduleStatus::Paused => 1,
            ScheduleStatus::Active => 2,
            ScheduleStatus::Waiting => 3,
            ScheduleStatus::Off => 4,
            ScheduleStatus::Retired => 5,
        }
    }
    // Next run by instant, not string (fractional seconds /
    // numeric offsets sort lexically wrong). No next run
    // still sorts first in its rank (the established
    // order) — a blank stamp names no run either; a dated
    // but unparseable stamp sorts after dated ones instead
    // of by its raw spelling.
    let next_run = |s: &Schedule| match s
        .next_run_at
        .as_deref()
        .and_then(crate::sidebar::parse_rfc3339_ms)
    {
        Some(ms) => (1, ms),
        None if s
            .next_run_at
            .as_deref()
            .is_none_or(|at| at.trim().is_empty()) =>
        {
            (0, 0)
        }
        None => (2, 0),
    };
    schedules.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| next_run(a).cmp(&next_run(b)))
            .then_with(|| {
                a.next_run_at
                    .as_deref()
                    .map(str::trim)
                    .cmp(&b.next_run_at.as_deref().map(str::trim))
            })
            .then_with(|| {
                a.name
                    .trim()
                    .to_lowercase()
                    .cmp(&b.name.trim().to_lowercase())
            })
            .then_with(|| a.id.trim().cmp(b.id.trim()))
    });
}

/// Human timing label ("Daily 09:00", "Mon Wed 08:30", ...).
#[must_use]
pub fn timing_label(timing: &ScheduleTiming) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    // Blank/padded wire text is no text: labels must not
    // carry dangling separators or padding.
    fn text(raw: &str) -> &str {
        raw.trim()
    }
    match timing {
        ScheduleTiming::Once { at } if text(at).is_empty() => "Once".to_string(),
        ScheduleTiming::Once { at } => format!("Once {}", text(at)),
        ScheduleTiming::EveryHours { hours, .. } => {
            if *hours == 1 {
                "Every hour".to_string()
            } else {
                format!("Every {hours} hours")
            }
        }
        ScheduleTiming::AfterFinish { minutes } => {
            format!("{minutes} min after each run finishes")
        }
        ScheduleTiming::Daily { time } if text(time).is_empty() => "Daily".to_string(),
        ScheduleTiming::Daily { time } => format!("Daily {}", text(time)),
        ScheduleTiming::Weekly { days, time } => {
            // A day listed twice is still one weekday, and
            // weekdays label in week order however the
            // daemon listed them.
            let mut valid: Vec<u8> = days.iter().copied().filter(|d| *d < 7).collect();
            valid.sort_unstable();
            valid.dedup();
            let names: Vec<&str> = valid
                .iter()
                .filter_map(|d| DAYS.get(usize::from(*d)).copied())
                .collect();
            let time = text(time);
            if names.is_empty() {
                // Every day out of range: name the cadence
                // rather than emit a leading-space label.
                if time.is_empty() {
                    "Weekly".to_string()
                } else {
                    format!("Weekly {time}")
                }
            } else if time.is_empty() {
                names.join(" ")
            } else {
                format!("{} {time}", names.join(" "))
            }
        }
        ScheduleTiming::Cron { expr } if text(expr).is_empty() => "Cron".to_string(),
        ScheduleTiming::Cron { expr } => format!("Cron {}", text(expr)),
        ScheduleTiming::Unknown => "Schedule".to_string(),
    }
}

/// Client-side draft checks the editor shows before saving.
/// The daemon remains the authority (preview validates timing).
#[must_use]
pub fn schedule_draft_problems(draft: &ScheduleDraft) -> Vec<String> {
    let mut problems = Vec::new();
    if draft.name.trim().is_empty() {
        problems.push("Give the schedule a name.".to_string());
    }
    if draft.prompt.trim().is_empty() && draft.script.as_deref().is_none_or(|s| s.trim().is_empty())
    {
        problems.push("Write the prompt each run sends.".to_string());
    }
    if draft.project_id.trim().is_empty() {
        problems.push("Choose a project.".to_string());
    }
    if draft.machine == ScheduleMachine::Unknown {
        // Like an unknown timing: re-sending the draft whole
        // would put {"kind":"unknown"} on the wire, which the
        // daemon refuses; guessing "home" could move the run.
        problems.push("This run machine needs a newer app to edit.".to_string());
    }
    match &draft.timing {
        ScheduleTiming::EveryHours { hours, .. } if *hours == 0 => {
            problems.push("Run at most once an hour.".to_string());
        }
        ScheduleTiming::AfterFinish { minutes } if *minutes == 0 => {
            problems.push("Wait at least a minute after each run.".to_string());
        }
        ScheduleTiming::Daily { time } if !valid_hhmm(time) => {
            problems.push("Use a 24-hour time like 09:00.".to_string());
        }
        ScheduleTiming::Weekly { days, time } => {
            if days.is_empty() || days.iter().any(|d| *d > 6) {
                problems.push("Choose at least one weekday.".to_string());
            }
            if !valid_hhmm(time) {
                problems.push("Use a 24-hour time like 09:00.".to_string());
            }
        }
        ScheduleTiming::Cron { expr } if !valid_cron(expr) => {
            problems.push("Cron needs five fields: minute hour day month weekday.".to_string());
        }
        ScheduleTiming::Unknown => {
            problems.push("This timing needs a newer app to edit.".to_string());
        }
        _ => {}
    }
    problems
}

fn valid_hhmm(time: &str) -> bool {
    // Padding around a wire time is not part of it, like
    // the label above already treats it.
    let Some((h, m)) = time.trim().split_once(':') else {
        return false;
    };
    // Digits only: u32 parsing alone accepts a leading
    // sign, so "+9:00" would pass as a wall-clock time.
    h.len() == 2
        && m.len() == 2
        && h.bytes().all(|b| b.is_ascii_digit())
        && m.bytes().all(|b| b.is_ascii_digit())
        && h.parse::<u32>().is_ok_and(|h| h < 24)
        && m.parse::<u32>().is_ok_and(|m| m < 60)
}

/// Five-field cron with each field in range. Field count
/// alone let "99 99 99 99 99" (and any five words) reach the
/// daemon as a saveable draft. Lists, ranges, steps, `*`,
/// month/weekday names, and `?` for day fields are the
/// spellings cron parsers share; anything else is refused
/// here rather than guessed at.
fn valid_cron(expr: &str) -> bool {
    const MONTHS: [&str; 12] = [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ];
    const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    // (low, high, names, first named value, `?` allowed)
    let fields: [(u32, u32, &[&str], u32, bool); 5] = [
        (0, 59, &[], 0, false),
        (0, 23, &[], 0, false),
        (1, 31, &[], 0, true),
        (1, 12, &MONTHS, 1, false),
        (0, 7, &DAYS, 0, true),
    ];
    let parts: Vec<&str> = expr.split_whitespace().collect();
    parts.len() == 5
        && parts.iter().zip(fields).all(|(field, spec)| {
            let (low, high, names, names_from, question) = spec;
            if *field == "?" {
                return question;
            }
            let value = |word: &str| -> Option<u32> {
                if !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit()) {
                    return word.parse().ok();
                }
                names
                    .iter()
                    .position(|name| word.eq_ignore_ascii_case(name))
                    .and_then(|index| u32::try_from(index).ok())
                    .map(|index| index + names_from)
            };
            field.split(',').all(|item| {
                let (base, step) = match item.split_once('/') {
                    Some((base, step)) => (base, Some(step)),
                    None => (item, None),
                };
                // A step of 0 (or a signed/huge one) never
                // advances; it is not a schedule.
                if step.is_some_and(|step| {
                    step.is_empty()
                        || !step.bytes().all(|b| b.is_ascii_digit())
                        || step.parse::<u32>().map_or(true, |step| step == 0)
                }) {
                    return false;
                }
                if base == "*" {
                    return true;
                }
                match base.split_once('-') {
                    Some((from, to)) => match (value(from), value(to)) {
                        (Some(from), Some(to)) => {
                            (low..=high).contains(&from) && (low..=high).contains(&to) && from <= to
                        }
                        _ => false,
                    },
                    None => value(base).is_some_and(|value| (low..=high).contains(&value)),
                }
            })
        })
}

/// A starter template the editor offers (0.2.5 #665). Applying
/// one only fills the draft; nothing is created until save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleTemplate {
    /// Template name.
    pub name: &'static str,
    /// Prompt it fills.
    pub prompt: &'static str,
    /// Timing it fills.
    pub timing: ScheduleTiming,
}

/// Built-in starter templates.
#[must_use]
pub fn schedule_templates() -> Vec<ScheduleTemplate> {
    vec![
        ScheduleTemplate {
            name: "Morning check",
            prompt: "Check the project: failing tests, open TODOs, and anything that changed since yesterday. Summarize briefly.",
            timing: ScheduleTiming::Daily {
                time: "09:00".to_string(),
            },
        },
        ScheduleTemplate {
            name: "Weekly review",
            prompt: "Review this week's changes in the project and summarize what landed, what is risky, and what to do next.",
            timing: ScheduleTiming::Weekly {
                days: vec![1],
                time: "09:00".to_string(),
            },
        },
        ScheduleTemplate {
            name: "Hourly watch",
            prompt: "Check whether anything in the project needs attention right now. Only report real problems.",
            timing: ScheduleTiming::AfterFinish { minutes: 60 },
        },
    ]
}
