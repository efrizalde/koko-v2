use serde::{Deserialize, Serialize};

use crate::composer::PermissionMode;
use crate::model::ProviderInstance;

/// Where a repository keeps shared schedules, relative to the
/// project folder.
pub const REPO_SCHEDULES_FILE: &str = ".koko/schedules.json";

/// When a schedule runs. Wall-clock rules are read in the
/// schedule's `time_zone`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleTiming {
    /// One run at this RFC 3339 moment.
    Once {
        /// When.
        at: String,
    },
    /// Every `hours` elapsed hours counted from `from`.
    EveryHours {
        /// Interval hours.
        hours: u32,
        /// RFC 3339 anchor.
        from: String,
    },
    /// `minutes` after the previous run finishes.
    AfterFinish {
        /// Delay minutes.
        minutes: u32,
    },
    /// Every day at `time` (`HH:MM`).
    Daily {
        /// Wall-clock time.
        time: String,
    },
    /// On chosen weekdays (0 is Sunday) at `time`.
    Weekly {
        /// Weekdays, 0 = Sunday.
        days: Vec<u8>,
        /// Wall-clock time `HH:MM`.
        time: String,
    },
    /// Five-field cron line.
    Cron {
        /// Cron expression.
        expr: String,
    },
    /// A timing kind this client predates. Display-only: never
    /// send it back in a draft (the daemon would refuse it).
    Unknown,
}

impl<'de> Deserialize<'de> for ScheduleTiming {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Wire {
            Once { at: String },
            EveryHours { hours: u32, from: String },
            AfterFinish { minutes: u32 },
            Daily { time: String },
            Weekly { days: Vec<u8>, time: String },
            Cron { expr: String },
        }
        let wire = crate::decode_trimmed_tagged(
            deserializer,
            "kind",
            Some(&[
                "once",
                "every_hours",
                "after_finish",
                "daily",
                "weekly",
                "cron",
            ]),
        )?;
        Ok(match wire {
            None => Self::Unknown,
            Some(Wire::Once { at }) => Self::Once { at },
            Some(Wire::EveryHours { hours, from }) => Self::EveryHours { hours, from },
            Some(Wire::AfterFinish { minutes }) => Self::AfterFinish { minutes },
            Some(Wire::Daily { time }) => Self::Daily { time },
            Some(Wire::Weekly { days, time }) => Self::Weekly { days, time },
            Some(Wire::Cron { expr }) => Self::Cron { expr },
        })
    }
}

/// Which machine a run starts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleMachine {
    /// The schedule's home machine.
    Home,
    /// Always this network member.
    Fixed {
        /// Machine id.
        machine_id: String,
        /// Machine name at pick time.
        name: String,
    },
    /// Any online machine with the project, home first.
    Any,
    /// A machine kind this client predates.
    Unknown,
}

impl<'de> Deserialize<'de> for ScheduleMachine {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Wire {
            Home,
            Fixed { machine_id: String, name: String },
            Any,
        }
        let wire =
            crate::decode_trimmed_tagged(deserializer, "kind", Some(&["home", "fixed", "any"]))?;
        Ok(match wire {
            None => Self::Unknown,
            Some(Wire::Home) => Self::Home,
            Some(Wire::Fixed { machine_id, name }) => Self::Fixed { machine_id, name },
            Some(Wire::Any) => Self::Any,
        })
    }
}

// `Unknown` timing/machine values are display-only: there is
// no safe word to send back (guessing a timing or machine
// could move the run), so serialization fails instead of
// emitting {"kind":"unknown"} for the daemon to refuse.
impl Serialize for ScheduleTiming {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Wire<'a> {
            Once { at: &'a str },
            EveryHours { hours: u32, from: &'a str },
            AfterFinish { minutes: u32 },
            Daily { time: &'a str },
            Weekly { days: &'a [u8], time: &'a str },
            Cron { expr: &'a str },
        }
        let wire = match self {
            Self::Once { at } => Wire::Once { at },
            Self::EveryHours { hours, from } => Wire::EveryHours {
                hours: *hours,
                from,
            },
            Self::AfterFinish { minutes } => Wire::AfterFinish { minutes: *minutes },
            Self::Daily { time } => Wire::Daily { time },
            Self::Weekly { days, time } => Wire::Weekly { days, time },
            Self::Cron { expr } => Wire::Cron { expr },
            Self::Unknown => {
                return Err(serde::ser::Error::custom(
                    "unknown schedule timing cannot be sent back",
                ));
            }
        };
        wire.serialize(serializer)
    }
}

impl Serialize for ScheduleMachine {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Wire<'a> {
            Home,
            Fixed { machine_id: &'a str, name: &'a str },
            Any,
        }
        let wire = match self {
            Self::Home => Wire::Home,
            Self::Fixed { machine_id, name } => Wire::Fixed { machine_id, name },
            Self::Any => Wire::Any,
            Self::Unknown => {
                return Err(serde::ser::Error::custom(
                    "unknown schedule machine cannot be sent back",
                ));
            }
        };
        wire.serialize(serializer)
    }
}

