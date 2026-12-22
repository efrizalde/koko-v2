# M5 re-baseline — requests/approvals/questions vs koko main v0.3.2

Baseline: this branch (draft PR #5, `feat/m5-requests-settings` at
`6a753cd`) already implements the old M5 scope end to end:
`approvals.list`, `approvals.respond`, `requests.progress`,
`requests.act`, `threads.answer` codecs in
`crates/koko-protocol/src/requests.rs`, card view-models in
`crates/koko-core/src/requests.rs`, Exact data wiring in
`apps/koko/data/src/requests.rs`, and the Contract request stack.
Re-implementing that slice on `main` would duplicate ~4,800 lines
and conflict with this branch, so the new M5 (protocol re-baseline
+ requests/approvals/questions, per `docs/alignment-2026-12-19.md`
on `docs/roadmap-alignment-2026-12-19`) continues here. The old
M5 settings/onboarding/coordinator/sessions work on this branch is
the new M6 (settings/usage/privacy/icons) plus M8/M9 leftovers;
it should be split or re-titled at integration, not rewritten.

## Re-baseline changes in this slice

Checked against koko main `b482d8f` (v0.3.2)
`crates/koko-protocol/src/{methods,model,user_input}.rs`:

- Single-choice questions may carry `[option, note]` (0.2.9, #934):
  `validate_answers` now accepts exactly that shape when a written
  answer is allowed and the question is not secret, mirroring the
  daemon's `encode_answers`; `QuestionState::answers` builds it
  instead of replacing the picked option with the custom text.
- `USER_INPUT_TOOLS` matches main's `is_user_input_tool` set
  (secret/visual/pick/login/askpass/permission/coordinator cards,
  `mcp_elicitation`). Card classification checks the specific
  daemon tools before the generic question arm, so kinds are
  unchanged.
- `RequestProgress` preserves the additive `terminal`, `problem`
  and `callback` fields (raw values until the M7 terminal surface
  types them) instead of dropping them on decode.
- Settle-once on the client: `respond()` and the async
  `threads.answer` path emit nothing while the same card is
  already sending (0.2.9, #959 concurrent answers); a failure
  clears the guard so retry still works.
- A settled secret/askpass/login-code draft is cleared from view
  state in `requests_on_answered`, matching the daemon's redacted
  stored/broadcast copies (#959).

## M5 gap closure (local round 2, on top of the re-baseline)

- Plan-approval exact form: protocol `plan_exit_form` /
  `is_plan_approval` mirror the daemon check (ExitPlanMode allow,
  or `koko_plan_exit` answered with the approval option alone, by
  label/id, native or normalized; malformed forms never guessed).
  A note beside the approval holds the send with explanatory copy
  instead of silently keeping Plan.
- Permission-change cancel: core `permission_pick` mirrors the
  daemon pending-change rule; picking the current mode while a
  change is pending sends it again to cancel, the effective mode
  never moves optimistically, and the menu rows name the pending
  change and the cancel affordance.
- Catastrophic-delete confirm: the daemon's confirmation reason is
  recognized exactly, the card names the resolved target, shows
  the reason verbatim, and offers Delete once only (no session row
  that could become a remembered grant).
- Computer consent: `koko_computer_use` renders the reference card
  (turn / session / background-always / decline) and answers are
  ignored inside the 750 ms floor the daemon enforces.
- Expired-question restore: touched, non-secret typed answers are
  snapshotted when a question leaves the stack unanswered and can
  be restored into the composer (merge without duplication, nothing
  sent) or dismissed; answered/declined drafts are forgotten. The
  shell notice (`expired-notice` strip above the thread composer,
  `expiredNotice` resource, Restore/Dismiss actions) is wired in
  `app.contract` to the data-layer restore/dismiss/lines, scoped
  to the open thread.

## Known gaps (not claimed)

- Deadline pause/resume and question attach/detach exist in
  the data layer but have no Contract action to call them
  (no hover/focus action on the request card, no file picker
  or attachment row on question cards); kept with blocker
  comments in `apps/koko/data/src/requests/questions.rs`,
  not faked. Typing already pauses the deadline locally.
- Mobile half-sheet questions (0.2.6, #762) belong to M10.
- Parity captures for request cards are pre-v0.3.2; re-capture
  both themes before marking PR #5 ready. Perf numbers for this
  surface are not yet measured.
- Cross-machine login is wired client-side: a login card whose
  input names another machine (`machine_id`/`machine_name`)
  titles itself for that machine; choosing the browser (or
  retry / open-again) on this client arms the page open, and
  once progress carries the page URL plus a loopback
  `callback`, the local daemon is asked to catch the return
  (`requests.login.handoff`, gated on it advertising
  `requests.login.handoff.v1` in `daemon.info`) and the card
  links the URL it answers with. Where the catch is not
  possible (no feature, busy port, older daemon) the card
  falls back to pasting the address the page ended on, sent
  with `requests.act` `callback`; the raw page is never linked
  while a catch is owed, since its return would strand on the
  other machine. Exact has no programmatic external-open, so
  the page is a link click, not an auto-opened window.
  `peer.requests.login.peek` / `peer.requests.login.callback`
  are daemon-to-daemon (machine-login scope) and no client
  calls them. The accounts variant
  (`providers.accounts.login.handoff` from Settings/onboarding
  sign-in) is still not wired — it needs a second, local-daemon
  client plus per-machine sign-in entry/features this client
  does not have, and calling it on the connected remote daemon
  would ask the wrong machine to catch its own redirect. What
  landed instead is the no-handoff remote path: Settings
  sign-in on a remote daemon starts claude-code in paste mode
  and codex in device-code mode, and the raw page URL is
  withheld with a note while a loopback return is owed
  (`apps/koko/data/src/account_login.rs`).
