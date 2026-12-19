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
  pan math matching the contract/data clamps, so the pan
  handlers can delegate instead of open-coding arithmetic.

No composer feature was removed: drop, paste, picker, and
copy all stay.

## Exact contract change still needed (contract owner)

Removing `copyText` would delete real copy behavior, so the
fix is to move the clipboard write behind the data seam,
where the Rust module already runs:

1. `apps/koko/data`: add a clipboard-write request next to
   the existing storage request in `data/src/host.rs`
   (e.g. `Request::clipboard(text)` if the seam exposes one
   at the pin; if it does not, this step is framework work
   and Linux stays blocked upstream — verify against
   `exact-data-seam` before promising it).
2. `apps/koko/app.contract`: replace both `copyText(text)`
   calls (`copyDetails`, `copyRow`) with a mutation send,
   e.g. `send copied = copyToClipboard(text)`, keeping the
   `copiedKey = key` feedback in `copyDetails`. Regenerate
   `data/src/shapes.rs` in the same commit.
3. Re-run `exact build linux --plan`: with no `copyText`
   left, `clipboard_writer_required` is false, no `local/`
   package is declared, and the plan should be admitted
   with `rust.module` intact. `LinuxPlanInputs` above is
   the regression test for that state.

Until step 1 is verified against the seam, the honest
status is: Linux plan blocked on clipboard-writer vs
module combination, not on pan/drop gestures.
