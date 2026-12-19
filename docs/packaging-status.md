# Packaging status (MVP, unsigned dev builds)

Exact pin: see `docs/framework-pin.md` (23ac7cd, 2026-12-19).
Workflow: `.github/workflows/mvp-build.yml` (dispatch + PR to
integration branch); macOS job also in `release.yml` (dispatch/tags).
These are unsigned dev artifacts for device testing, not a release.
No installer, no signing, no notarization, no signed APK.

## Per platform

### macOS — buildable in CI
`exact build macos --plan` passes; `macos-latest` runners have Apple
Silicon + Xcode. CI runs `exact build macos --unsigned` and uploads
`Koko-macos-unsigned-<sha>.zip` + SHA256SUMS as artifact
`koko-mvp-macos-unsigned-<sha>`. Gatekeeper: right-click the .app >
Open (unsigned, not notarized).

### Web — blocked by static emitter
`exact build web --plan` passes, build refuses:
`web.static-required: Row Markdown text is not a row field path`
at computed Markdown segments (find-highlight `seg.slice(1)` and
table-cell `cell` in `app.contract`). Removing `markup="markdown"`
from find segments is harmless, but table cells would lose real
Markdown formatting, so it was not removed. Needs an emitter that
accepts computed Markdown, or rows restructured so every Markdown
text is a direct row field. CI web job records the refusal log as
an artifact; if the build ever passes it uploads the site too.

### Windows — no packager in toolchain
`exact build windows --plan`:
`No Windows packager is available in this toolchain.`
Workspace `cargo check` passes on windows-latest (CI desktop matrix),
but there is no Exact Windows app packager at this pin. CI attempt
job records the refusal.

### Linux — module calls vs Rust query worker
`exact build linux --plan`:
`Linux module calls cannot be combined with a Rust query worker`
(triggered by `rust.module.package` + clipboard writer `copyText`).
Behind it: pan/drop gestures vs transfers. Deleting copy/resize/drop
to pass is not acceptable; waits on the framework. CI attempt job
records the refusal. A real Linux build also needs GTK 4 + matching
toolchain on the host.

### Android — plan refused, mobile later
`exact build android --plan` refuses:
`Android does not support scrollIntoView(id) for elements`
(3 authored uses). Host also needs Android SDK Platform 36 +
`ANDROID_HOME`. Mobile is deferred per desktop-first; CI attempt job
records current state only. No APK, signed or otherwise.

## How to get the MVP

Actions > "MVP build (unsigned dev artifacts)" > latest run >
Artifacts > `koko-mvp-macos-unsigned-<sha>`. Unzip, right-click
Koko.app > Open. Other platform artifacts currently contain build
logs proving the refusal, not apps.
