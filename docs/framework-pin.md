# Framework pin

- Framework: Expo Exact (`expo/exact`), Rust data binding.
- Pinned revision: `23ac7cdcbe918dff76a00f08fe04482780d008e8`
  (2026-12-19, Exact 3). The app builds from a checkout of the framework by
  path; there is no packaged release yet, so the pin is the version.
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
  `exact-data-seam`/`exact-logic-abi` by git rev at the pin above
  in their `Cargo.toml`s; update those revs and the lockfile in
  the same commit whenever the pin moves.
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
