# M8 — Projects, sidebar catch-up, schedules, notes/tasks, search

Baseline: koko-v2 `5b745c6` (M1–M4). Reference: koko main
`b482d8f` (v0.3.2). Audit source: `docs/alignment-2026-12-19.md`
(roadmap branch) plus main's protocol crate at that commit —
`methods.rs` projects/threads/notes/tasks sections, `model.rs`
`Project`/`Thread`, `schedule.rs`, `shared_state.rs` federation,
`fork.rs` side chats.

## Current state (2026-12-20, integration branch)

Typed M8 link events fold into `ProjectsState`; schedules,
notes, and tasks pages render with run/pause/delete,
pin/delete, and delete, and the schedule/note/task editor is
mounted (`answer_m8_editor` + `m8_state` issue
`schedules.create/update`, `notes.create/update`,
`tasks.items.create/update` through the typed link); the
sidebar search button opens the history palette
(Active/Archived/All) with decode failures surfaced and stale answers dropped; rail navigation refreshes
the lists. The Changes panel now issues `git.log` (all
branches, searchable) through the typed link and renders the
folded commit graph as lane strips with refs/HEAD/merge marks;
stale graph searches drop in the link like palette searches,
and a previous thread's page never shows. Lane diagonals are
not drawn. Paging beyond the first page is wired in the UI
(below): graph footer and find bar both grow a load-more
affordance. The
folders editor mounts
roots preview/apply (revision shown, apply revision-guarded,
preview candidates append at the daemon-suggested access and
never widen an already-drafted narrower grant), plus
`projects.browse` directory picking and `projects.scan_repos`
candidate picking (submodules/rejected listed, not selectable)
feeding the same path field. Per-project Members/Map buttons
mount `projects.members.status` (live + pending rows,
`members.retry` when pending, status re-asked after retry)
and `projects.map` (repo/layout/command/busy/removed-renamed
rows, per-section caps totalling 80 with the cut noted in the
summary); results only render for the project they were asked
for. Scanning a group project's own folder in the folders
editor preselects its current members (including any the scan
did not list, so they are not silently dropped); candidates
toggle as members (submodules never selectable) and Apply
replaces the member list via `projects.update {members}`
(primary first, at least 2), with status re-asked after.
`members.retry` copy-large sits behind an explicit confirm
(plain retry still omits `copy_large`). Creating a group from
a scan is mounted in the folders editor: scanning a folder
that is not already a project lets candidates toggle as
members (submodules never selectable, at least 2, scan order
primary first) and confirming issues
`projects.add {path, kind: group, members}` through the typed
M8 link; the answer folds as a typed `ProjectAdded` event
(upsert + scan cleared + project list refreshed) and failures
surface in the editor. Converting a single project to a group
is still not possible and is not faked: `projects.update`
replaces members for groups only and has no kind field, and
`projects.add` is idempotent per path, so scanning an existing
single project's folder keeps selection off and the editor
says why. The add-project picker now has the same group scan
step: a Single/Group mode toggle on the browse step (shell
adds only; onboarding still picks an import candidate),
"Scan this folder" issues `projects.scan_repos`, candidates
toggle as members (submodules/rejected listed, not
selectable, at least 2, scan order primary first), and
confirming issues `projects.add {path, kind: group, members}`
through the surface call; the answer closes the picker,
refreshes projects, and drafts into the new group, failures
surface in the dialog, and Back drops the scan (a late scan
answer after Back/close never folds). An already-project
folder shows the conversion note and cannot confirm. The
repositories menu action navigates to the schedules rail page
and opens the members detail panel (`begin_project_members`,
shared with the projects-page Members button, which keeps its
toggle), and the Activity dock panel issues `terminals.list`
so existing terminals load, not only ones created this
session, and listed terminals subscribe on list
(`27ed320`): each unsubscribed terminal subscribes
once, already-subscribed ones are never re-asked, and
a refused subscribe, disconnect, or close clears +
stales the flag so the next list retries instead of
trusting a silent tab. The dock Notes panel is wired to daemon notes
(`aac5455`): rows come from the folded `notes.list` state
(re-listed when the panel is chosen) — the selected thread's
notes, its project's and the Coordinator project's notes
(brief labelled), and global notes via `notes_in_scope`,
pinned first then most recently updated, with scope/preview
detail and checklist/pinned badges; other projects'/threads',
unknown-scope, and soft-deleted notes stay out. Loading is
distinct from loaded-empty (`6057109`): before the first
`notes.list` answer folds the panel shows an inert "Loading
notes…" status row, a failed list shows "Couldn't load
notes." with the failure detail until a list answers, and
only a loaded-empty panel reads "No notes for this thread
yet." (in-scope notes always win over the status row, so a
re-list failure keeps folded notes visible). Opening a row
(or the Project panel brief row, inert with "No brief saved
yet." only once loaded with no brief note) opens the note in the
Notes-page editor and fetches `notes.get`; a bogus id opens
nothing. The schedules page list is height-capped (352px,
176px while the editor is open; `27defc7`) instead of
flex-stretching over the runs/Projects sections below it.
The slice notes below are history.

Paging beyond the first page now exists at core+client level
for all three paged reads. `git.log` and `threads.find` page
by offset, `threads.search` by cursor. Core states
(`GitLogState`, projects `FindState`, find-bar `FindState`,
`HistorySearchState`) record the search params, issue the
next-page effect, append with dedupe (hash for commits,
seq/item/offset for find hits, thread id for search hits —
offset/cursor shift between pages repeats the tail), advance
by the raw fetched count, drop pages folded at an unexpected
offset, stop on an empty page even when the daemon still
claims more, and keep the offset/cursor after a failure so
the same page retries. The link echoes the requested offset
on new `GitLogPage`/`ThreadFindPage` events (first pages keep
the replace events), and `threads.find` answers now stale-drop
in the link like palette/graph searches, so a next page from
a restarted search never folds. History search paging was
already wired in the shell (`loadMoreSearch`); core now also
ignores a late page with nothing in flight instead of
rewinding the cursor. The shell wiring landed after: the
graph fetch records params via
`ProjectsState::begin_git_log`, `GitLogPage`/`ThreadFindPage`
fold append-only (stale offset/thread drop, find index kept),
`M8CallFailed` for `git.log`/`threads.find` clears loading
while keeping `has_more`/`truncated` and the offset so the
affordance retries the same page, and both surfaces grow a
load-more button (graph footer gated on recorded
thread+query+`has_more`, find bar on `truncated` via the new
`FindState.hasMore` shape field). The find bar now issues
through the typed M8 link instead of a surface call, so
restarted searches stale-drop in the link; reopening the bar
or toggling case re-issues as a fresh search so a previous
search's page cannot append. A restarted graph search clears
`has_more` until its first page folds, so a failed first page
never offers a next page at the previous graph's offset. The
dock history fetch records its own unsearched params
(current branch, limit 50) through `begin_git_log` like the
graph fetch, so its folded page seeds paging with the query
it actually ran: load-more pages that same query, the graph
footer stays closed while a graph search text differs from
it, and recording supersedes any graph page in flight (a
page that still folds drops on the unexpected offset).

Typed link events now also cover the remaining read answers
that used to drop to `M8CallDone`: `schedules.get` (upserts
the schedule, keeps run history), `tasks.items.get`
(upserts), `notes.search` (latest-query only, stale answers
drop in the link like palette search), `notes.tidy_offer`/
`snooze`, and `projects.roots.preview` / `browse` /
`scan_repos` / `members.status` / `map` (folded into shell
state and mounted: folders editor + project detail panel).
Preview answers fold in `fold_m8_detail`; an earlier editor
arm in `fold` was unreachable behind that interception, so
previewed folders silently never landed until this slice.
The three folded-but-unmounted answers now render:
`schedules.get` run history behind a per-schedule Runs panel
(rows gate on the schedule they were asked for, so a previous
schedule's history never shows under a new title; empty and
loading states are distinct), `notes.search` behind a notes
page search box (latest-query stale-drop unchanged; hits show
the loaded note's title, an unloaded hit keeps its id; Edit
opens the note editor), and `notes.tidy_offer` behind
per-project stale-note checks on the notes page (offer banner
with Tidy now = `notes.tidy_start` and Snooze 7 days =
`notes.tidy_snooze`, whose answer re-folds as the updated
offer; a started tidy claims only the hand-over, since the
Coordinator thread id rides the untyped answer). Failed
get/search/offer asks clear their loading lines and surface
on the page error.
The notes page groups rows by scope (global, each project's,
thread, unknown-scope last; pinned then recency inside a
group) and labels each row with its scope, naming the owning
project/thread when loaded. Its empty line is
loading-aware (`e613a6b`): "Loading notes…" before the
first notes load lands, "No notes yet." only once loaded
empty. A timed snooze that wakes owes
one reminder toast ("Snooze ended — this thread is back."):
the seen `snooze_woke_at` per thread persists in sidebar UI
state, the first scan on a fresh client seeds historical
wakes silently, and a wake that lands while the app is closed
reminds on next launch. The open thread records seen without
a toast.

`threads.update` / `threads.fork` issued through `call_m8`
answer `ThreadUpdated` / `ThreadCreated` with `ThreadOrg`
decoded from the same payload, so org actions (settle/tags/
snooze/pin) fold immediately instead of waiting on the
`thread_updated` event. Remaining untyped M8 answers are
mutations, which answer `M8CallDone` and re-list.

## What main has that M2 did not

- Projects/Activity sidebar views, settle/reopen, per-thread
  dock + Thread details, side chats (0.2.0 #453/#466); side
  chats start read-only/`supervised` with promote (0.2.5 #631).
  On the wire a side chat is `threads.fork {side_chat: true}`
  and `Thread.forked_from.side_chat`.
- Multi-folder projects (#997, 0.3.0 #1011/#1027/#1032/#1035/
  #1038): group members plus additional roots anywhere, with
  `projects.roots.preview` / revision-guarded
  `projects.roots.apply`, per-root access that can only narrow,
  `projects.scan_repos`, `projects.members.status/retry`,
  `projects.map`, `projects.instructions.create`,
  `projects.provision*`.
- Thread tags (max 8 × 24 chars, daemon-normalized), snooze
  with Undo (timed or indefinite, early wake on
  approval/question/failure/new message, one wake reminder),
  archive finished children with parent (`archived_with`),
  hide empty projects, stable running order (0.2.4–0.2.7).
- Palette Active/Archived/All tabs (0.2.3 #512); full
  thread-history search with dates, `has_changes`, cursor
  paging (0.2.5 #703); `threads.find` over the whole persisted
  history; commit-history branch graph with search
  (`git.log` lanes, 0.3.0 #1018).
- Schedules CRUD + run/preview/move/approve/share/mark-seen,
  repo-shared schedules in `.koko/schedules.json` gated by
  content-hash approval, chat proposals, auto-pause reasons,
  unseen failed runs (0.2.4–0.2.7).
- Notes/tasks pinned galleries, scopes, revision-guarded
  edits, soft delete/restore/purge, tidy offers, task board
  statuses/ranks/runs, federated cross-machine list/search
  with owning-machine sections (0.2.4 #565, 0.1.10 #247).

## This slice (historical, superseded by Current state above)

- `koko-protocol::projects`: method/notification registry and
  codecs for all of the above. Unknown fields ignored, unknown
  enum/timing kinds decode as `Unknown`, present-or-null
  distinguishes "leave it" from "clear it" (`worktrees_default`,
  `coordinator`, `snoozed_until`). `ProjectDetail` and
  `ThreadOrg` decode the full rows the M2 summaries subset.
- `koko-core::projects`: Activity grouping (needs-attention /
  working with stable order / recent / snoozed / settled),
  settle refusals mirroring the daemon, org-action effects
  (settle/reopen/tags/snooze/wake/promote), side-chat and
  archived-with lookups, hide-empty + tag counts, project
  folder listing, root-draft checks, access narrowing, palette
  params, history/find paging state, commit-graph row clamps,
  schedule status/order/timing labels/draft checks/templates,
  notes/tasks ordering, and `ProjectsState` folds for
  `*.changed` notifications.
- `apps/koko/data/src/projects.rs`: Contract-ready JSON rows
  and one request builder per user action. No Exact types.

## Known gaps (not claimed)

Re-audited 2026-12-19 against HEAD after the integration
rounds mounted the UI. The earlier version of this section
("No UI: `app.contract` is untouched", typed link events not
yet landed, `ThreadOrg` not decoded) is superseded: the
contract carries schedules/notes/tasks pages and resources,
typed M8 link events fold every read answer above, and
`threads.update`/`threads.fork` answers decode `ThreadOrg`
from the same payload (`koko-client::link::m8::decode_org`).
What is genuinely still open:

- Parity re-capture vs v0.3.2 is still owed for the sidebar
  and projects surfaces before any 1:1 claim; it needs a
  running host and reference captures.
- Converting a single project to a group has no daemon wire
  call (see Current state); not faked client-side.
- Provisioning (`projects.provision*`) is method-name
  constants only in `koko-protocol` — no plan/status shapes
  and no callers yet; `projects.instructions.create` has a
  result shape (`ProjectsInstructionsCreateResult`) but no
  caller. They land with the machines milestone.
- Commit-graph lane diagonals are not drawn (lane strips
  with refs/HEAD/merge marks only).
- Perf: row builders are O(n log n) over already-loaded
  lists; painted scroll/idle ADR 0001 budgets are still
  unmeasured on a real host.

## Round 2 (local-only mounting prep, historical)

Superseded by Current state above: typed link events landed,
the pages mounted, and org fields fold. Kept as slice history;
the "still drops / still no UI" statements below describe that
round, not HEAD.

- `koko_core::sidebar::ThreadWithOrg`: decodes `ThreadSummary`
  and `ThreadOrg` from the same thread JSON object (list wrapper
  or bare array; malformed org falls back to unorganized, never
  loses the row), plus `org_map`. This is the fold point for the
  link slice that still drops org fields. `is_snoozed` now lives
  in `sidebar` (projects delegates) so Projects/Activity agree.
- Sidebar rows carry the overlay: `SidebarInput` gains `org` +
  `now_ms`, thread rows gain `tags` / `side_chat` / `snoozed`,
  and sidebar search matches tags. The data crate holds the org
  map (pruned with its threads) and passes it through; the M2
  Contract shape is unchanged, so chips mount with its extension.
- Mountable rows in `koko_core::projects`: `project_rows`
  (folder/root/thread/attention counts, roots revision),
  `schedule_rows` (project name, unified reason, actionable),
  `search_rows` (archived/matched-at/tags superset of the M2
  palette hit). Data JSON mirrors them (`project_rows_json`,
  extended `schedule_rows_json`, `search_rows_json`,
  `find_rows_json`) with `key` on every row.
- Still no dead UI: no Contract page/resource was added for
  schedules/projects/search, because typed link events do not
  yet fold those payloads into `ProjectsState`. Mounting is now
  shape extension + resource wiring once events land.
- `FindState` dedupe vs PR #5: resolved by coexistence at
  HEAD — `koko_core::find::FindState` is the find-bar state
  and `koko_core::projects::FindState` the projects find
  paging state; both are in tree and serve different
  surfaces, so neither re-exports the other.
