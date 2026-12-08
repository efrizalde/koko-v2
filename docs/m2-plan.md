# M2 plan — thread list / sidebar

Goal: the sidebar reaches 1:1 parity with populated data: projects,
thread rows with live states, search, and the sidebar's own chrome
(resize, collapse, persistence). The Draft surface and shell chrome
from M1 stay as-is except where the sidebar touches them.

## Reference capture first (before building)

Seed the dev daemon with representative data (multiple projects,
threads in each status: running, waiting, idle, error; long titles;
archived threads) and capture, at 1280x820 light+dark:

- Populated sidebar (projects expanded/collapsed, Recents list).
- Row states: hover, focused (keyboard), selected, pressed.
- Running-thread indicators (spinner/activity), unread marks.
- Sidebar at min (208) and max (480) widths; narrow-window shrink
  behavior (content+dock floor 416).
- Search open (field focused, results, no-results).
- Empty states per section (no projects, no recents) — M1 already
  has the empty capture; re-verify against the seeded build.

## Build

- Core: thread/project view state in `koko-core` (grouping by
  project, recency ordering, status mapping from protocol events);
  `LinkEvent::Event` invalidates lists (M1 ignores events).
- Data crate: `threads.get` on selection stays M3; M2 adds
  event-driven list refresh and search filtering (client-side over
  loaded lists first; daemon search only if the reference uses it).
- UI: virtualized thread list (framework list with row recycling;
  `appearance="none"` own-drawn rows to keep 1:1 row geometry:
  28px rows, 8px radius, ink-alpha hover/selected fills). For iOS
  parity later, the sidebar must become the route's scroller
  (`navigationSplit` pattern) — M2 records the constraint and keeps
  the desktop structure compatible; M6 does the platform split.
- Sidebar resize: drag handle, 208-480 clamp, persisted width
  (app storage), 260ms open / 200ms close drawer motion, instant
  under Reduce Motion and keyboard toggle.
- Keyboard: sidebar focus cycling (F6), arrow-key row navigation,
  Enter to open (opens M3 surface stub until M3 lands).
- Search: field + filter behavior matching reference (scope,
  debounce, keyboard dismissal).

## Parity + tests

- Parity entries: populated, hover, focused, selected, search,
  min/max width, both themes; compare % per entry, diffs
  fixed/accepted with reasons (icon glyphs remain platform symbols
  unless the reference glyph set is drawn as inline SVG — decide at
  M2 review whether icon parity is pulled forward).
- Driver tests: selection moves, search filters, resize clamps,
  collapse persists across relaunch (storage), live event updates a
  row without manual refresh.
- Perf: 500-thread list scroll frame check via driver; list
  re-render counters stay surgical (one row rebound per event).

## Out of scope for M2

Transcript rendering (M3), composer send path (M4), settings and
approvals (M5), mobile layouts (M6), pairing/multi-machine UI
(M5), glass materials on macOS/Windows (needs those runners;
Solid-scope parity continues on Linux).
