# Changelog

All notable changes to Koko v2. Format follows
[Keep a Changelog](https://keepachangelog.com/); versions follow
SemVer once the first release is cut. The version lives in
`[workspace.package]` in the root `Cargo.toml`
(`scripts/release/check-version.sh` enforces tag equality).

No release has been cut yet: there are no tags and no signed
artifacts (the Windows dev installer is unsigned; see
`docs/release-checklist.md`). Everything
below is unreleased development, summarized from git history
(2026-12-09 onward); `git log` is the detailed record.

## [Unreleased]

### Added

- Workspace scaffold: `koko-protocol`, `koko-client`, `koko-core`,
  `koko-ui`, `koko-platform` crates plus the Exact app shell in
  `apps/koko` (contract UI, Rust data/logic crates, zero
  JavaScript/TypeScript app code). (M1)
- Shell, sidebar, transcript, and composer matching the reference
  app, with screenshot-parity tracking under `parity/`. (M1–M4)
- Requests, settings (incl. privacy masking of pairing/device
  codes and account identity, animated icon sets; downloadable
  icon packs are not shipped — no catalogue/artwork/protocol in
  repo), dock (diff comments to
  composer, git history, terminal notifications, Notes panel
  wired to daemon notes with loading/failed states distinct
  from loaded-empty), and projects
  (org controls, group scan/creation, schedule runs, note search,
  tidy offer, schedule/note/task editor). (M5–M8)
- Transcript/composer polish: compact attachment chips, chip
  truncation with popover guards, search palette, transcript
  export, sampled design-token values and alpha hierarchy
  (not parity-proven; re-capture still owed). (M9/M11)
- Exact 3 migration: contract syntax, `app.json`, data/logic seam
  at framework pin `23ac7cd`, later moved to the `efrizalde/exact`
  fork rev `59458e6a98` for live topic-announce refresh,
  then `8b8171150e` for styled field paint and attachment
  upload `body_from`, then `02147f8d00` for line-clamp,
  then `09018564b8` for the form label clamp field,
  then `3576fac7e3` for indeterminate progress paint,
  then `a6be2ba2be` for IME/mid-text editing
  (`docs/framework-pin.md`,
  `docs/exact-fork-plan.md`).
- Cross-machine login: request-card handoff
  (`requests.login.handoff` with paste-address fallback) and the
  remote account sign-in paste/device-code fallback; the true
  accounts handoff still needs a local-daemon client and is not
  faked. Expired-question answers restore into the composer via
  a shell notice.
- CI (10 jobs): workspace fmt/clippy/test, no-JS check,
  commit-message check, Exact contract check (warning ceiling
  1), desktop cargo-check matrix (Windows/macOS/Linux), perf
  gate, release-script self-tests, `cargo-deny`
  (licenses/advisories/bans/sources; only git source allowed
  is the rev-pinned `efrizalde/exact` fork). Workflow actions
  are pinned to full commit SHAs; remaining floaters are the
  fork's `koko-windows-host` branch HEAD in the Windows MVP
  job and the Tauri shell's missing `Cargo.lock`.
- Unsigned dev MVP artifacts (`mvp-build.yml`): Windows Exact
  preview via the `efrizalde/exact` fork (native
  `koko_logic.dll` module, daemon HTTP/WebSocket/storage
  carrier, live daemon-event refresh, `data:`/`symbol:` image
  rendering, routed text fields, inline Svg + host commands,
  declared plan fetches, paste/selection/pan/drop handlers,
  drag-over dispatch (fork `82036c8df3`, device-untested),
  end lists, percentage row insets, and decorations — degrade
  mode removed, fork `348a723a19`, and the MVP workflow
  requires `--check-plan` admission with only
  `EXACT_WINDOWS_MODULE` set, and the artifact now also
  carries the single-file `koko.exe` double-click build —
  plan, dll, and Geist fonts bundled, no terminal or
  environment variables, gated on `koko.exe --check-bundle`
  with the environment cleared, unbundled pieces kept for
  debugging; since `059780a` the host is built with the
  `directwrite` feature so shipped `koko.exe` paints
  DirectWrite Geist labels — before that fix it painted the
  bitmap strike and never loaded the bundled Geist fonts —
  and a headless boot-shell capture (light, plus dark since
  `7aa04a7` with its Geist font assets staged beside the
  dark scratch contract in `582f266`; DirectWrite deltas
  measured in MVP runs 50619739256 (light) and 50627816742
  (light+dark; dark connecting mean-delta 1.73 bitmap →
  1.48 DirectWrite Geist, empty-dark 3.22 → 2.96),
  `docs/exact-fork-plan.md` slice 16) rides the
  MVP job as scratch evidence, not a parity claim; the
  artifact also carries `koko-setup.exe`, an unsigned per-user
  Inno Setup installer wrapping `koko.exe` — no admin
  prompt, `%LOCALAPPDATA%\Programs\Koko`, Start Menu
  shortcut + uninstaller, desktop shortcut opt-in, silent
  install/`--check-bundle`/uninstall tested in CI;
  SmartScreen warns until a code-signing certificate
  exists);
  macOS/web/Linux/Android/Tauri jobs record framework refusals
  verbatim instead of faking apps (`docs/packaging-status.md`).
  Every MVP artifact passes `scripts/verify-mvp-artifact.sh`
  before upload: real payloads must be present and non-trivial
  (a stub/partial payload fails the job), refusals are renamed
  `*-REFUSAL-NOT-A-BUILD-<sha>` with `NOT-A-BUILD.txt`,
  `MANIFEST.txt`, and `SHA256SUMS.txt` inside.
- Release scaffolding: single-sourced workspace version,
  `release.yml` unsigned dev artifacts with checksums and a
  tag/version guard, this changelog. (M11)
- Release pipeline audit: `vX.Y.Z`-only tag trigger, tag runs
  require a matching changelog version heading and fail on a
  macOS refusal instead of going green on a not-a-build,
  `--locked` workspace build, `LICENSE` in release artifacts,
  framework-pin/fork-HEAD verification and cache keying, and the
  Windows preview job now fails if `app.plan` ships without
  `koko_logic.dll`. `scripts/release/dry-run.sh` accepts the
  pre-tag changelog state (dated version heading, tag not cut
  yet) instead of flagging it as a false release claim. (M11)

### Known gaps (not shipped, not faked)

- No Windows packager in the Exact toolchain (the single-file
  `koko.exe` above is a fork-host bundle, not an upstream
  packager; the `koko-setup.exe` above is an unsigned dev
  installer, not a signed release installer); the fork
  preview host has the native module, HTTP/WebSocket carrier, live
  refresh, `data:`/`symbol:` image rendering, and routed text
  fields (single-line paint; IME/mid-text editing landed
  on fork `a6be2ba2be`, device-untested),
  inline Svg + host commands, declared plan fetches, and
  paste/selection/pan/drop handlers, end lists, percentage
  row insets, and decorations (degrade mode removed, fork
  `348a723a19`), and drag-over dispatch (OLE drop target,
  fork `82036c8df3`, device-untested) and attachment upload
  `body_from` plus styled field paint (fork `8b8171150e`,
  device-untested), line-clamp (fork `02147f8d00`,
  device-untested), the form label clamp field (fork
  `09018564b8`, device-untested), and indeterminate
  progress paint (fork `3576fac7e3`, device-untested), and
  IME/mid-text editing (fork `a6be2ba2be`, device-untested),
  and authored line-height/letter-spacing in DirectWrite
  labels (fork `b97758dc9f`, host branch; seeded bitmap-harness re-score
  merged (sidebar 94.68% light / 94.62% dark, transcript 85.30% /
  85.23%, composer 93.64% / 93.75% — bitmap floor only, no parity
  claim; seeded DirectWrite/Geist numbers landed at `0fb2172`
  from MVP run 50663825220 — sidebar 94.68% / 94.61%,
  transcript 85.51% / 85.43%, composer draft 93.47% / 93.60%,
  model-picker 90.45% / 91.36% light/dark; latest
  seeded Geist numbers from MVP run 50701718111
  (succeeded, first success after failures
  50689079130, 50692839168, and 50696426391) —
  sidebar 94.65% / 94.58%, transcript 85.48% /
  85.40%, composer 93.45% / 93.57%, model-picker
  90.45% / 91.34% light/dark),
  device-untested), and symbol tint, http(s) images, and
  multi-run DirectWrite measure (fork `d68d5e229b`,
  slice 17; redirecting image URLs: capped-redirect
  following landed on fork branch `feat/image-redirects`
  (`42765d1f0f`), tests wired into MVP CI at `0765fe6`;
  merge/windows-latest proof and device test not yet
  claimed); no run
  on a real Windows machine has
  confirmed it opens Koko's UI yet — not a usable build.
- First-release version line undecided: workspace version is
  `0.1.0`, koko main is at 0.3.2; which line v2 releases on is a
  human decision (`docs/release-checklist.md`).
- No macOS `.app`: `exact build macos` refuses on the
  `host.macos.store` binding for the Rust logic module.
- No Linux build: clipboard `copyText` forces the Rust query
  worker alongside module calls; no in-repo seam at the pin.
- No web build: static emitter cannot carry the live daemon link
  source; the Tauri Windows shell therefore has no site to embed.
- No signed APK/AAB; mobile is deferred (desktop first,
  `docs/desktop-first.md`), Android plan currently refused.
- No Authenticode signing or notarization anywhere; the
  Windows `koko-setup.exe` installer is unsigned per-user
  Inno Setup, so SmartScreen warns until a code-signing
  certificate exists (human decision).
- Parity re-capture against current koko main and painted
  scroll/idle perf measurement still owed before any 1:1 or
  release claim.
