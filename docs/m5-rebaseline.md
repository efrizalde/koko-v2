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

## Known gaps (not claimed)

- Plan-approval exact-form check (`koko_plan_exit`, approve option
  alone), permission-change cancel (0.3.1, #1095),
  catastrophic-delete confirm (#1109) and the computer-consent
  750 ms answer delay (#1108) are daemon-side or card-copy work
  not yet verified in this client; no parity claim.
- Expired-question typed-answer restore into the composer
  (0.1.12, #369) and mobile half-sheet questions (0.2.6, #762)
  belong to M9/M10.
- Parity captures for request cards are pre-v0.3.2; re-capture
  both themes before marking PR #5 ready. Perf numbers for this
  surface are not yet measured.
- `requests.login.handoff` / `peer.requests.login.peek` /
  `peer.requests.login.callback` (cross-machine login) are not
  wired; `callback` is preserved on progress only.
