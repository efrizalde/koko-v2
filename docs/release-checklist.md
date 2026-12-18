# Release checklist — Windows + Android (M11 support)

What Exact at the framework pin (`docs/framework-pin.md`,
`b80c346`) can and cannot produce, and what a release still
needs from a human. Evidence is from Exact's own docs at the pin:
`README.md` (platform status), `docs/recipes/mobile-build.md`
(phone release builds), `docs/reference.md` (Windows painter,
native CI preparation, Android artifacts without a device), and
`apps/koko/AGENTS.md` (native verbs, `setup --check`).

## Artifact reality at the pin

| Target | Verb | Artifact | Signing | Host |
| :--- | :--- | :--- | :--- | :--- |
| Windows x64 | `bun exact.mjs windows --release --json` | Production executable; standalone when the app has no runtime `assets/`/`deck/`/`shaders/`/GPU `.dll` beside it, otherwise those ship beside the `.exe`. No MSI/MSIX/installer, no update store. | None from Exact. Unsigned unless we Authenticode-sign it ourselves. | Windows 11 x64 (Exact: "Early"; x64/ARM64 cross-compile exists in Exact's hourly lane, but the supported build/run/drive path is on Windows). CI: `windows-latest`. |
| Android APK | `EXACT_UPDATE_TRUST=production bun exact.mjs android --release --no-install --json` | `target/android/app/outputs/apk/release/app-release.apk` under the app dir; `--json` reports the absolute path. | Upload key when all four `EXACT_KEYSTORE*`/`EXACT_KEY_*` vars are set; otherwise Android debug key (sideload smoke only, not Play-submittable). | Linux/macOS/Windows with Android SDK + NDK, JDK 17+, Rust target `aarch64-linux-android`. CI: `ubuntu-24.04`. |
| Android AAB | `bun exact.mjs android --bundle --json` | `target/android/app/outputs/bundle/release/app-release.aab`. Release + production trust, no install. | Upload key required (all four vars; partial credentials fail before compiling). With Play App Signing, Google holds the app signing key. Exact uploads nothing; Play submission is unverified by Exact. | Same as APK. |

Both verbs print one JSON object with the artifact `path`,
`target`, and `trust` on stdout (`--json`); build logs go to
stderr. `.github/workflows/release.yml` uses that path for
Windows and collects by extension for Android, then writes
`SHA256SUMS.txt`. A missing artifact fails the job — there is no
placeholder output.

## Blockers before the first real release build

1. **Platforms not yet named in `app.json`.** Today
   `apps/koko/app.json` declares only `host.web`/`host.linux`
   and `deploy.store` `"0"` for those two. A native verb names
   its platform on first use and builds in a generated
   workspace, and the Windows host requires
   `deploy.store.windows` to be `"0"` (no update store yet);
   Android likewise takes `"0"` (absent means `"0"`) until OTA
   updates are wanted, at which point production builds need
   `deploy.signing.keys` plus `EXACT_UPDATE_RECEIPT` or
   `EXACT_UPDATE_GENESIS=1`. The release workflow uploads the
   resulting `app.json` diff as `app-json.diff`; commit that
   diff deliberately (shell owner) instead of letting every CI
   run re-derive it. If the app gains Maven modules, the first
   Android build also needs `bun exact.mjs android
   --write-locks` once and the generated Gradle lock files
   committed.
2. **No Windows installer.** Exact ships a bare executable (plus
   sidecars). Koko main ships an NSIS setup executable
   (`apps/gpuix/packaging/windows/` in koko) with shortcuts,
   uninstall entry, and an updater. v2 needs its own packaging
   decision: NSIS/MSIX wrapper around the Exact executable, or
   a zip/portable download for the first release. Until then
   the Windows artifact is a portable build, and the release
   notes must say so.
3. **Windows signing.** Koko main's installer has no
   Authenticode signature: Windows shows **Unknown Publisher** /
   SmartScreen, and users verify the SHA-256 against the
   release inventory; the detached minisign signature only
   authenticates the installer to the in-app updater
   (koko `apps/gpuix/packaging/README.md#unsigned`). v2 starts
   from the same place. Options, in order of effort: ship
   unsigned + checksums + the same Unknown Publisher note;
   buy an OV/EV Authenticode certificate (EV clears SmartScreen
   reputation immediately, OV builds it); or Azure Trusted
   Signing. Signing is a release-workflow step after the verb,
   before checksums, once a certificate exists — do not sign
   with a self-signed cert and call it publisher identity.
4. **Android upload key.** Create the keystore once, back it up
   outside the repo, and configure the four GitHub secrets the
   workflow reads: `ANDROID_KEYSTORE_BASE64`,
   `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`,
   `ANDROID_KEY_PASSWORD`. Tag builds refuse to run without
   them; manual dispatch without them produces a debug-signed
   APK for smoke testing only. Losing the upload key means a
   Play support reset; losing it before Play App Signing
   enrollment means a new package id.
5. **Versioning.** `EXACT_VERSION` sets `versionName` (default
   `0.1.0`), `EXACT_BUILD_NUMBER` sets `versionCode` (default
   `1`, range 1–2100000000, must rise per Play upload). The
   workflow takes the version from the `vX.Y.Z` tag (or the
   dispatch input) and the build number from the input or the
   workflow run number. Decide the v2 version line against
   koko main (0.3.2 at the 2026-12-19 audit): parity releases
   should not reuse a main version number for different bits.
   Crate versions are still `0.1.0` everywhere; align them when
   the first tag is cut.
6. **Parity re-capture.** Reference captures are kokod
   0.1.6-era; `docs/alignment-2026-12-19.md` requires
   re-capture against koko main v0.3.2 (or then-current)
   before claiming 1:1 on any surface. A Windows/Android
   release before M5–M10 land is a shell preview, not parity,
   and must be labeled as such.
7. **Perf gate.** ADR 0001 budgets (zero dropped frames
   scrolling a 1,000-message transcript, effectively zero idle
   CPU) are gated for CPU-side work by
   `crates/koko-core/examples/perf_gate.rs` in the release
   workflow; painted scroll and windowed idle still need a
   real host measurement (`docs/release-perf-gate.md`).

## Toolchain facts (CI and local)

- Bun `>=1.4.2` (Exact pins 1.4.2); Rust `1.100.1` for the
  framework/app build (Exact's `rust-toolchain.toml` at the
  pin), `1.99.1` for the workspace crates. Native builds need
  Rust; a machine without it can only check Contract and build
  web.
- Exact has no packaged release: every build clones
  `expo/exact` at the pin, runs
  `bun install --frozen-lockfile` in the checkout, and seeds
  the Cargo registry (`cargo fetch --locked`) because Exact's
  tools build offline. The workflow does exactly this, the
  same way `ci.yml`'s contract job fetches the pin.
- `bun <exact>/scripts/exact.mjs setup --check --platform
  windows|android` (from `apps/koko`) names what a native
  build lacks and fails when a prerequisite is missing; native
  scopes are check-only. Android's check covers JDK 17+ and
  the NDK's actual compiler paths. The workflow runs it before
  building so a missing SDK piece fails fast with Exact's own
  message. SDK levels in the workflow (`android-35`,
  build-tools `35.0.0`, NDK `27.2.12479018`) are provisional
  until the first green run; the check is the authority.
- Windows Ink painter needs the Windows SDK's `fxc`; without
  it the build names the SDK and the CPU-painter option.
  `windows-latest` runners include the SDK.
- Local Linux VM (2026-12-19, updated): Bun 1.4.4 present.
  Rust 1.99.1 is available worker-locally (not on PATH), which
  compiles and runs the perf gate: all budgets PASS
  (`docs/release-perf-gate.md`). Exact's Contract/forma/data
  checks need Rust 1.100.1 (the framework pin), which is not
  installed here — `contract build` and `forma check` both
  fail locally with `rust-missing` naming 1.100.1, so they
  remain CI-verified only until that toolchain exists here.
- Local cross-build verdict (2026-12-19): no Java/JDK, no
  Android SDK/NDK, no `aarch64-linux-android` Rust target, no
  Windows MSVC/GNU target, no MinGW/Zig, no Windows SDK
  (`fxc`). Android could in principle be built on this VM
  after installing JDK 17+, SDK platform 35 + build-tools
  35.0.0 + NDK 27.2.12479018, Rust 1.100.1 and the Android
  target (multi-GB, slow on this shared VM), and the result
  would still be debug-signed without the upload keystore.
  Windows has no supported local path here: Exact's supported
  Windows build is a Windows host (cross-compile exists only
  in Exact's own hourly lane). CI (`windows-latest` +
  `ubuntu-24.04`) is the release build path; do not claim a
  local `.exe`/APK from this VM.

## Master actions to unblock (exact, in order)

State at 2026-12-19: PR #10 (`ci/release-windows-android`)
carries the docs, scripts, and perf harness, but not
`.github/workflows/release.yml` — pushing it failed with
`403 Resource not accessible by integration` because the
GitHub App used for pushes lacks the `workflows` permission.
No `.exe`/APK exists yet. These steps need the repo owner:

1. **Reconnect GitHub** for this workspace (the connector is
   currently disconnected), so pushes/PR updates can resume.
2. **Grant the `workflows` permission**: in GitHub, open the
   Muse GitHub App's settings (Settings → Applications →
   installed app → Configure, or the app's permission request
   if one is pending) and approve **Workflows: Read and
   write** for `efrizalde/koko-v2`. Alternative that needs no
   App change: add `.github/workflows/release.yml` yourself
   via the GitHub web UI (the validated file is on branch
   `ci/release-windows-android` locally / in PR #10's
   companion staging) — either way the file must land on the
   branch, then on `main` via merge, before
   `workflow_dispatch` can run it.
