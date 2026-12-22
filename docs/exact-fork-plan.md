# Exact fork plan (efrizalde/exact, branch koko-windows-host)

Grope forked expo/exact like zed/gpui for main koko. Goal: Koko MVP on Windows.
Pin base 23ac7cd. Windows preview refusals live in host/windows/src/lib.rs
Program::admit + form/src/admit.rs FormPlan::admit.

## Gaps, smallest first
1. Refusal -> degradation (LANDED slice 1, removed in slice 8):
   EXACT_WINDOWS_DEGRADE=1 warned
   instead of refusing Image/Svg/TextInput nodes, fetches, app sources,
   modules, commands, link targets, missing format-7 constructs. Plan opens;
   unsupported parts inert/empty. Effort: hours. Risk: engine may fault on
   missing data at runtime — verify on device.
2. Images: SLICE LANDED on fork (51c82860d2,
   host/windows/src/images.rs). The shared CPU painter already blits
   a Picture per image source (Host::pictures_with); the Windows
   host now supplies the provider: data:image/svg+xml (percent or
   base64; exact-svg-file parse + exact-vector record, CPU
   rasterized — SMIL still values draw), data:image/png|jpeg|webp
   base64 (image crate, Linux raster limits), and symbol: glyphs
   in fixed neutral ink, all cached per source. Image nodes admit
   without degrade (dynamic_images links). Still empty boxes
   at that slice: http(s)/asset sources, symbol tint (provider
   sees only the source string), dash/cap/join exactness.
   (Inline Svg subtrees were empty then; slice 6 landed them.)
3. HTTP/source carrier: SLICE LANDED on fork
   (host/windows/src/carrier.rs + module worker thread).
   Answer::Later executes: daemon HTTP (ureq, Linux agent shape),
   storage payload files under %LOCALAPPDATA%\exact-windows\<app-id>
   (EXACT_WINDOWS_DATA_DIR overrides), one two-way WebSocket stream
   (tungstenite) whose frames fold into the module after the first
   value commits; reconnect backoff + 45s socket idle are host-owned
   (deadlines cannot cross the module seam; koko-data no longer sets
   them). Resource targets thread from the plan so the socket binds
   to its owning resource; mutation calls send on it. Async answers
   wake the window loop (tick settles the mailbox). Still refused by
   name: non-socket streams, surface/native/auth, continuations,
   listeners. (Declared plan fetches were still None then;
   slice 7 landed them.)
   Daemon-event topic announce refreshes live (fork 59458e6a98):
   announced topics cross the logic ABI in the call reply, the
   Windows host maps them to the sources watching the topic, and
   settle re-asks those resources with no input turn (proven by
   module test a_socket_frame_announce_refreshes_watching_resources_live
   on windows-latest). koko-logic therefore builds against the fork
   rev; a module built at the upstream pin announces nothing and
   rows update on interaction turns only. (Attachment upload
   body_from has since landed — slice 12 below.)
4. Native module (rust.module koko-logic): SLICE LANDED on fork
   (host/windows/src/module.rs). EXACT_WINDOWS_MODULE=<dll> loads the
   logic cdylib via LoadLibrary/GetProcAddress, checks exact_logic_abi,
   runs metadata/bind/activate, answers app-source calls through
   logic/abi call_request/call_reply. `exact-windows --check-module
   <dll> <plan>` verifies headlessly. Staged host work executes via
   slice 3; resource targets thread from the plan (mutation index
   still unmapped: mutation calls carry target=None + Mutation
   socket turn).
5. Text fields in routed apps: SLICE LANDED on fork (0c4f4db4cc).
   Route taken was the display host, not FormPlan: the shared
   display host already types into the focused field, paints
   value+caret, and posts Event::Text; Windows only blocked
   admission, refused painted editable controls, and never sent
   printable keys. Now TextInput admits, WM_CHAR/Backspace edit,
   Ctrl+V pastes clipboard text, and data links stay linked with
   admission on the host's data path, so routed plans with
   resources admit without degrade for sources/inputs. Proven by
   fields_tests::typed_text_reaches_the_module_and_renders
   (click focus, type, paste, backspace; module mutation receives
   the draft, echo resource re-renders). Still degrade-gated
   at that measurement (cleared by slices 6–8), measured on
   the real koko plan by --check-plan in MVP run
   50529507509 (no-degrade refuses on Svg; degrade admits):
   inline Svg/SvgPath/SvgCircle nodes, declared plan fetches,
   host commands (setSelectionRange; missing constructs
   copyText, showOpenFilePicker, drop/pan/paste/selectionchange
   handlers, decorations, list insets). Inputs, resources, and
   app sources no longer need degrade.
   Limits at that slice: caret stayed at text end (no
   mid-text editing or selection), field paint is
   single-line (long composer text scrolls left), no IME
   composition, paste fires the input handler not the paste
   handler (no image paste). IME/mid-text editing has since
   landed (slice 15, fork a6be2ba2be, device-untested).
