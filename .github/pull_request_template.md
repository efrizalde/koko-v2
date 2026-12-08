## Summary

<!-- What this PR does and why, in 2-4 sentences. Link the milestone/surface. -->

Milestone: M<!-- 1-6 --> · Surface: <!-- shell / sidebar / transcript / composer / ... -->
Closes: #

## Parity evidence (UI changes)

<!-- Required for any visual change. Link the parity log entry. -->

- Parity log: `parity/<!-- surface -->/LOG.md`
- Reference shots: <!-- states captured, window size, themes -->
- New shots: <!-- same states/sizes via the agent driver -->
- Diffs fixed: <!-- list -->
- Diffs accepted (intentional platform-material differences): <!-- list + reason -->

## Performance

<!-- Measured, not asserted. Numbers for the surfaces touched. -->

| Metric | Before | After | Budget |
| :--- | :--- | :--- | :--- |
| Cold start to interactive (p50) | | | report only |
| Transcript scroll, 1,000 msgs (dropped frames) | | | 0 |
| Idle CPU / memory | | | ~0 CPU |

## Tests

<!-- Commands run and results. Driver interaction tests: tap/type/state/clock, no sleeps. -->

- [ ] Unit tests (`cargo test` for affected crates)
- [ ] Driver interaction tests for this surface
- [ ] Framework verify passes
- [ ] Accessibility tree checked

## Architecture & dependencies

- [ ] Layering respected (ui -> core -> client -> protocol; platform behind traits)
- [ ] No JavaScript/TypeScript added anywhere
- [ ] New dependencies justified below + ADR updated (or: none added)

<!-- For each new dependency: name, purpose, license, alternatives considered. -->

## Known gaps

<!-- What is deliberately unfinished, and what unblocks it. -->