/// Whether runs share one kept thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScheduleThreadPolicy {
    /// Every run is a message in one kept thread.
    Continue,
    /// Every run starts its own thread.
    #[default]
    NewEach,
    /// Kept thread, fresh agent session per run.
    FreshSession,
    /// A policy this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ScheduleThreadPolicy {
    "continue" => Continue,
    "new_each" => NewEach,
    "fresh_session" => FreshSession
});

impl ScheduleThreadPolicy {
    /// Whether runs keep one thread.
    #[must_use]
    pub fn keeps_thread(self) -> bool {
        matches!(self, Self::Continue | Self::FreshSession)
    }

    /// Wire string. `Unknown` reads as the new-each default, so
    /// it must never go back on the wire as the literal
    /// `"unknown"` a derive would emit (drafts are re-sent whole
    /// on update).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continue => "continue",
            Self::FreshSession => "fresh_session",
            Self::NewEach | Self::Unknown => "new_each",
        }
    }
}

impl Serialize for ScheduleThreadPolicy {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// How a run reaches a busy kept thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScheduleDelivery {
    /// Queue behind the running turn.
    #[default]
    Queue,
    /// Steer the running turn, or start when idle.
    SteerOrStart,
    /// A delivery this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ScheduleDelivery {
    "queue" => Queue,
    "steer_or_start" => SteerOrStart
});

impl ScheduleDelivery {
    /// Wire string. `Unknown` reads as the queue default, so it
    /// must never go back on the wire as the literal `"unknown"`
    /// a derive would emit (drafts are re-sent whole on update).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SteerOrStart => "steer_or_start",
            Self::Queue | Self::Unknown => "queue",
        }
    }
}

impl Serialize for ScheduleDelivery {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// What happens to runs missed while the daemon was down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScheduleMissed {
    /// Run once on return, however many were missed.
    #[default]
    RunOnce,
    /// Skip missed runs.
    Skip,
    /// A policy this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ScheduleMissed {
    "run_once" => RunOnce,
    "skip" => Skip
});

impl ScheduleMissed {
    /// Wire string. `Unknown` reads as the run-once default, so
    /// it must never go back on the wire as the literal
    /// `"unknown"` a derive would emit (drafts are re-sent whole
    /// on update).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::RunOnce | Self::Unknown => "run_once",
        }
    }
}

impl Serialize for ScheduleMissed {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The editable schedule shape (`schedules.create` params, and
/// inside `schedules.update`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ScheduleDraft {
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Prompt each run sends.
    #[serde(default)]
    pub prompt: String,
    /// Shell check run first; non-zero skips the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_run_check: Option<String>,
    /// Script-only run command (no thread).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Owning project.
    pub project_id: String,
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Effort value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Machine selection.
    pub machine: ScheduleMachine,
    /// Timing rule.
    pub timing: ScheduleTiming,
    /// IANA time zone for wall-clock rules.
    #[serde(default)]
    pub time_zone: String,
    /// Kept-thread policy.
    #[serde(default)]
    pub thread_policy: ScheduleThreadPolicy,
    /// Delivery to a busy kept thread.
    #[serde(default, skip_serializing_if = "ScheduleDelivery::is_queue")]
    pub delivery: ScheduleDelivery,
    /// Missed-run policy.
    #[serde(default)]
    pub missed: ScheduleMissed,
    /// Enabled on create.
    #[serde(default = "super::default_true")]
    pub enabled: bool,
}

impl ScheduleDelivery {
    #[allow(
        clippy::trivially_copy_pass_by_ref,
        reason = "uniform handler signature"
    )] // serde skip_serializing_if signature
    fn is_queue(&self) -> bool {
        // Unknown reads as queue, so it is omitted like the
        // default instead of being sent back explicitly.
        matches!(self, Self::Queue | Self::Unknown)
    }
}

