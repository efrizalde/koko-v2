# Transcript parity log (M3)

Method: reference app and new app driven against the same seeded
daemon at 1280×820. Assistant content comes from fabricated daemon
events injected into the daemon database (the reference repo's own
visual-seed technique): a 9-turn fixture thread (Markdown, code
fences, tool calls, images, a notice, a failed turn), a streaming
thread frozen mid-turn, an approval thread, plus the seed's empty
and provider-missing threads. Compare percentages are the framework
compare tool's match score against the reference shot of the same
state.

Drives pin the app clock to the reference capture moment
(2026-12-09 19:10 WIB) and zone Asia/Jakarta, so Today/Yesterday
labels, footer clock times, and the streaming elapsed time
("Working for 9h 40m") are directly comparable. The agent driver
cannot scroll a desktop list by drag (mouse drag selects text on
the Linux host; desktop scroll is wheel), so drives scroll with
`tap <list> into <row-key>`; the rich-mid and work-expanded shots
therefore frame the same content a few rows higher than the
reference shots. Content and state match; framing is a
drive-mechanics offset, noted per state below.

## Results

| State | Dark | Light | Notes |
| --- | --- | --- | --- |
| Empty | 97.4% | 97.4% | Empty-state line at the reference position |
| Failed (tool missing) | 95.9% | 95.4% | Info-tone card, "Install Claude Code to send your message" |
| Rich, tail | 92.8% | 93.0% | Date separators, bubbles, work folds, code, footer |
| Rich, top | 92.6% | 92.8% | Dec 8 turn: heading, table, code block |
| Rich, mid | 92.5% | 92.7% | Framing offset (drive mechanics); same code region |
| Work expanded | 93.4% | 93.5% | Fold open, run summary row; framing offset |
| Streaming | 94.6% | 94.8% | Working header, Thought, partial text, Queue composer |
| Approval | 95.9% | 96.1% | Waiting line + Pending badge; interactive card needs a live daemon registry entry (M5) |

## Diffs found and fixed during the loop

- **Failure copy and tones** mirror the reference problem
  descriptions per kind (tool missing, signed out, usage limit,
  offline, update needed, model not found, bare failures), with
  tone-tinted cards and primary/secondary actions.
- **Work runs:** work between narration folds into one summary
  row ("Edited 1 file · ran 1 command", failures apart, "1 call
  failed" when no label), members indented when open; titled
  ACP calls classify by their leading verb.
- **Local time:** footer times and date separators use the
  framework clock's UTC offset; the reference renders in local
  time, not UTC.
- **Scroll:** the thread column is height-constrained so the
  list actually scrolls; the tail pin settles once metrics
  confirm the tail instead of fighting reader scroll; the
  100 ms tick no longer re-asks rows (a refresh per tick
  re-anchored the list to its end); short transcripts anchor at
  the top like the reference.
- **Support-fetch failures are silent:** a failed turn diff or
  tool-output hydration no longer raises the connection banner
  (the reference shows no card when a turn has no checkpoint).
- **User images** render as 64×64 cover thumbnails above the
  bubble; assistant images as 280px cards.
- **Tables** split into hairline rows in core (the framework
  Markdown reader has no tables); code blocks carry the
  reference header (language label, wrap toggle, copy).
- **Silence notice** is inline in the working header after 60 s
  of quiet ("· No response from …"), with a Stop button.

## Accepted differences

- **Code is plain mono.** The reference syntax-highlights code
  natively; highlighting is a dependency decision still open.
  Diff fences and patch-shaped output do render tinted.
- **Prose metrics** come from the framework Markdown reader:
  heading sizes, list indent, and inline-code chips differ
  slightly from the reference reader.
- **Working glyph** is the platform progress indicator; the
  reference uses its own matrix loader.
- **Run members** are indented tool rows; the reference draws a
  tree stem with file/command chips. Subagent and delegation
  launches stand alone instead of grouping ("N subagents").
- **Failure details** expand into the card body; the reference
  shows a separate details box with a copy button. Primary
  actions other than retry are inert until M5.
- **User-bubble footer** (copy + time) and the long-prompt
  "Show more" clamp are not implemented yet.
- **Code expand** for tall blocks is absent (wrap toggle is
  present); the earlier-page status row ("Scroll up for earlier
  messages" / loading / error) is not rendered yet, though
  paging works.
- **Prompt rail** ticks approximate the reference (first/last
  prompt emphasis; one tick component per loaded prompt — see
  perf notes).
- **Streaming caret** is a literal "|" at the text tail; the
  reference smooths the reveal. If live text ends inside a code
  fence the caret lands inside the block.
- **Composer overlay** is opaque on this host; the reference
  floats translucently over scrolled content (glass materials
  need macOS/Windows; Solid scope only here).
- **Context ring** in the composer is a static symbol until
  usage data is wired (M4/M5).
- Hover states have no compare evidence (the agent driver has
  no hover op); the reference-only code-hover shot is not
  reproduced.