3. **Merge PR #10** (after the workflow file is on it), then
   dispatch **Release (Windows + Android)** from the Actions
   tab with a dev version (e.g. `0.0.0-dev`). Expect the first
   run to iterate on `setup --check` / SDK levels / `app.json`
   platform naming; commit the uploaded `app-json.diff`
   deliberately (blocker 1).
4. **Android upload keystore** (before any `v*.*.*` tag; tag
   runs refuse debug signing): create it once on a trusted
   machine and back it up outside the repo, e.g.
   `keytool -genkeypair -v -keystore upload.keystore -alias upload -keyalg RSA -keysize 2048 -validity 10000`
   (JDK 17+), then set four repo Actions secrets
   (Settings → Secrets and variables → Actions):
   `ANDROID_KEYSTORE_BASE64` (`base64 -w0 upload.keystore`),
   `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`
   (`upload` above), `ANDROID_KEY_PASSWORD`. Enroll in Play
   App Signing with this as the upload key when submitting.
5. **Windows installer + Authenticode decision** (blockers
   2–3), pick one before calling a Windows build a release:
   (a) portable zip, unsigned, SHA-256 + Unknown Publisher
   note (koko main's current posture, zero cost);
   (b) NSIS/MSIX installer wrapper, still unsigned;
   (c) installer + OV/EV Authenticode certificate or Azure
   Trusted Signing (cost + identity verification; EV/Azure
   clears SmartScreen reputation fastest). Signing, if
   chosen, is a workflow step after the `windows` verb and
   before checksums.
6. **Version line**: confirm the first v2 version against
   koko main 0.3.2 (never reuse a main version for different
   bits) and align crate versions from `0.1.0` at that tag.

## Cutting a release

1. Land the milestone PRs; re-capture parity vs current koko
   main; record perf numbers (`docs/release-perf-gate.md`).
2. Commit the `app.json` platform entries (blocker 1) and any
   Gradle locks.
3. Dispatch **Release (Windows + Android)** manually with the
   intended version; download both artifacts; smoke-test the
   `.exe` on a real Windows 11 machine (SmartScreen prompt,
   sidecars present, daemon pairing) and the APK on a real
   Android device (`bun exact.mjs verify android` against a
   device/emulator where possible).
4. Verify `SHA256SUMS.txt` against the downloaded files.
5. Tag `vX.Y.Z`. The tag run rebuilds with signing enforced
   for Android; Windows stays unsigned until blocker 3 is
   resolved, and the notes carry the Unknown Publisher +
   checksum guidance copied from koko main.
6. Promote the tag run's artifacts to a GitHub Release by
   hand (the workflow deliberately has `contents: read` and
   publishes nothing), with the parity/perf summary and known
   gaps. Sideload APK and portable Windows zip are the
   distribution channels until Play submission (AAB upload is
   manual; Exact does not submit) and a Windows installer
   exist.
7. Post-release: bump `EXACT_BUILD_NUMBER` discipline (never
   reuse a versionCode), archive the artifact JSON + checksums
   with the release notes.
