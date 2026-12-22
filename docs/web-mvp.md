# Web MVP status (2026-12-19)

Goal: a web build Grope can open on Windows. (At writing the
Exact Windows preview could not do images/HTTP/native modules;
the fork has since landed the native module, HTTP/WebSocket
carrier, live refresh, `data:`/`symbol:` image rendering,
routed text fields, inline Svg + host commands, declared
plan fetches, and paste/selection/pan/drop handlers —
`docs/exact-fork-plan.md` — and degrade mode there is now
gone (fork `348a723a19` landed end lists, percentage row
insets, and decorations; MVP run 50550362680, 17.9MB
real artifact; the artifact now also carries the
single-file `koko.exe` double-click build), but it is
still untested on a real Windows
machine (drag-over dispatch landed on fork 82036c8df3 and
attachment upload `body_from` plus styled field paint on
fork 8b8171150e, line-clamp on fork 02147f8d00, and the
form label clamp field on fork 09018564b8, and
indeterminate progress paint on fork 3576fac7e3, and
IME/mid-text editing on fork a6be2ba2be, and authored
line-height/letter-spacing in DirectWrite labels on
fork b97758dc9f, and symbol tint/http(s) images/multi-run
measure on fork d68d5e229b (slice 17), all
device-untested), so a web build
would still help. The refusal chain below is unchanged.)

## Restructure landed

Every `markup="markdown"` text now reads a direct row field:
find-highlight segments are `SegRow { text, mark }` rows and
table cells are `CellRow { text }` rows on `TranscriptRow`
(data crate fills both; shapes regenerated). Rendering is
identical; the previous computed forms (`seg.slice(1)`,
`cell` from `r.text.split("\t")`) are gone.

## Refusal chain (exact --static-web build / exact dev web)

1. Before: `web.static-required: Row Markdown text is not a
   row field path` at computed markdown segments.
2. After restructure: `web.static-required: Row Markdown list
   is windowed; read an ungated baked resource's list field
   directly or use constant Markdown` — nested segment/cell
   lists inside the virtualized transcript list count as
   windowed. Direct-field markdown (`text r.text
   markup="markdown"`, prose) is admitted.
3. Experiment: `virtualized=false` admits the markdown but
   refuses keyed reveal (`scrollIntoView` with key needs
   `list virtualized=true`), and dropping virtualization
   breaks the 1,000-message scroll perf gate. Reverted.
4. Behind that (verified earlier on feat/swarm-pack): even
   with markdown stripped, `web.rust-bake-carrier: App source
   link: The source still needs a carrier for runtime
   arguments or refresh` — the static emitter cannot carry
   Koko's live daemon link source or mutations. `exact dev
   web` uses the same emitter and fails identically (serves
   HTTP 500).

## Conclusion

Web MVP is blocked in the framework, not the contract: it
needs a runtime carrier for live Rust resources/mutations,
and markdown admission inside virtualized lists (or find
highlight via atoms + tables as single markdown rows, which
still hits the carrier). Do not delete markdown, find
highlight, tables, or virtualization to chase the emitter.
