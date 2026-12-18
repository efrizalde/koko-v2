# Settings / usage / privacy / icons parity log (M6)

Reference: koko main `b482d8f` (v0.3.2). Update (local integration
prep, GitHub disconnected): the panel is now mounted in
`app.contract` (delimited M6 section) and fed through the link's
surface calls, verified against the pinned Exact checkout. Still no
screenshots and no parity claim: reference captures at identical
window sizes, both themes, are owed before this surface can be
called parity.

## Audited in main

- Settings search lands on the exact control (#893, 0.2.8):
  `apps/gpuix/src/settings/sections.ts` (search index, keyword
  aliases) + `anchor.ts` (section/control landing, brief tint,
  600 ms fallback to the section when a control never mounts).
- Customized marker + restore-default (#886, 0.2.8):
  `settings/customized.ts` (plain-data deep compare).
- Rail usage card around what is left (#1126, 0.3.2):
  `usage/CardAccounts.tsx`, `accounts/unified.ts`; limits from
  `usage.limits` (cached-first, `usage.limits.changed` refresh).
- Privacy masking (#1130, 0.3.2): `privacy/mask.ts` +
  `privacy/setting.ts`. Per-device, default off, unreadable prefs
  fail closed (masking on), display-only, best effort.
- Icon sets/packs (#1087/#1100, 0.3.1; #1124 fix): six predownloaded
  sets (Anime default, Kawaii, Kubai, Current, Line, Clay), rest
  downloadable with sanitize + SHA-256 verify + atomic install;
  unknown/deleted/corrupt selection reads as Anime.
- Accounts/providers: `providers.accounts.list` (+ offers, login
  broker), identity/plan/default in Settings and the rail card.
- Wire: `settings.get/update` (whole document + `base`),
  `usage.summary/limits/quota_sources.*/reset_credit.redeem`.

## Implemented here

- `koko-protocol::settings`: tolerant wire types; settings document
  preserved verbatim (unknown fields round-trip); provider kinds as
  strings so new kinds never fail a decode; forecast kept verbatim.
- `koko-core::settings`: search index + exact-control hits,
  customized/restore-default, settings draft/base state with
  rejection recovery, privacy masking detection + switch, icon
  selection resolution, rail usage projection (remaining, tightest
  first, stale captions), honest usage captions, account rows.
- `koko-data::settings`: RPC builders + contract-ready rows, plus the
  mounted panel state (search, privacy mask + icon selection persisted
  per-device, notifications toggle via `settings.update`, accounts,
  rail usage, usage summary) folded from surface calls and
  `settings.changed` / `usage.limits.changed`.
- Duplicate `SettingsUpdateParams` resolved: one params type, wire
  form the verbatim `SettingsDocument`; PR #5's typed `Settings` kept
  as the editing view with `typed()` / `to_document()` /
  `SettingsUpdateParams::from_typed` conversions.

## Known gaps (not parity)

- Panel is a single-column mount, not main's tabbed settings layout;
  search hits do not yet land/tint the exact control (#893 landing
  owed), and PR #5's `settings_ui.rs` supersedes/extends this panel
  at integration. Reference captures both themes still owed.
- Search index covers M6 controls only, not main's full section list;
  diacritic folding not ported.
- Privacy detection is a subset of main's secret catcher (no
  split-across-lines keys, no private-key blocks, no credentialed
  URLs beyond link params).
- Icon artwork, pack download/install/delete, and glyph resolution
  not implemented; selection state only. Downloadable packs are not
  offered in rows until install exists.
- Quota forecast projection, quota-source editing UI, reset-credit
  redeem flow, account sign-in/login broker: wire types only.
- Message-column width, shortcut recorder, factory reset: indexed
  for search where applicable, not implemented.

## Performance

No frame/idle numbers measured for the mounted panel yet; none
claimed. Core projections are O(rows) with no I/O; masking scans
only when enabled.