6. Inline Svg + host commands: SLICE LANDED on fork (4515e5c130).
   Inline svg subtrees lower from the plan catalogue
   (exact_vector::lower::lower_catalogue, the packager's route)
   and rasterize in the shared painter; bound/theme paint drew
   in neutral ink at that slice (the provider saw the site, not
   the resolved row colour), so the logo and context ring read
   mid-tone on both schemes (bound paint resolved to the node's
   colour in slice 18). copyText writes the system clipboard (press
   activation only), showOpenFilePicker opens the system dialog
   and delivers each chosen path to the named field's change
   handler, setSelectionRange/selectText/setRangeText apply to
   a field selection that typing and paste replace and the caret
   paints at. Admission gains a Windows presenter
   (AdmissionHost::Windows) so these constructs admit without
   degrade at admit and at boot. Proven by
   commands_tests::svg_and_host_commands_run_without_degrade.
   Still degrade-gated at that measurement (cleared by
   slices 7–8) on the real koko plan, measured by
   --check-plan in MVP run 50537049526 (no-degrade refuses on
   the HTTP carrier; degrade admits): declared plan fetches (no
   declared-fetch HTTP executor; module carrier HTTP is
   separate), drop-target/pan/paste/selectionchange handlers,
   prop.decorations, list row-percentage insets and
   window-policy. Svg and the three commands no longer appear
   in the missing-constructs list.

## Order
1 degrade (open shell) -> 4 module -> 3 HTTP -> 2 images -> 5 fields
-> 6 inline Svg + host commands -> 7 declared fetches +
paste/selection/pan/drop -> 8 end lists/insets/decorations
(degrade removed) -> 9 drag-over dispatch -> 10 single-file
double-click build -> 11 styled field paint -> 12 attachment
upload body_from -> 13 line-clamp -> 14 indeterminate
progress paint -> 15 IME/mid-text editing -> 16 Geist/
DirectWrite capture parity -> 17 symbol tint, http(s) images,
multi-run measure -> 18 editor authored fonts, inline Svg
bound paint, baseline verdict -> 19 inline-code chip paint.
1, 4, 3, 2, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, and 19 have
landed, including live daemon-event refresh via the
announce transport (koko-data/koko-logic now build
against fork rev `a6be2ba2be`, slice 15): staged daemon
HTTP/WebSocket/storage work runs
(needs kokod or KOKO_URL+KOKO_TOKEN) and announced topics re-ask
watching resources with no input turn. Images landed after that
(51c82860d2): data:/symbol: sources decode and render. Text
fields landed after that (0c4f4db4cc): composer typing reaches
the module. Inline svg + host commands landed after that
(4515e5c130): logo/ring render, copy/picker/selection work. Still not usable-complete: the Windows preview is
untested by Grope on a real Windows machine, and parity,
signing (the unsigned per-user `koko-setup.exe` dev
installer merged at `fc2cd5f` from `4d3db02`, silent
install/uninstall tested in CI, device-untested; signing
is a Grope decision), and the gaps named per slice remain.
The Svg/host-commands slice landed on integration (`990e28b`,
`10300a3`; MVP run 50537049526 success, windows-exact-preview
17.8MB real). Declared plan fetches and the remaining
constructs named above have since landed (slices 7–8) and
degrade mode is gone. Retest upstream pin monthly; keep
fork diff minimal for rebase.

7. Declared fetches + paste/selection/pan/drop: SLICE LANDED on
   fork (5f79a9b51d + 2ef6bd2e5c). Declared plan fetches execute
   on a FetchHttp carrier (same ureq agent shape as staged module
   work, off the window thread), so fetches admit without
   degrade. Paste dispatches the ClipboardEvent handler and
   inserts unless preventDefault (files/oversized text stay the
   handler's); selectionchange reports the caret after paste and
   typing; pan travel from a held pointer reaches pan handlers
   (sidebar/dock resize); WM_DROPFILES delivers dropped paths to
   the topmost drop target as a DragEvent. dragenter/dragover/
   dragleave admit with the family but are not dispatched by the
   shell drop path, so drag-over state did not light up yet (landed in slice 9 below).
   Proven by fetch_paste_tests (declared-fetch round-trip against
   a local server; paste + selectionchange + pan + drop in one
   plan, admitted without degrade), green on windows-latest in
   fork run 50542750638. Measured on the real koko plan by
   --check-plan in MVP run 50542944440: no-degrade now refuses
   on exactly three constructs — list.row-percentage-inset (5),
   list.window-policy (1), prop.decorations (2); degrade admits.
   Those three were the whole remaining degrade surface
   (cleared in slice 8 below).

8. End lists, percentage row insets, decorations: SLICE LANDED
   on fork (348a723a19); degrade is gone. The three measured
   remainder constructs now work instead of warning:
   scroll-start="end" opens the transcript list at its end in
   the shared display host and scrollFollowEnd keeps it there
   as rows arrive or measure (scrolling away stops the
   following); percentage padding/margins inside list rows
   admit on Windows and resolve against the list width in the
   measured row height; a textarea's TextDecorations record
   crosses as its schema column (named JSON), resolves against
   the compiler's decoration style table, and paints its spans
   (background, colour, underline/strike; light-dark() then
   took its light side, matching the painter's white field
   ground — scheme-aware since slice 11) in the composer. EXACT_WINDOWS_DEGRADE no longer exists:
   admission refuses plainly, the forms runner routes
   text-input plans to form admission as upstream does, and
   the display host (exact-windows.exe) is the app path.
   Proven by list_decoration_tests on the fork (admits
   plainly, opens at the end, row height carries the resolved
   inset, span pixels paint, growth is followed) and by the
   real koko plan admitting under --check-plan with only
   EXACT_WINDOWS_MODULE set. Still not usable-complete:
   untested by Grope on a real Windows machine,
   parity/signing remain (unsigned per-user dev installer
   merged at `fc2cd5f`; attachment body_from landed in
   slice 12).

9. Drag-over dispatch: SLICE LANDED on fork (82036c8df3, merge
   8533ebe3d2). OLE IDropTarget supersedes WM_DROPFILES;
   DragEnter/DragOver/DragLeave/Drop dispatch dragenter/
   dragover/dragleave/drop DragEvents to the innermost painted
   control declaring a drag/drop handler (a field inside the
   composer no longer shadows it, for hover or drop). Only file
   drags accepted (DROPEFFECT_COPY); non-file drags refused.
   Proven by fetch_paste_tests::drag_over_lights_and_clears on
   windows-latest in fork run 50557659456 (all six test steps
   passed; run cancelled externally during logic-ABI step and
   fork Actions later disabled repo-wide, so release build
   proof rides koko-v2 MVP build). Device-untested: real
   Explorer hover lighting the composer border unproven.

10. Single-file double-click build: SLICE LANDED on fork
    (9c9f63ee86). Plan + logic dll + Geist fonts append to
    exact-windows.exe as a footer-described bundle
    (scripts/bundle-windows-exe.py); the result ships as
    koko.exe. Launch with no arguments and no environment
    extracts dll/fonts once to a content-addressed
    %LOCALAPPDATA%\exact-windows\bundle-<hash> dir and runs
    the bundled plan. Unbundled, no arguments loads app.plan
    beside the exe and koko_logic.dll beside it is the
    default module. GUI subsystem: no console on double-click;
    launch errors show a dialog. MVP workflow gates on
    `koko.exe --check-bundle` with env cleared (extract +
    admit + module handshake). kokod running (or
    KOKO_URL+KOKO_TOKEN) is still required for data.

11. Styled field paint: SLICE LANDED on fork (a330e524df +
    8b8171150e). The shared display painter painted a control's
    authored box, then its face painted a white ground and black
    frame over it, so the composer textarea showed as a white
    box in dark mode. The face now keeps an authored ground,
    frame, corners and text ink, and supplies the plain white
    ground and frame only for what the author left unsaid;
    unstyled fields are unchanged. Decoration spans carry both
    sides of light-dark() and paint the side the authored
    ground resolved in, so dark-scheme marks are light-on-dark
    instead of dark-on-dark. Proven by
    a_styled_field_paints_its_authored_ground_not_the_hosts_white
    (authored/dark/framed/plain fields and the same marked draft
    in both schemes), run on windows-latest in the koko-v2 MVP
    job (fork Actions are disabled repo-wide; dispatch returns
    422). Device-untested.

12. Attachment upload body_from: SLICE LANDED on fork
    (c5299ab818, head 8b8171150e). A staged upload's body_from
    path and its 120 s timeout were both refused at the logic
    ABI, so attachment upload could never run on Windows. They
    now cross in an additive wrapper (tag 18) an older host
    rejects before effects: app:/ path only, held/stream terms
    refused by name. The carrier reads the staged app file
    host-side (64 MiB cap; a missing file fails as NotFound
    before any request) and runs the exchange under the
    module's deadline instead of the agent's 15 s global one.
    koko-data/koko-logic pinned fork rev 8b8171150e at this
    slice so the shipped dll encodes the wrapper (pin has
    since moved to a6be2ba2be, slice 15). Proven by
    a_body_from_a_file_crosses_the_module_seam_by_path (codec
    round-trip and refusals) and
    later_upload_posts_the_staged_file_body (local server
    receives the staged bytes with the filename header, a
    slower server ends as Timeout, a missing file as NotFound),
    run on windows-latest in the koko-v2 MVP job.
    Device-untested: a real pick/drop/paste upload against a
    live kokod is still owed.
13. Line-clamp: SLICE LANDED on fork (09018564b8). Clamped
    paragraphs measured and painted every wrapped line in both
    the bitmap and DirectWrite hosts, so sidebar/project/thread
    titles wrapped to two or three lines instead of
    ellipsizing on one. Both measurers now cap at the clamp
    and both painters ellipsize the last line, matching the
    Pango host. Headless recapture (parity round 3, light):
    sidebar selected 94.22% -> 94.47%, transcript rich-bottom
    84.56% -> 85.09%, composer draft 90.95% -> 91.53%
    similarity vs the v0.3.2 references (bitmap-font harness,
    scroll/seed offsets included; not a parity claim).
    koko-data/koko-logic pinned fork rev 09018564b8 at this
    slice (pin has since moved to a6be2ba2be, slice 15).
    Device-untested.
14. Indeterminate progress paint: SLICE LANDED on fork
    (3576fac7e3, branch feat/parity-progress). The shared
    display painter drew an indeterminate progress with the
    plain field face (white ground, black frame), so the
    sidebar working glyph was a solid 18x18 white square on
    the dark ground and no authored ground, frame or colour
    could talk it out of painting one. It now paints a ring
    of dots in its ink over the scene ground; a valued
    progress keeps the plain track and bar. Proven by
    an_indeterminate_progress_paints_dots_not_a_white_box in
    the linux pixels suite (15/15). Headless recapture
    (parity dark round, scheme-switch harness: scratch plan
    with root color-scheme=dark): sidebar selected
    94.41% -> 94.62%, transcript rich-bottom 85.01% ->
    85.23%, composer draft 93.11% -> 93.33% similarity vs
    the v0.3.2 dark references (bitmap-font harness,
    scroll/seed offsets included; transcript scroll varies
    run to run, so its delta is indicative only; not a
    parity claim). The same round measured the rail active
    fill at alpha 0.11 (was fill.hover 0.039) and a missing
    rail divider + add-space chip, fixed in koko-v2 tokens/
    contract. koko-data/koko-logic pinned fork rev
    3576fac7e3 at this slice (pin has since moved to
    a6be2ba2be, slice 15). Device-untested.
15. IME/mid-text editing: SLICE LANDED on fork
    (a6be2ba2be). The fork pin in koko-data/koko-logic
    moved from 3576fac7e3 to a6be2ba2be for IME and
    mid-text editing in routed text fields, superseding
    the slice-5 caret-at-end/no-IME limits. Single-line
    field paint is unchanged in the docs' evidence.
    Device-untested; no parity claim follows.
16. Geist/DirectWrite capture parity: the shipped host never
    painted Geist. The MVP job built `exact-windows` without
    the `directwrite` feature (only `exact-windows-form`
    carried it), so `koko.exe` used the bitmap strike at every
    size — the strike scales by whole multiples of 16px, so
    10–20px text all painted at one size and weight — and the
    bundled `fonts/` were never loaded. Fixed in koko-v2 CI:
    the host builds with `--features directwrite`, a failed
    build no longer masks as success, and the exe cache key
    rotated so a cached bitmap exe cannot survive. Headless
    capture now rides the MVP windows job
    (`scripts/parity/capture_test.rs` renders the real plan
    at 1280×820 through the display host, bitmap and
    DirectWrite, light and a root-`color-scheme="dark"`
    scratch plan; `compare.py` scores both, captures upload
    as `koko-parity-captures-<sha>`). Boot shell only — no
    daemon in CI, so sidebar/transcript/composer references
    score as cross-state context, not parity. Run
    50619739256 (light) and 50627816742 (light+dark): vs
    connecting-light, bitmap 97.74% similarity / mean-delta
    1.48, DirectWrite Geist 97.72% / 1.13; vs empty-light
    90.52% / 2.67 → 90.52% / 2.32; vs connecting-dark
    96.48% / 1.73 → 96.46% / 1.48; vs empty-dark 89.03% /
    3.22 → 89.04% / 2.96. Cross-state context in the same
    runs: sidebar selected 88.83% / 3.51 → 88.80% / 3.17
    light, 87.35% / 4.45 → 87.33% / 4.22 dark; transcript
    rich-bottom 82.47% / 6.08 → 82.46% / 5.74 light,
    81.45% / 7.83 → 81.44% / 7.59 dark; composer draft
    89.13% / 3.61 → 89.14% / 3.27 light, 87.64% / 4.50 →
    87.65% / 4.25 dark (boot shell vs seeded references, so
    these bound the text improvement, not surface parity).
    Similarity is flat because most pixels are flat ground;
    mean-delta and ink extents carry the text signal:
    "This computer" ink width 84px bitmap → 90px DirectWrite
    = reference 90px, "New chat" 54 → 59 = reference 59,
    ink counts roughly halving toward the reference. Top
    remaining text deltas, in order: (1) authored
    `line-height`/`letter-spacing` in DirectWrite labels:
    LANDED on fork (b97758dc9f). Style carries
    `line_height`/`spacing` from `ParagraphFacts` (paint)
    and the measurement runs (measure, max authored pitch
    vs paragraph strut); `SetLineSpacing(UNIFORM, pitch,
    natural baseline + half-leading)` and
    `IDWriteTextLayout1::SetCharacterSpacing` apply in the
    shared measure/paint layout path, so prose 14px/23px
    measures and paints at 23px pitch (was Geist natural
    18.2px). Unit tests (pitch/measure height, spacing
    advance) pass in the MVP windows job fork-tests step,
    run 50643468023; fork Actions is disabled, so that job
    is the windows-latest verification route. Limits:
    explicit line-height 0 reads as natural, editor field
    text keeps its fixed pitch (multi-run collapse has since
    landed, slice 17). Capture
    re-score after this slice (2026-12-20, at `8dd1345`):
    the MVP run 50643468023 above already cloned fork head
    `b97758dc9f`, and its four boot captures (bitmap and
    DirectWrite, light and dark) are byte-identical to the
    pre-slice run 50627816742 captures — the boot shell has
    no multi-line prose, so every boot-shell number above is
    unchanged and the slice is invisible there. Seeded
    Geist numbers are still owed: the CI capture
    (`scripts/parity/capture_test.rs`) has no daemon and no
    clicks, so a workflow dispatch cannot reach the seeded
    sidebar/transcript/composer scenes. The seeded headless
    bitmap-harness recapture at the same head (fakedaemon
    seed, 1280×820, deterministic byte-identical reruns)
    measures sidebar selected 94.68% light / 94.62% dark,
    transcript rich-bottom 85.30% / 85.23%, composer draft
    93.64% / 93.75% similarity (mean-delta 3.46/3.67,
    9.13/10.06, 3.85/3.73) vs the v0.3.2 references — light
    sidebar/transcript +0.21 over slices 13–14 from the
    intervening rail/progress/composer-anchor slices, dark
    and composer unchanged (composer boot frame
    byte-identical to the `38d52aa` capture). The bitmap
    painter ignores authored line-height (transcript prose
    paints at 18px pitch vs the reference 23px), so these
    numbers cannot show the DirectWrite slice; they are a
    floor, not a parity claim. Largest remaining deltas are
    harness seed/state offsets, not geometry: transcript
    scroll sits ~87px (one turn) below the reference,
    sidebar Alpha stays expanded with no Recents section
    where the reference collapses it, and the draft scene
    is a project draft vs the free-chat reference.
    Seeded Geist numbers landed 2026-12-20: the fakedaemon
    seed + clicks ported into the MVP windows job
    (`scripts/parity/fakedaemon.py`, click/settle env on
    `capture_test.rs`; run 50663825220, fork head
    d68d5e229b, captures in
    `koko-parity-seeded-captures-<sha>`) measures, light/dark
    similarity (mean-delta): sidebar selected 94.68%
    (2.93) / 94.61% (3.34), transcript rich-bottom 85.51%
    (7.17) / 85.43% (8.61), composer draft 93.47% (3.38) /
    93.60% (3.51), composer model-picker 90.45% (3.82) /
    91.36% (4.12). Against the bitmap floor above, similarity
    is flat-to-+0.21 (most pixels are flat ground) while
    mean-delta improves on every surface (transcript
    9.13→7.17 light, 10.06→8.61 dark — the 23px prose pitch
    now paints); composer draft similarity dips 0.17/0.15
    despite the better mean-delta. Top remaining deltas are
    still seed/state, not text: transcript scroll ~one turn
    below the reference, sidebar Alpha expanded with no
    Recents, model-picker popover empty under the seed
    catalog, inline-code chip unpainted in prose (chip
    since addressed by slice 19 on fork branch
    `feat/code-chip-paint`; merge/recapture pending).
    Seed alignment landed after that measurement: the
    references were captured per milestone against a changing
    seed, so `fakedaemon.py` now takes a profile per scene
    (sidebar = M2 seed without the M3 fixture threads, so
    Recents is on screen; composer = M4 Alpha order with
    Streaming second; full = transcript order), Recents/
    Continue order is Brainstorm before Quick question, the
    provider catalog is seeded (reference agent order, Codex
    models, Claude Sonnet/Opus), transcript footer stamps run
    9:12–9:16 like the reference, and the composer scenes
    click New chat first (free-chat draft, not the boot
    project draft). Remaining deltas are not seed state and
    were not faked: the transcript offset is cumulative row
    pitch (bitmap capture turn pitch ~158px vs reference
    ~135px; the bottom anchor aligns the last turn and the
    first turn falls off the top), so scrolling the harness
    up would mask a geometry delta; the model-picker chip
    still reads Claude Code/Default because the reference's
    Codex/GPT-6.1-Sol/Low came from stored client defaults,
    and the popover overflows the top of the frame (agent
    rows for Codex/Claude/OpenCode off screen, as in the M4
    new-app capture), so the Codex pane cannot be reached by
    capture clicks until the popover fits (since
    corrected at `ebdf6fa`, merged `cc17b06`: the panel
    was clipped by the workspace card's
    `overflow="hidden"` at y=47, not overflowing —
    the authored bottom anchor places the restored
    404px border-box picker at y=9..413 and the card
    no longer clips popovers); the free-chat
    draft shows a Continue list the reference draft does not.
    Local bitmap A/B at the same plan/logic (light, old seed
    and clicks vs aligned): sidebar 94.68→95.07% (mean-delta
    3.46→2.93), composer draft 93.64→95.49% (3.85→3.23),
    model-picker 90.63→90.95% similarity with mean-delta
    4.33→4.47 (seeded Claude pane ink where the reference
    shows the Codex pane), transcript unchanged at 85.30%
    (footer stamps only). Re-measure seeded Geist on the
    next MVP windows run after merge.
    (2) Baseline: single-line labels paint ~0–2px below the
    reference ink top depending on row geometry ("New chat"
    ink y 143–152 vs reference 141–150; "This computer"
    exact), consistent with DirectWrite's natural baseline
    inside a ceil(1.3em) measured box vs the reference
    line box; re-measured on the seeded captures above:
    sidebar ink rows sit +1px vs the reference in both
    themes and every scene, so the delta is real but small
    and uniform (slice 18 verdict: row placement, not the
    label baseline; no paint shift). (3) Weights/sizes check
    out: sidebar title ink width matches Geist Regular 14px
    (reference "Fix the flaky checkout test" 168px ink,
    170.0px advance), brand 15px/700, prose pitch authored
    23px. Device-untested; no parity claim follows.
17. Symbol tint, http(s) images, multi-run measure: SLICE
    LANDED on fork (6f9c0800a0 + d68d5e229b, head
    d68d5e229b). Symbols painted in the provider's fixed
    neutral ink whatever `color=` the contract authored
    (rail/provider/status icons all mid-grey); the shared
    painter now recolours a symbol to its node's colour —
    the companion carries a symbol's authored-or-inherited
    colour as its tint — and an authored tint paints a
    raster silhouette, while untinted rasters keep their
    pixels. http(s) image sources (transcript/user images)
    were empty boxes; they now fetch off the window thread
    with the carrier's agent shape (no redirects, 5s/15s
    deadlines, 8 MiB cap, at most 8 in flight), decode by
    the data-URL raster/SVG routes, cache hits and
    failures, and wake the loop on landing so the next
    settle paints them. DirectWrite measurement collapsed
    a multi-run paragraph to its first run's face/spacing;
    each run range is now re-faced (size, weight, slant,
    family/collection, letter-spacing) over the same
    whitespace collapsing. The form runner also measures
    with the plan's shipped families instead of system
    faces. Proven locally: exact-linux pictures 9/9
    (symbol inherited/authored/paired colour, currentColor
    change, untinted photo), exact-windows images 6/6
    (local-server http PNG/SVG fetch, wake, cache, 404
    cached empty); the MVP windows job fork-tests step now
    also runs those three tests, and labels:: covers the
    multi-run measure test on windows-latest. No data/logic
    pin bump: host/engine paint only, the module ABI is
    unchanged (pin stays a6be2ba2be; the host floats on
    koko-windows-host). Still named at that slice, since
    resolved by slice 18: the baseline delta (slice 16
    item 2 — verdict: row placement, not baseline), editor
    field text bitmap/fixed pitch and the TSF editor's
    Segoe UI 16px/22px pitch, and inline Svg bound paint
    in neutral ink. Still named at that slice: redirecting
    image URLs — capped-redirect following has since landed
    on fork branch `feat/image-redirects` (`42765d1f0f`),
    tests wired into MVP CI at `0765fe6`; merge to
    `koko-windows-host`/windows-latest proof not claimed
    here. Device-untested; no parity claim follows.
18. Editor authored fonts, inline Svg bound paint, baseline
    verdict: SLICES LANDED on fork (editor-fonts
    c1ec15e716..f432e78f26, svg-bound-paint 51c85e30e5,
    dwrite-baseline 0462d21671; merged head bb30a5e2f7).
    Fields are offered to native painters in their authored
    face: the display host paints field text, caret, and
    selection via DirectWrite in the plan face instead of
    the bitmap strike at a fixed pitch, the form runner
    resolves authored field fonts into the editor, and the
    TSF editor takes the authored size, line-height pitch,
    and letter-spacing (caret advance and selection height
    follow the authored pitch, not Segoe UI 16px/22px).
    Inline Svg bound paint resolves to the node's colour:
    the vector provider is asked per mounted root with its
    scheme and the engine's resolved paint rows, so bound
    color/fill/stroke, currentColor, and a light-dark()
    pair's scheme side rasterize in that ink, cache by
    resolved ink, and re-rasterize/repaint when a bound
    colour changes; authored static colours are unchanged
    and symbol/data-URL drawings keep neutral coverage ink.
    Baseline verdict (tests-only pin, no paint shift): the
    seeded captures' sidebar ink +1px is row placement,
    not the label baseline — the selected row's fill is
    also 1px lower, ink sits 9px below the fill top in
    both, and the machine row's ink is exact, so a -1px
    paint hack would break the exact rows. The pin holds
    the geometry: natural single-line measure ceils the
    line height while the baseline stays the paint
    layout's, authored pitch moves baseline and ink by
    half-leading, and centred in a 28px row the snapped
    measured box lands ink within half a pixel of the
    ideal centred line box at either pitch. Measured
    seeded Geist numbers (MVP run 50663825220, fork head
    d68d5e229b, light/dark similarity): sidebar selected
    94.68/94.61, transcript rich-bottom 85.51/85.43,
    composer draft 93.47/93.60, composer model-picker
    90.45/91.36 — the floor these slices paint against,
    still no parity claim. Proof routes: svg-bound-paint
    fork-tests green in MVP run 50670956376 and the
    baseline pin in MVP run 50671090184; the editor slice
    was labels/form-desktop verified only, and its first
    windows compiles failed in sequence — E0618 style and
    pitch helper shadowing (50679161379, 50685023175),
    caret top/height at the glyph box instead of the pitch
    row (50689079130, 50692839168), and a form-bin borrow
    (50696426391) — each fixed on the editor branch and
    re-merged. MVP run 50701718111 (integration 68a1c0a,
    fork head bb30a5e2f7) is green end to end: fork-tests
    (exact-linux pixels a_native_painter_is_offered,
    exact-windows-editor authored_pitch + caret_advance,
    exact-linux pictures inline_svg, exact-windows --lib
    inline_), check-plan/check-bundle exit 0, silent
    install/uninstall, and seeded Geist captures at
    sidebar 94.65/94.58, transcript 85.48/85.40, composer
    93.45/93.57, model-picker 90.45/91.34 light/dark
    similarity (mean-delta 2.90/3.33, 7.13/8.60,
    3.34/3.50, 3.79/4.11). No data/
    logic pin bump: host/engine paint only, the module ABI
    is unchanged (pin stays a6be2ba2be; the host floats on
    koko-windows-host). Still named: redirecting image
    URLs (capped-redirect slice since landed on fork branch
    `feat/image-redirects` `42765d1f0f`, MVP fork-tests
    wired `0765fe6`; merge/proof not claimed here),
    seed/state capture deltas (transcript scroll
    ~one turn, sidebar Alpha expanded, empty model-picker
    popover, unpainted inline-code chip — since resolved by
    slice 19). Device-untested; no parity claim follows.

19. Inline-code chip paint: SLICE LANDED on fork branch
    feat/code-chip-paint (83ca436e8, off bb30a5e2f7; merge to
    koko-windows-host pending coordinator). Root cause was
    host-side, not the contract: outside the macOS reader
    (`exact_mac_markdown`), `markup="markdown"` text flattened
    to plain displayed text with no runs, so inline code lost
    its mono face and chip entirely — the seeded transcript's
    unpainted chip. Pieces now mark inline code (not code
    blocks), the companion carries its UTF-16 spans into the
    displayed text (`markdown_code`, the decorations pattern),
    measure splits it into a mono run at the reader's 0.92
    scale so wrap matches paint, and the Windows label painter
    re-faces the span (Geist Mono via generic stack 6) and
    paints the chip under the glyphs: ink at 10/255 alpha for
    the ground (≈ surface.code on both schemes), 18/255
    hairline border (≈ border.hairline), 4px radius, 3px
    side padding into the surrounding space, height 1.3em
    centred in the line box, one rect per visual line.
    Proven locally: exact-markdown pieces test (inline vs
    block), core-engine measure test (mono run split);
    labels::inline_code_spans_split_the_displayed_text rides
    the MVP fork-tests `labels::` + `--lib inline_` filters
    on windows-latest (no local windows compile: cc deps
    need lib.exe). No data/logic pin bump: host/engine paint
    only, module ABI unchanged (pin stays a6be2ba2be; host
    floats on koko-windows-host). Bold/italic/link runs in
    prose still flatten — only the code chip is carried.
    Device-untested; seeded recapture owed after merge, no
    parity claim follows.
20. Transcript turn pitch: FIXED app-side on koko-v2 branch
    `feat/transcript-pitch` (merge to integration pending
    coordinator; no fork change). Root cause was authored
    spacing, not fork layout or seed content: the seeded turn
    summed to 170px under faithful (Geist/DirectWrite) measure
    — user wrap 44 + userfooter row 28 + prose 54 + footer 44
    — against the reference 135px pitch (bubble tops
    89/224/359/494). The bitmap harness read 158px only
    because its measurer ignores authored line-height
    (user text 18 not 20, prose 36 not 46). The largest term
    was the hover footer: a separate 28px layout row, where
    the reference overlays it in the bubble gap at zero
    layout height (the hovered turn keeps the 135px pitch,
    footer ink overlapping the first prose line). The footer
    now rides on the user row (copy text in `detail_text`,
    clock in `meta`) and paints as an absolute overlay under
    the bubble; spacing redistributes to the reference
    segments (user wrap 2/17, prose pad 4/0, footer pad
    0/10), so a seeded turn sums 51 + 50 + 34 = 135px.
    Local bitmap recapture (fakedaemon full profile, click
    120,462): pitch 158 -> 123px (the 12px line-height the
    bitmap measurer drops), transcript rich-bottom similarity
    85.30% -> 87.45% light and 85.23% -> 87.37% dark,
    mean-delta 9.13 -> 9.04 light. Forced-hover capture
    keeps the pitch and paints the footer over the prose
    gap; prose glyphs still paint over the footer time where
    the first line reaches the right edge (list-row paint
    order, z-index does not cross rows). Geist recapture owed
    after merge to confirm 135px on the shipped measure path;
    no parity claim follows.
