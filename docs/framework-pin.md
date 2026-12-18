# Framework pin

- Framework: Expo Exact (`expo/exact`), Rust data binding.
- Pinned revision: `b80c346d617735000466c64e775dcd9475098fb0`
  (2026-12-08). The app builds from a checkout of the framework by
  path; there is no packaged release yet, so the pin is the version.
- Checkout discovery: `EXACT` env var, else `apps/koko/.exact/checkout`
  (generated, gitignored), else the framework seed.
- Update policy: the pin moves only at milestone boundaries, never
  mid-milestone. A pin bump is its own commit (`build(shell): bump
  framework pin`) with the parity entry re-run for the current surface.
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