/// A schedule proposed in chat, inert until approved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleProposal {
    /// Thread that proposed it.
    pub thread_id: String,
    /// RFC 3339 proposal time.
    pub proposed_at: String,
    /// Proposal revision.
    pub revision: u32,
    /// Content hash approval must name.
    pub content_hash: String,
    /// Hash the person approved, when approved.
    #[serde(default)]
    pub approved_hash: Option<String>,
}

impl ScheduleProposal {
    /// Whether the current content is approved.
    #[must_use]
    pub fn approved(&self) -> bool {
        !self.content_hash.is_empty()
            && self.approved_hash.as_deref() == Some(self.content_hash.as_str())
    }
}

/// Repository-shared schedule source (`.koko/schedules.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRepoSource {
    /// Entry key in the file.
    pub key: String,
    /// Entry content hash.
    pub content_hash: String,
    /// Hash approved on this machine.
    #[serde(default)]
    pub approved_hash: Option<String>,
    /// Entry left the file; never runs again.
    #[serde(default)]
    pub retired_at: Option<String>,
    /// Why the entry is invalid, when it is.
    #[serde(default)]
    pub problem: Option<String>,
}

/// Approval state of a repository-shared schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleRepoState {
    /// Never approved here.
    Pending,
    /// Approved content is current.
    Approved,
    /// Approved before, content changed since.
    Changed,
    /// Entry does not parse.
    Invalid,
    /// Entry left the file.
    Retired,
}

impl ScheduleRepoSource {
    /// Whether it may run on this machine.
    #[must_use]
    pub fn approved(&self) -> bool {
        self.retired_at.is_none()
            && self.problem.is_none()
            && !self.content_hash.is_empty()
            && self.approved_hash.as_deref() == Some(self.content_hash.as_str())
    }
    /// Derived approval state.
    #[must_use]
    pub fn state(&self) -> ScheduleRepoState {
        if self.retired_at.is_some() {
            ScheduleRepoState::Retired
        } else if self.problem.is_some() {
            // An entry that does not parse is invalid even when
            // its hash still matches a past approval.
            ScheduleRepoState::Invalid
        } else if self.approved() {
            ScheduleRepoState::Approved
        } else if self.content_hash.is_empty() {
            ScheduleRepoState::Invalid
        } else if self.approved_hash.is_some() {
            ScheduleRepoState::Changed
        } else {
            ScheduleRepoState::Pending
        }
    }
}

/// Where a kept thread moved to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedThreadTarget {
    /// Thread it became there.
    pub thread_id: String,
    /// Machine it moved to.
    #[serde(default)]
    pub machine_id: String,
    /// That machine's name when the move started.
    #[serde(default)]
    pub machine_name: String,
}

/// What started a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleRunTrigger {
    /// Due time reached.
    Scheduled,
    /// Missed-run catch-up.
    CatchUp,
    /// Run now.
    Manual,
    /// A trigger this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ScheduleRunTrigger {
    "scheduled" => Scheduled,
    "catch_up" => CatchUp,
    "manual" => Manual
});

/// How a run ended (or that it is still going).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleRunOutcome {
    /// Starting.
    Starting,
    /// Turn started.
    Started,
    /// Skipped (check, busy, moved...); `reason` says why.
    Skipped,
    /// Finished well.
    Succeeded,
    /// Finished badly.
    Failed,
    /// An outcome this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ScheduleRunOutcome {
    "starting" => Starting,
    "started" => Started,
    "skipped" => Skipped,
    "succeeded" => Succeeded,
    "failed" => Failed
});

/// One recorded schedule run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRun {
    /// Run id.
    pub id: String,
    /// Owning schedule.
    pub schedule_id: String,
    /// Due time this run covers.
    #[serde(default)]
    pub due_at: Option<String>,
    /// Occurrences folded into this run.
    #[serde(default = "one_u32")]
    pub occurrences: u32,
    /// What started it.
    pub trigger: ScheduleRunTrigger,
    /// RFC 3339 start.
    pub started_at: String,
    /// Machine it ran on.
    #[serde(default)]
    pub machine_id: String,
    /// That machine's name.
    #[serde(default)]
    pub machine_name: String,
    /// Thread the run used.
    #[serde(default)]
    pub thread_id: Option<String>,
    /// Outcome.
    pub outcome: ScheduleRunOutcome,
    /// Queued behind a running turn.
    #[serde(default)]
    pub queued: bool,
    /// Why it skipped/failed, in words.
    #[serde(default)]
    pub reason: Option<String>,
    /// Late-run wording, when it ran late.
    #[serde(default)]
    pub late_note: Option<String>,
    /// It ran after the machine woke from sleep.
    #[serde(default)]
    pub after_sleep: bool,
    /// RFC 3339 end.
    #[serde(default)]
    pub ended_at: Option<String>,
    /// Bounded pre-run check output.
    #[serde(default)]
    pub check_output: Option<String>,
    /// Bounded script output.
    #[serde(default)]
    pub output: Option<String>,
}

