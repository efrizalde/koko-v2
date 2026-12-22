use serde::{Deserialize, Serialize};

/// The `machine` argument that reads every online machine.
pub const MACHINE_ALL: &str = "all";

/// Ids one machine contributed to a merged notes/tasks result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationSection {
    /// Contributing machine id.
    pub machine_id: String,
    /// Its name.
    pub machine_name: String,
    /// This machine's own section.
    #[serde(default)]
    pub is_self: bool,
    /// Note/task ids it contributed, in its order.
    #[serde(default)]
    pub ids: Vec<String>,
}

/// Why a machine was skipped in a federated read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FederationSkipReason {
    /// Offline.
    Offline,
    /// Paused.
    Paused,
    /// No federated reads on that daemon.
    Unsupported,
    /// Machine tools not allowed for this machine.
    Refused,
    /// No answer within the budget.
    TimedOut,
    /// Answered with an error.
    Failed,
    /// A reason this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(FederationSkipReason {
    "offline" => Offline,
    "paused" => Paused,
    "unsupported" => Unsupported,
    "refused" => Refused,
    "timed_out" => TimedOut,
    "failed" => Failed
});

// A future scope has no safe word to send back (widening it
// would move the item), so serialization fails instead of
// emitting "unknown" for the daemon to refuse.
impl Serialize for NoteScope {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let word = match self {
            Self::Global => "global",
            Self::Project => "project",
            Self::Thread => "thread",
            Self::Unknown => {
                return Err(serde::ser::Error::custom(
                    "unknown scope cannot be sent back",
                ));
            }
        };
        serializer.serialize_str(word)
    }
}

/// One skipped machine in a federated read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationSkipped {
    /// Machine id.
    pub machine_id: String,
    /// Its name.
    pub machine_name: String,
    /// Why it was skipped.
    pub reason: FederationSkipReason,
}

/// How a merged result was put together; absent single-machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Federation {
    /// This machine first, then others by name.
    #[serde(default)]
    pub sections: Vec<FederationSection>,
    /// Machines not included.
    #[serde(default)]
    pub skipped: Vec<FederationSkipped>,
    /// Ready-to-show footer, e.g. "x offline; its notes are not
    /// included".
    #[serde(default)]
    pub footer: Option<String>,
}

/// Where a note lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoteScope {
    /// Everywhere.
    Global,
    /// One project.
    Project,
    /// One thread.
    Thread,
    /// A scope this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(NoteScope {
    "global" => Global,
    "project" => Project,
    "thread" => Thread
});

/// Serde skip for an optional category: a future category
/// copied into create/update params omits it (no category /
/// leave unchanged) instead of sending the literal
/// `"unknown"` the daemon would refuse.
#[allow(
    clippy::trivially_copy_pass_by_ref,
    clippy::ref_option,
    reason = "serde skip_serializing_if signature"
)]
fn category_absent_or_unknown(category: &Option<NoteCategory>) -> bool {
    matches!(category, None | Some(NoteCategory::Unknown))
}

/// Serde skip for an optional project role: same rule as
/// [`category_absent_or_unknown`].
#[allow(
    clippy::trivially_copy_pass_by_ref,
    clippy::ref_option,
    reason = "serde skip_serializing_if signature"
)]
fn role_absent_or_unknown(role: &Option<ProjectNoteRole>) -> bool {
    matches!(role, None | Some(ProjectNoteRole::Unknown))
}

/// Checklist progress inside a note body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteChecklist {
    /// Checked items.
    #[serde(default)]
    pub done: u32,
    /// Total items.
    #[serde(default)]
    pub total: u32,
}

/// Special project-note roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectNoteRole {
    /// Project brief.
    Brief,
    /// Setup notes.
    Setup,
    /// A role this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ProjectNoteRole {
    "brief" => Brief,
    "setup" => Setup
});

/// Note category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteCategory {
    /// A preference.
    Preference,
    /// A decision (history).
    Decision,
    /// A convention.
    Convention,
    /// A gotcha (history).
    Gotcha,
    /// A category this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(NoteCategory {
    "preference" => Preference,
    "decision" => Decision,
    "convention" => Convention,
    "gotcha" => Gotcha
});

/// A note claim flagged stale against a path/commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaleInfo {
    /// Path the claim is about.
    pub path: String,
    /// Commit it was checked against.
    pub commit: String,
}

