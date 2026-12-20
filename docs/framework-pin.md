# Framework pin

- Framework: Expo Exact (`expo/exact`), Rust data binding.
- Pinned revision: `23ac7cdcbe918dff76a00f08fe04482780d008e8`
  (2026-12-19, Exact 3). The app builds from a checkout of the framework by
  path; there is no packaged release yet, so the pin is the version.
  CI reads the first 40-hex string in this file as the pin
  (`.github/workflows/ci.yml`), so keep the upstream pin above any
  other full rev mentioned here.
- Fork exception (Windows live refresh, attachment upload,
  line-clamp, indeterminate progress paint, IME/mid-text
  editing):
  `koko-data` (`exact-data-seam`) and `koko-logic`
  (`exact-logic-abi`) depend on `efrizalde/exact` rev
  `a6be2ba2be8155300f524942e062f48400f59897`, not the upstream
  pin, because announced topics, a file body with its deadline
  crossing the logic ABI, line-clamp honoured in measure
  and paint, the form label clamp field, indeterminate
  progress paint, and IME/mid-text editing exist only on
  the fork (`docs/exact-fork-plan.md` slices 3, 12, 13, 14,
  and 15). The module must be
  built at this rev or its uploads encode the old refusal.
  The `exact` CLI, contract check, and macOS/web/Linux plan builds
  still use the upstream pin; the Windows preview host builds from
  the fork's floating `koko-windows-host` branch in
  `mvp-build.yml` (HEAD recorded in the artifact's `FORK.txt`).
- Checkout discovery: `EXACT` env var, else `apps/koko/.exact/checkout`
  (generated, gitignored), else the framework seed.
- Update policy: Grope 2026-12-19: upgrade all to latest, breathing room over pin
  stability. Exact 3 migration: contract syntax, app.json, and
  the data/logic crates migrated (docs/exact3-data-layer.md);
  exact check and macOS/web build plans pass (the web static
  build itself still refuses — `docs/web-mvp.md`). Hostless format-7
  constructs (paste/drop/decorations/file picker) still owed
  before driver tests pass; Linux is blocked on module calls
  vs the Rust query worker (clipboard writer).
- App lockfile: `apps/koko/Cargo.lock` is committed. The old
  `bun exact.mjs lock` capture is gone — `exact.mjs lock` is now a
  no-op in the launcher shim, because the data/logic crates pin
  `exact-data-seam`/`exact-logic-abi` by git rev (currently the
  fork rev above) in their `Cargo.toml`s; update those revs and
  both lockfiles (root and `apps/koko/Cargo.lock`) in the same
  commit whenever the pin or fork rev moves.
- Toolchain: the framework generates `apps/koko/rust-toolchain.toml`
  (gitignored); the repo root pins 1.100.1 for the workspace crates.
- `apps/koko/exact.mjs` is no longer the framework-generated
  launcher: it is a hand-maintained shim that maps the verbs CI
  and docs still call (`contract build`, `forma check`, `lock`)
  onto Exact 3 equivalents and passes other verbs to the Rust
  `exact` binary. `apps/koko/package.json` (scripts only, zero
  dependencies) and `apps/koko/AGENTS.md` / `CLAUDE.md`
  (generated agent notes) are committed as-is. These are the
  only JavaScript-adjacent files in the repo and they are
  tooling, not app code; CI's no-JS/TS check excepts the
  launcher by name.