fn one_u32() -> u32 {
    1
}

/// A schedule as listed/stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct Schedule {
    /// Schedule id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Prompt each run sends.
    pub prompt: String,
    /// Pre-run check command.
    #[serde(default)]
    pub pre_run_check: Option<String>,
    /// Script-only command.
    #[serde(default)]
    pub script: Option<String>,
    /// Owning project.
    pub project_id: String,
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector.
    #[serde(default)]
    pub model: Option<String>,
    /// Effort value.
    #[serde(default)]
    pub effort: Option<String>,
    /// Permission mode.
    #[serde(default)]
    pub permission_mode: Option<PermissionMode>,
    /// Machine selection.
    pub machine: ScheduleMachine,
    /// Timing rule.
    pub timing: ScheduleTiming,
    /// IANA time zone.
    #[serde(default)]
    pub time_zone: String,
    /// Kept-thread policy.
    #[serde(default)]
    pub thread_policy: ScheduleThreadPolicy,
    /// Delivery to a busy kept thread.
    #[serde(default)]
    pub delivery: ScheduleDelivery,
    /// Missed-run policy.
    #[serde(default)]
    pub missed: ScheduleMissed,
    /// Enabled (paused schedules keep `enabled` with a reason).
    pub enabled: bool,
    /// Next due time, when one is computed.
    #[serde(default)]
    pub next_run_at: Option<String>,
    /// Kept thread, when the policy keeps one.
    #[serde(default)]
    pub thread_id: Option<String>,
    /// Machine the kept thread lives on.
    #[serde(default)]
    pub thread_machine_id: String,
    /// Most recent run.
    #[serde(default)]
    pub last_run: Option<ScheduleRun>,
    /// RFC 3339 creation.
    #[serde(default)]
    pub created_at: String,
    /// RFC 3339 last update.
    #[serde(default)]
    pub updated_at: String,
    /// Machine whose daemon owns this schedule.
    #[serde(default)]
    pub home_machine_id: String,
    /// Auto-pause reason (e.g. repeated permission blocks).
    #[serde(default)]
    pub paused_reason: Option<String>,
    /// Why the next run is waiting.
    #[serde(default)]
    pub waiting_reason: Option<String>,
    /// Kept thread moved elsewhere.
    #[serde(default)]
    pub moved_thread: Option<MovedThreadTarget>,
    /// Repository-shared source, when shared.
    #[serde(default)]
    pub repo: Option<ScheduleRepoSource>,
    /// Chat proposal state, when proposed.
    #[serde(default)]
    pub proposal: Option<ScheduleProposal>,
    /// Failed runs nobody has seen yet.
    #[serde(default)]
    pub unseen_failed_runs: u32,
}

impl Schedule {
    /// The editable draft of this schedule (for update/move).
    #[must_use]
    pub fn draft(&self) -> ScheduleDraft {
        ScheduleDraft {
            name: self.name.clone(),
            prompt: self.prompt.clone(),
            pre_run_check: self.pre_run_check.clone(),
            script: self.script.clone(),
            project_id: self.project_id.clone(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            permission_mode: self.permission_mode,
            machine: self.machine.clone(),
            timing: self.timing.clone(),
            time_zone: self.time_zone.clone(),
            thread_policy: self.thread_policy,
            delivery: self.delivery,
            missed: self.missed,
            enabled: self.enabled,
        }
    }
}

/// Params of `schedules.list`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SchedulesListParams {
    /// Only this project's schedules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

/// A repository schedules file that could not be read whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoScheduleProblem {
    /// Project whose file it is.
    pub project_id: String,
    /// File path.
    pub file: String,
    /// What is wrong.
    pub message: String,
}

