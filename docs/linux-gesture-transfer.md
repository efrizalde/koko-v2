# Linux gesture/transfer split

State as of 2026-12-19, framework pin
`23ac7cdcbe918dff76a00f08fe04482780d008e8`
(docs/framework-pin.md). Reproduced on this branch:
`exact build linux --plan` refuses with "Linux module calls
cannot be combined with a Rust query worker".

## What actually blocks

The older note (docs/exact3-data-layer.md) said a pan/drop
gesture conflict sat behind the clipboard one. At the pin
there is no pan/drop admission rule: the framework's
`cli/src/ops/linux.rs` refuses only when `rust.module.package`
is declared **and** the plan needs the Rust query worker,
which happens when either:

- a clipboard writer is required (`clipboard_writer_required`,
  i.e. any `copyText(...)` call in the contract), or
- a module/view package starts with `local/`.

Koko declares `rust.module` (`koko-logic`) and calls
`copyText` twice, so the plan refuses. The pan handles
(`pan=resizeSidebar`, `pan=dockResizePan`) and the composer
transfer events (`drop=composerDrop`, `paste=composerPaste`,
`showOpenFilePicker`) do not trigger the refusal; their
payloads arrive as event arguments.

## Split landed in crates

`crates/koko-platform/src/interaction.rs` now owns the
classification so this stays testable without the framework:

- `HostInteraction` + `InteractionClass::{Gesture, Transfer}`:
  pan-resize is the only gesture; file drop, clipboard
  paste/write, and file picker are transfers.
- `forces_linux_query_worker()`: true only for
  `ClipboardWrite` at the pin.
- `LinuxPlanInputs::blocker()`: mirror of the pin's admission
  rule, with tests covering the current shell (blocked),
  gestures+drop without copy (admitted), `local/` package
  (blocked), and no-module (admitted).
- `ResizeTarget::panned_width()`: sidebar (208..=480, drag
  right widens) and dock (416..=1600, drag right narrows)
  pan math matching the data-layer clamps, so the pan
  handlers can delegate instead of open-coding arithmetic.
  Note the contract dock `min-width` is now 280 (compact
  floor, `docs/m9-transcript-composer.md`) while the
  data/platform width clamp stays 416 — 280 is a rendered
  flex-shrink floor only, not a selectable dock width.

No composer feature was removed: drop, paste, picker, and
copy all stay.

## Seam move verified impossible at the pin (2026-12-19)

Removing `copyText` would delete real copy behavior, so the
intended fix was to move the clipboard write behind the data
seam, where the Rust module already runs. That was checked
against the framework and does not exist yet:

- `exact-data-seam` at the pin has no clipboard request.
  `Request` constructors are HTTP (`get`/`post_json`/
  `socket`), `storage`, surface capture/restore, `native`,
  `auth`, `listen`, and `continuation` — nothing that writes
  the clipboard, and no `clipboard` mention anywhere in
  `data/seam/src`. The framework checkout head
  (`125e1d80a7c6`, ahead of the pin) is the same, so a pin
  bump does not fix this either.
- The other contract spelling does not help. Replacing both
  `copyText(text)` calls with the standard package
  (`use writeText from "@exact/clipboard"`, `writeText(text=
  text)` as a statement, `@exact/clipboard` added to
  `app.json` `packages`; grant `clipboard.write` already
  declared) passes `exact check app.contract`, but
  `exact build linux --plan` refuses with the identical
  "Linux module calls cannot be combined with a Rust query
  worker". That matches the framework source:
  `clipboard_writer_required` counts an `@exact/clipboard`
  `writeText` module send as a clipboard writer too
  (`clipboard_command_for::<true>` in
  `engine/core-plan/src/code.rs`), so any real clipboard
  write plus `rust.module` is refused on Linux.
- A mutation into the data crate cannot substitute: with no
  seam request to issue, the handler could only no-op
  (copy silently broken everywhere) or write the OS
  clipboard itself from the logic worker (no display or
  clipboard-ownership guarantee there, and the same contract
  serves web/macOS/Windows, where the data code has no OS
  clipboard). `Request::native` is not routed by the Linux
  host at the pin either. All of those delete or break real
  copy behavior, so none was taken; `copyText` stays.

## What unblocks Linux (framework work)

Either of these upstream changes, then the in-repo move is
small:

1. A clipboard-write request in `exact-data-seam` (e.g.
   `Request::clipboard(text)` answered by the host, like
   `Request::storage`). Then: add the request next to storage
   in `apps/koko/data/src/host.rs`, replace both
   `copyText(text)` calls (`copyDetails`, `copyRow`) with a
   mutation send keeping the `copiedKey = key` feedback,
   regenerate `data/src/shapes.rs` in the same commit, and
   re-run `exact build linux --plan` — with no clipboard
   writer in the plan and no `local/` package, admission
   should pass with `rust.module` intact.
   `LinuxPlanInputs` above is the regression test for that
   state.
2. Or the Linux live product learning to combine module
   calls with the Rust query worker, in which case
   `copyText` (or `writeText`) stays as-is and only the
   admission rule changes.

Until one lands, the honest status is: Linux plan blocked
upstream on clipboard-writer vs module combination — not on
pan/drop gestures, and not fixable from this repo without
removing copy.
