# M4 plan — Composer

Scope: text editing (multiline, IME composition), attachments,
@/$// mentions and commands, the send path (draft create,
send, queue, steer, stop), model/effort/permission pickers,
context ring, draft persistence, and send-failed/waiting
states. Research: composer protocol + reference behavior
spec (protocol gaps, token→part assembly, pending-send model,
picker data sources) completed 2026-12-10.

Key findings the plan builds on:

- The reference composer is a plain-text source editor with
  atomic token chips — no Markdown WYSIWYG. The shell uses a
  plain `textarea` + `decorations`, not `markup="markdown"`
  (which degrades to plain source on Linux/Windows/Android).
- Send-while-running is not `threads.send` (the daemon rejects
  it with THREAD_BUSY): Enter queues via `queue.add`,
  Cmd+Enter steers via `threads.steer` on steerable providers.
- Attachments upload as raw bytes to `POST /assets`; on the
  Linux host the file routes are the XDG picker and drag-drop
  (live file-input and paste-files are unavailable there).
- The completion popover anchors to the composer card, not the
  caret.

## Steps

1. **Reference captures**: composer states at 1280×820
   light+dark — draft composer, thread composer idle / running
   / Queue, model + effort + permission pickers, @/$//
   popovers, attachment tiles, send-failed/waiting.
2. **Protocol**: fix `MediaRef` wire shape; add
   `threads.create/send/steer/update`, `queue.*`,
   `threads.target.get/set`, `threads.permissions.apply`,
   `providers.list` + accounts catalog, `files.search`,
   `skills.list`, `git.branches`, typed `ProviderCommand` /
   `ProviderUsage` / `AssetInfo`, and decoding for queue /
   provider-commands / provider-usage events.
3. **Client**: typed calls for the above; link events for
   queue, commands, usage, workspace progress; asset upload
   path (`POST /assets`, existence check).
4. **Core**: per-key draft model (persisted), token engine
   (trigger detection, decoration ranges, token→part assembly
   on send), completion ranking (files / threads / skills /
   commands), pending-send model (sending/accepted/waiting/
   failed with same-id retry), queue model, target/settings
   model, usage projection merge + ring derivation, send-enable
   reasons.
5. **Data**: completion queries through the link (debounced),
   send/queue/steer/stop wiring, picker data, attachment
   pipeline (pick/drop → copy → upload with progress → tiles),
   draft persistence, hand-rolled UUIDv7/v4 generation (no new
   dependency).
6. **Shell**: one shared composer component (textarea with
   token decorations, key handling, paste/drop), completion
   popover, Add menu, permission chip + menu, effort bars,
   model panel, context ring + popover, attachment tiles,
   queue tray, pending rows in the transcript, draft-page
   checkout/branch chips.
7. **Parity**: drives vs reference captures, fix rounds, log
   in `parity/composer/`.
8. **Tests**: unit (token engine, assembly, pending-send,
   usage merge), driver tests against the ACP daemon (type +
   Enter send produces a real turn; queue while running; @
   file pick lands a `file_mention` part; picker changes
   reflected in `threads.target.get`; draft persistence across
   reload; failed-send retry), full gates, PR + merge.

## Scope calls

- Notes/tasks @ kinds: deferred (no notes/tasks surfaces yet);
  @ covers files, threads, skills.
- Multi-machine (machine picker, outbox, cross-machine
  clipboard): deferred; single-machine failed/waiting rendering
  states are in scope.
- Secret-catch on send: deferred, noted as a gap.
- Local slash commands: list + insert/run mechanics in scope;
  handlers land with their surfaces (M5).
- Prompt stash: deferred; prompt recall (up/down) in scope.
- Worktree/branch chips: in scope (create params +
  workspace-progress flow).