/// Result of `schedules.list`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct SchedulesListResult {
    /// Schedules visible to this session.
    #[serde(default)]
    pub schedules: Vec<Schedule>,
    /// Daemon's time zone (editor default).
    #[serde(default)]
    pub time_zone: String,
    /// Shared-schedule file problems.
    #[serde(default)]
    pub repo_problems: Vec<RepoScheduleProblem>,
}

/// Params naming one schedule (`schedules.run`,
/// `schedules.mark_seen`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRef {
    /// Schedule id.
    pub id: String,
}

/// Params of `schedules.get`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesGetParams {
    /// Schedule id.
    pub id: String,
    /// Most runs to return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_limit: Option<u32>,
}

/// Result of `schedules.get`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScheduleDetail {
    /// The schedule.
    pub schedule: Schedule,
    /// Its runs, newest first.
    #[serde(default)]
    pub runs: Vec<ScheduleRun>,
}

/// Params of `schedules.update`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesUpdateParams {
    /// Schedule id.
    pub id: String,
    /// Replacement draft.
    pub draft: ScheduleDraft,
}

/// Params of `schedules.set_enabled`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulesSetEnabledParams {
    /// Schedule id.
    pub id: String,
    /// Pause (`false`) or resume (`true`).
    pub enabled: bool,
}

/// What deleting a schedule does with its run sessions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScheduleSessionsOnDelete {
    /// Keep run threads.
    #[default]
    Keep,
    /// Archive run threads.
    Archive,
    /// Delete run threads.
    Delete,
    /// A choice this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ScheduleSessionsOnDelete {
    "keep" => Keep,
    "archive" => Archive,
    "delete" => Delete
});

impl ScheduleSessionsOnDelete {
    /// Wire string. `Unknown` reads as the keep default, so it
    /// must never go back on the wire as the literal
    /// `"unknown"` a derive would emit (delete params are sent).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Delete => "delete",
            Self::Keep | Self::Unknown => "keep",
        }
    }
}

impl Serialize for ScheduleSessionsOnDelete {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Params of `schedules.delete`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesDeleteParams {
    /// Schedule id.
    pub id: String,
    /// Run-session handling.
    #[serde(default)]
    pub sessions: ScheduleSessionsOnDelete,
}

/// Result of `schedules.delete`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct SchedulesDeleteResult {
    /// Run sessions stopped.
    #[serde(default)]
    pub stopped: u32,
    /// Run sessions archived.
    #[serde(default)]
    pub archived: u32,
    /// Run sessions deleted.
    #[serde(default)]
    pub deleted: u32,
    /// Machines that could not be reached for cleanup.
    #[serde(default)]
    pub unreachable: Vec<String>,
}

/// Params of `schedules.keep_thread`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesKeepThreadParams {
    /// Schedule id.
    pub id: String,
    /// Thread to keep; absent for a fresh kept thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Machine that thread lives on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub machine_id: String,
}

/// Params of `schedules.move` (hand to the run machine).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesMoveParams {
    /// Schedule id.
    pub id: String,
    /// Destination machine id.
    pub machine_id: String,
    /// Edited draft to move with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<ScheduleDraft>,
}

/// Params of `schedules.preview`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesPreviewParams {
    /// Timing to preview.
    pub timing: ScheduleTiming,
    /// IANA time zone.
    #[serde(default)]
    pub time_zone: String,
    /// How many run times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

/// Result of `schedules.preview`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct SchedulesPreviewResult {
    /// Next run times, RFC 3339.
    #[serde(default)]
    pub times: Vec<String>,
    /// Why the timing is invalid, when it is.
    #[serde(default)]
    pub error: Option<String>,
}

/// Params of `schedules.approve` (names the content hash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulesApproveParams {
    /// Schedule id.
    pub id: String,
    /// Hash being approved; a change stops it again.
    pub content_hash: String,
}

/// Params of `schedules.share`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesShareParams {
    /// Schedule id.
    pub id: String,
    /// Entry key in the repository file; empty picks one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
}

/// Params of the `schedules.changed` notification.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct SchedulesChangedNotification {
    /// The changed schedule (upsert).
    #[serde(default)]
    pub schedule: Option<Schedule>,
    /// Deleted schedule id.
    #[serde(default)]
    pub deleted_id: Option<String>,
    /// Attention wording (e.g. auto-pause), when raised.
    #[serde(default)]
    pub attention: Option<String>,
}

// ---- notes and tasks (federated: owning-machine routing) ----