/// One note row (pinned galleries list these).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct NoteSummary {
    /// Note id.
    pub id: String,
    /// Scope.
    pub scope: NoteScope,
    /// Owning project (project/thread scope).
    #[serde(default)]
    pub project_id: Option<String>,
    /// Owning thread (thread scope).
    #[serde(default)]
    pub thread_id: Option<String>,
    /// Title.
    pub title: String,
    /// Body preview.
    #[serde(default)]
    pub preview: String,
    /// Checklist progress.
    #[serde(default)]
    pub checklist: NoteChecklist,
    /// Pinned (gallery).
    #[serde(default)]
    pub pinned: bool,
    /// Revision for guarded updates.
    #[serde(default)]
    pub revision: i64,
    /// RFC 3339 creation.
    #[serde(default)]
    pub created_at: String,
    /// RFC 3339 last update.
    #[serde(default)]
    pub updated_at: String,
    /// Soft-deleted since (Recently deleted, 30 days).
    #[serde(default)]
    pub deleted_at: Option<String>,
    /// Where it came from.
    #[serde(default)]
    pub origin: Option<String>,
    /// Thread that created it.
    #[serde(default)]
    pub created_by_thread: Option<String>,
    /// Brief/setup role for project notes.
    #[serde(default)]
    pub project_role: Option<ProjectNoteRole>,
    /// Category.
    #[serde(default)]
    pub category: Option<NoteCategory>,
    /// Stale-claim flag.
    #[serde(default)]
    pub stale: Option<StaleInfo>,
    /// No date could be derived.
    #[serde(default)]
    pub undated: bool,
}

/// A note with its body (summary flattened on the wire).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// Summary fields.
    #[serde(flatten)]
    pub summary: NoteSummary,
    /// Markdown body.
    #[serde(default)]
    pub body: String,
}

/// Params of `notes.list` / `tasks.items.list`: optional machine
/// (`"all"`, a name, or an id); absent is this machine only.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FederatedListParams {
    /// Machine selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

/// Result of `notes.list`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct NotesListResult {
    /// Notes.
    #[serde(default)]
    pub notes: Vec<NoteSummary>,
    /// History notes reach back to this time.
    #[serde(default)]
    pub history_since: Option<String>,
    /// Federation provenance, when merged.
    #[serde(default)]
    pub federation: Option<Federation>,
}

/// Params of `notes.get` (by id or by thread).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NotesGetParams {
    /// Note id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Thread whose note to read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// Result of `notes.get`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct NotesGetResult {
    /// The note, when it exists.
    #[serde(default)]
    pub note: Option<Note>,
}

/// Params of `notes.create`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesCreateParams {
    /// Scope.
    pub scope: NoteScope,
    /// Owning project (project scope).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Markdown body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Brief/setup role.
    #[serde(default, skip_serializing_if = "role_absent_or_unknown")]
    pub project_role: Option<ProjectNoteRole>,
    /// Category.
    #[serde(default, skip_serializing_if = "category_absent_or_unknown")]
    pub category: Option<NoteCategory>,
}

/// Params of `notes.update` (revision-guarded).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesUpdateParams {
    /// Note id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Thread whose note to update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Revision the edit started from.
    pub expected_revision: i64,
    /// New title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// New body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// New category.
    #[serde(default, skip_serializing_if = "category_absent_or_unknown")]
    pub category: Option<NoteCategory>,
    /// Clear the category.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clear_category: bool,
}

/// Params of `notes.pin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesPinParams {
    /// Note id.
    pub id: String,
    /// Pin or unpin.
    pub pinned: bool,
}

/// Params of `notes.move`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesMoveParams {
    /// Note id.
    pub id: String,
    /// Destination scope.
    pub scope: NoteScope,
    /// Destination project (project scope).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

/// Params naming one note (`notes.delete`/`restore`/`purge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesIdParams {
    /// Note id.
    pub id: String,
}

/// Params of `notes.search`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesSearchParams {
    /// Search text.
    pub query: String,
    /// Most hits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Machine selector (`"all"`/name/id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

/// One `notes.search` hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSearchHit {
    /// Note id.
    pub id: String,
    /// Matching excerpt.
    pub snippet: String,
}

/// Result of `notes.search`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct NotesSearchResult {
    /// Hits.
    #[serde(default)]
    pub results: Vec<NoteSearchHit>,
    /// Federation provenance, when merged.
    #[serde(default)]
    pub federation: Option<Federation>,
}

/// Stale notes needed before the tidy offer shows.
pub const NOTES_TIDY_THRESHOLD: u32 = 5;
/// Days a tidy-offer snooze lasts.
pub const NOTES_TIDY_SNOOZE_DAYS: i64 = 7;

/// Params of the `notes.tidy_*` calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesTidyParams {
    /// Project whose notes may be stale.
    pub project_id: String,
}

/// Result of `notes.tidy_offer` / `notes.tidy_snooze`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct TidyOffer {
    /// Stale note ids.
    #[serde(default)]
    pub stale: Vec<String>,
    /// Offer the tidy now.
    #[serde(default)]
    pub offer: bool,
    /// Offer snoozed until this RFC 3339 time.
    #[serde(default)]
    pub snoozed_until: Option<String>,
}

/// Result of `notes.tidy_start`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NotesTidyStartResult {
    /// Coordinator thread asked.
    pub thread_id: String,
    /// Notes handed over.
    pub notes: u32,
}

/// Params of the `notes.changed` notification.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct NotesChangedNotification {
    /// Changed note (upsert).
    #[serde(default)]
    pub note: Option<NoteSummary>,
    /// Purged note id.
    #[serde(default)]
    pub purged_id: Option<String>,
}
