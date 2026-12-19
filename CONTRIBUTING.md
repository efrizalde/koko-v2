# Contributing to Koko v2

## Commit convention

[Conventional Commits](https://www.conventionalcommits.org/): CI enforces
the subject line (type, optional scope, summary length); the body
and footers are enforced by review:

```
<type>(<scope>): <imperative summary, <= 72 chars>

<why this change, what behavior it affects — the diff shows the what>

Milestone: M1
Refs: #123
```

- Types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `ci`, `build`,
  `chore`, `style` (formatting only).
- Scopes name the surface touched. In use: `protocol`, `client`,
  `core`, `ui`, `platform`, `data`, `app`, `crates` (several
  crates at once), `shell`, `sidebar`, `transcript`, `composer`,
  `settings`, `dock`, `projects`, `requests`, `contract`,
  `parity`, `packaging`, `release`, `scripts`, `status`, `mvp`,
  `linux`, `windows`, `audit`, `tests`, `ci`, `deps`. CI accepts any
  lowercase hyphenated scope; prefer an existing one over
  coining a near-duplicate.
- One surface or fix per commit. Small commits; no force-push to shared
  branches. Breaking changes: `!` after the scope plus a `BREAKING CHANGE:`
  footer.
- The body explains *why*. If a commit needs a paragraph of what, split it.

Examples:

```
feat(shell): add vibrancy material to the main window

Matches the reference shell's translucent sidebar on macOS; falls back to
the solid surface token where the platform material is unavailable.

Milestone: M1
```

```
fix(client): reconnect with jittered backoff after daemon restart

Fixed-interval retries thundered the daemon on restart and could starve
pairing. Backoff is now 250ms..30s with full jitter, reset on first
successful frame.

Milestone: M1
Refs: #12
```

## Pull requests

- One milestone surface (or one fix) per PR. Fill in the PR template fully —
  parity evidence and performance numbers are required for UI changes, not
  optional garnish.
- CI must be green (10 jobs): formatting, clippy (`-D warnings`),
  tests, the no-JavaScript/TypeScript check, commit messages, the
  Exact contract check (warning ceiling 1), the desktop
  cargo-check matrix (Windows/macOS/Linux), the perf gate,
  release-script self-tests, and `cargo-deny`.
- UI PRs include the parity log entry (`parity/<surface>/`) with reference
  and new screenshots at identical window sizes, diffs found/fixed/accepted.
- Dependency additions need a justification in the PR (what, why, license,
  size/perf impact, alternatives considered) and an ADR entry.

## Screenshot parity workflow

1. Capture the reference app in every relevant state (empty, populated,
   hover, focused, error, loading; light and dark) at a fixed window size.
2. Build the surface; capture the same states with the framework's agent
   driver at the identical size.
3. Compare side by side; iterate until remaining diffs are documented,
   intentional platform-material differences.
4. Record everything in `parity/<surface>/LOG.md`. Only final accepted
   screenshot pairs (compressed) are committed; iteration intermediates are
   gitignored and regenerated.

## Local development

- Rust toolchain is pinned in `rust-toolchain.toml`; bump it deliberately
  together with CI.
- Share one `CARGO_TARGET_DIR` across checkouts and set
  `CARGO_INCREMENTAL=0` in throwaway worktrees — target dirs are the main
  disk cost of this project.
- Point `TMPDIR` at a workspace directory; screenshot tooling does not fit
  in a small tmpfs.
