# M3 plan — Transcript

Scope: the thread transcript surface — message list rendering
(Markdown, code blocks, tool cards, images), streaming turn
states, date separators, error cards, scroll behavior, and the
1,000-message scroll performance budget.

## Steps

1. **Research** (in flight): transcript protocol spec
   (`threads.get` snapshot shape, item taxonomy, streaming
   deltas, event folding, pagination, image fetching, fake
   provider availability) and reference captures (empty,
   failed, long/scrolled, running) at 1280×820 light+dark.
2. **Protocol**: transcript item types + `threads.get` in
   koko-protocol; snapshot fetch on select + event folding in
   koko-client (replace vs delta per spec).
3. **Core**: transcript view model — item rows (user bubble,
   assistant markdown blocks, reasoning, tool card, error card,
   date separator, working indicator), markdown block parsing
   (headings, lists, code fences, tables, inline marks) into a
   render tree, off-UI-thread parse with bounded cache.
4. **Shell**: virtualized transcript list (736px column),
   code block chrome, tool card expand/collapse, image items,
   stick-to-bottom scroll, working/thinking indicator with
   elapsed time.
5. **Parity**: drives vs reference captures (empty, failed,
   long, running), fix rounds, log in `parity/transcript/`.
6. **Perf**: 1,000-message transcript scroll (seed bulk
   messages or synthesize via fake provider if available);
   frame/re-evaluation counters; `docs/perf-m3.md`.
7. **Tests**: unit (markdown parser, folding), driver tests
   (select thread → transcript rows, expand tool card, scroll),
   full gates, PR + merge.

## Open questions for research to settle

- Markdown rendering route in Contract: rich text elements vs
  block decomposition (headings/lists/code as separate nodes).
  Syntax highlighting: token-colored spans vs plain mono —
  match reference behavior.
- Whether assistant content can be seeded without a provider
  account (fake provider / fixtures); if not, parity evidence
  covers user/error/empty/running states and assistant
  rendering is verified against reference source specs.
