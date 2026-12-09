# M5 plan — Requests/approvals, settings, remaining surfaces

Scope from the milestone brief: requests/approvals, settings, and
the surfaces M1–M4 left as placeholders. Research lands first
(`reports/m5-approvals-protocol.md`,
`reports/m5-surfaces-inventory.md` in the work dir); this plan is
refined from those reports before implementation.

## In scope

- Interactive approvals: tool approval cards (allow once / always /
  deny with reason), question cards (single/multi/free-text via
  `threads.answer`), auto-allowed and resolved states, pending
  request hydration from `threads.get`.
- Failure cards: primary/secondary actions beyond retry
  (install/sign-in/update/choose-model/account), details box with
  copy.
- Edited-files card: Undo (`threads.revert`) and diff review.
- Settings surface: providers & accounts (incl. ACP agents),
  default permission mode, appearance/materials, pairing & devices.
- Onboarding/Welcome with verbatim copy; add-project flow.
- Notifications: bell red dot + notifications surface.
- Coordinator: full `coordinator.open` flow and coordinator thread
  treatment.
- Resume session; thread/project menus (rename, pin, archive,
  fork, hand-off where the reference has them); machine row menu.
- M3 leftovers: user-bubble footer, long-prompt clamp,
  earlier-page status row, subagent/delegation run grouping.
- Local slash-command handlers for the surfaces above (settings,
  terminal, changes/files/environment/PR, activity, agents,
  sessions, resume, archive, usage, reconnect) as far as the
  reference behavior is reachable in Exact.
- Secret-catch and prompt stash (deferred from M4).

## Scope calls to confirm from research

- HTML visuals and MCP app cards: rendering model in Exact
  (sandboxed content vs documented gap).
- Terminal surface depth (full emulator vs create-and-list).
- PR creation flow depth (`github.pr.create` vs link display).

## Steps

1. Research reports (protocol + surfaces inventory).
2. Reference captures for the new states (approval card live via
   ACP permission ask, settings, welcome, notifications,
   coordinator, menus).
3. Protocol → client → core → data → contract, small commits.
4. Parity drives + driver tests (ACP daemon), perf notes.
5. PR body with parity evidence, CI green, merge.
