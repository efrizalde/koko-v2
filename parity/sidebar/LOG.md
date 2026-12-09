# Sidebar parity log (M2)

Method: reference app and new app driven against the same seeded
daemon (fixed thread ids, pinned thread, one failing thread) at
1280×820. Compare percentages are the framework compare tool's
match score; min/max widths were captured through driver tests
(`stored sidebarWidth`) because the agent has no pan/state-write
op, and scored offline by pixel tolerance on the sidebar region.

Reference capture note: the reference app restores its workspace
between capture passes, so its `populated-light` and min/max
shots show the failed thread view rather than the draft page.
Those shots are filed here as the failed-state reference
(`failed-light`), and min/max compares select the same thread.

## Results

| State | Dark | Light | Notes |
| --- | --- | --- | --- |
| Populated (draft) | 96.8% | — | Light draft not captured by the reference pass; light evidence via selected/search/collapsed |
| Selected thread | 97.5% | 97.4% | Remaining diff is text antialiasing samples |
| Failed thread | 95.5% | 96.2% | Content gap is the transcript (M3): reference shows error cards, new app shows the empty state |
| Search palette | 97.9% | 91.1% → scrim fix, re-measured in empty state | Typed-text selection highlight in the driver is a capture artifact |
| Search empty | 97.7% | 98.1% | Palette box 672×150 vs reference 672×153 |
| Project collapsed | 98.1% | 98.1% | |
| Sidebar min 208 | sidebar region 86.1% (±12 tol) | 85.8% | Full-frame score includes the M3 transcript gap |
| Sidebar max 480 | sidebar region 90.5% (±12 tol) | 90.3% | |
| Hover | reference only | reference only | The agent driver has no hover op; hover behavior (pin/archive reveal, folder→chevron swap, row fill) is implemented via the `hover=` handler and covered by reasoning + unit tests, not by a compare shot |

## Diffs found and fixed during the loop

- Recency ties break on daemon sequence (`last_seq` desc), not id.
- Search is a command palette (672px, vertically centered by
  content height), not a sidebar filter; first hit carries the
  highlight fill; palette relative time is lowercase ("now")
  while the draft Continue list capitalizes ("Now") — the
  reference really does differ between the two surfaces.
- Continue list: fixed 320px title column, time at a fixed column.
- Draft page: Checkout chip bar overlaps the composer top;
  headline/eyebrow rhythm and composer position aligned to the
  reference within a few pixels.
- Sidebar header rhythm (brand 32px, New chat offset) and 6px
  sidebar inset; project title truncation width.
- Placeholder colour via the `::placeholder` part
  (`text.tertiary`); resting thread titles use `text.resting`.
- Thread title and Hand off live in the titlebar, not in a
  content header row.
- Light-theme palette scrim is stronger than dark
  (`surface.scrim` token).

## Accepted differences

- Platform symbol glyphs instead of the reference custom icon
  set (carried from M1; icon-set decision still open).
- Relative-time text differs with seed age ("Now" vs "12m").
- The notification bell's red dot (notifications surface is M5).
- The "Ask for approval" hand icon and composer model icon are
  platform symbols.
- Working/pending/monitoring glyphs, Older/More disclosures,
  and nested child rows are implemented from the reference
  source but were not exercised by the seed (no provider-backed
  running thread is available to the capture daemon).
- Coordinator row opens a draft targeted at the project; the
  full `coordinator.open` setup flow lands with M5 surfaces.
- Transcript content (M3) and composer send (M4) are out of
  scope for this milestone; thread view shows the reference
  empty state and header only.
