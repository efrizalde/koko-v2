# Milestones

Work proceeds one surface at a time. Each milestone ends with a parity
report (side-by-side screenshots, performance numbers, known gaps).
Per the owner's 2026-12-09 direction, milestones run back-to-back
without a review gate between them; results and breakthrough
screenshots are reported as they land.

1. **M1 — App shell + window materials + theme system.** Repo scaffold,
   framework pin, Rust protocol client skeleton connected to a local
   daemon, shell with materials and both themes, first parity entry,
   performance numbers, M2 plan.
2. **M2 — Thread list / sidebar.**
3. **M3 — Transcript** (Markdown, code blocks, tool cards, images).
   Done: parity log in `parity/transcript/LOG.md`, performance in
   `docs/perf-m3.md`.
4. **M4 — Composer** (text editing, IME, attachments, mentions).
5. **M5 — Requests/approvals, settings, remaining surfaces.**
6. **M6 — Mobile layouts** (iOS/Android) for the same surfaces.

Stop-and-ask gates at any milestone: adding a dependency, changing the
protocol, deviating from 1:1 design, or working around a framework
limitation in a way that changes behavior.
