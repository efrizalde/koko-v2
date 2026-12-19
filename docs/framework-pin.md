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
  exact check and macOS/web build plans pass. Hostless format-7
  constructs (paste/drop/decorations/file picker) still owed
  before driver tests pass; Linux is blocked on module calls
  vs the Rust query worker (clipboard writer).
- App lockfile: `apps/koko/Cargo.lock` is committed (captured with
  `bun exact.mjs lock`); re-capture it in the same commit whenever app
  dependencies change.
- Toolchain: the framework generates `apps/koko/rust-toolchain.toml`
  (gitignored); the repo root pins 1.100.1 for the workspace crates.
- Framework-generated files committed as-is: `apps/koko/exact.mjs`
  (launcher), `apps/koko/package.json` (scripts only, zero
  dependencies), `apps/koko/AGENTS.md` / `CLAUDE.md` (generated
  agent notes). These are the only JavaScript-adjacent files in the
  repo and they are tooling, not app code; CI's no-JS/TS check
  excepts the launcher by name.
