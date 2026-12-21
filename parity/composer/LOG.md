# M4 composer parity log

Method: reference captures (GPUIX app + kokod 0.1.6 on the seeded
daemon, 1280×820, both themes) vs the Exact app driven by the agent
driver at the same size, epoch pinned to the capture moment
(`capture/drive-composer.sh`). Compare percentages are the framework
compare (reference | screen).

## Finals (2026-12-10)

| State | Dark | Light |
|---|---|---|
| draft | 97.2 | 97.2 |
| mention-files | 95.6 | 96.0 |
| mention-filtered | 96.3 | 97.0 |
| mention-token | 96.6 | 97.0 |
| skills | 95.1 | 95.3 |
| commands | 95.5 | 96.0 |
| model-picker | 96.1 | 96.5 |
| model-filtered | 96.4 | 97.0 |
| permission-picker | 95.9 | 96.4 |
| effort | 95.3 | 96.5 |
| add-menu | 96.6 | 97.0 |
| thread-idle | 97.4 | 97.4 |
| thread-typed | 97.3 | 97.4 |
| thread-running | 94.4 | 94.6 |
| queue-tray | 94.4 | 94.5 |

Composer geometry matches the reference card (736×107 at the same
anchor, thread surface within 4px vertically).

## Diffs found and fixed during the rounds

- Free-chat `skills.list` sent an empty project id (daemon UUID
  parse error surfaced as composer feedback) — now sends the
  free-chat project id; `git.branches` is no longer called without
  a project.
- The @ filter chips showed in free chat; the reference shows them
  only when more than one mention kind can produce results (a
  project is required for files) — chips are now project-gated.
- The model pane was nearly empty until an agent was picked; the
  account catalog for the active agent now loads with
  `providers.list`.
- The thread composer collapsed to one editor row under
  `field-sizing: content`; the editor now carries the reference
  two-row minimum height.
- Placeholder ink was brighter than the reference's 40% muted
  label; the token now matches.
- The textarea showed a platform focus ring the reference does not
  have; suppressed via `:focus-visible`.

## Accepted differences

- thread-running / queue-tray: the largest diff region is the
  streaming prose block (M3 Markdown metrics), not the composer;
  the tray and Queue/Stop controls match.
- Model catalog contents differ by daemon account state: the
  reference capture's default agent is Codex (GPT-6.1-Sol) from its
  stored client defaults; the seeded daemon here defaults to
  Claude Code. The seeded Windows capture now seeds the same
  stored composer defaults (`scripts/parity/seed_composer_state.py`)
  so it renders the reference state; panel structure, search,
  sections, shortcuts and the effort slider match.
- Platform symbol glyphs stand in for the reference's custom icon
  set (standing M1 gap, unchanged).
- Effort-bar hover preview and completion-row hover highlight have
  no driver compare evidence (the agent has no hover op); both are
  implemented and covered by the keyboard paths.
- The composer card is opaque on Linux; frosted glass needs
  macOS/Windows (standing materials gap).
- Attachment upload shows "Uploading…" without a percentage: the
  host upload-progress stream requires a stream request the plain
  POST path does not use.
- Secret-catch, prompt stash, notes/tasks mention kinds and
  multi-machine delivery (machine picker, outbox) are deferred per
  the M4 plan; single-machine waiting/failed rendering is in place.
- Local slash-command handlers for surfaces that land in M5
  (settings, terminal, PR, activity, agents, sessions, resume,
  usage) list and dismiss correctly but report the surface as
  unavailable until M5 wires them.
