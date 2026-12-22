# Parity recapture plan (M11)

Audit 2026-12-19 against `feat/integration-m5-m11` at `cf81bee`;
re-audited same day at `6030b64` and `a12fd75`, again
2026-12-20 at `ed66d54`, at `cae2958`, and again at
`1972bf9`, at `a34cfb1`, at `370dfdd`, and again at
`a2cf9ff`, at `83cd52c`, at `04eb519`, and again at
`25d4a8e` (rounds 34–39: tests/scripts/docs plus the
Windows fetches/handlers, no-degrade and drag-over fork
slices, sampled design-token values/alpha hierarchy
(`10b93ca`, token values only — no capture, no parity
claim), and Geist fonts staged in the MVP artifact
(`b80e2f3`; a capture host must keep `fonts/` beside the
exes or text falls back to Segoe UI/Consolas), no new
surfaces), again at `6b22278` (round 40:
tests/scripts/docs, no new surfaces, nothing re-captured),
and again at `3421066` (round 41: tests/scripts/docs plus
the single-file `koko.exe` packaging slice, no new
surfaces, nothing re-captured), and again at `452e884`
(rounds 42–43: tests/scripts/docs plus the parity slice
`3fff56f` — sidebar thread-row indent, composer popover
anchors, 1px hairlines, 15px symbol icons with inline svg
chevrons, transcript prose line-height — measured against
reference PNGs and fresh headless display-host captures;
those captures are scratch (`parity-new/`, gitignored by
`417000f`), not manifest captures, so nothing below is
re-captured and no parity claim follows), and again at
`f3aff17` (rounds 44–45: tests/scripts/docs plus dark/light
parity token slices and `button.primary` wired to the
onboarding CTA — token values measured from reference PNGs
only, `surface.under`/`ring.focus` still unused and
documented below; no new surfaces, nothing re-captured,
no parity claim follows), again at `d546315` (round 46:
tests/scripts/docs only, no new surfaces, nothing
re-captured, no parity claim follows), and again at
`877c0d6` (round 47: tests/scripts/docs plus the fork pin
for styled field paint and attachment upload — host paint
changed, so captures owed below must be taken on the new
pin; nothing re-captured, no parity claim follows), and
again at `aeaac4b` (round 48: tests/scripts/docs plus the
parity slice `e05c675` — sidebar duplicate Projects pill
dropped for one quiet Activity toggle, active project row
no longer fills or dots a draft, fork pin moved to
`02147f8d00` for line-clamp; its headless light recapture
similarity numbers are recorded in
`docs/exact-fork-plan.md` slice 13, are scratch/bitmap-
harness measurements, not manifest captures, so nothing
below is re-captured and no parity claim follows; captures
owed must be taken on the `09018564b8` pin), and again at
`d906182` (round 49: tests/scripts/docs plus the form
label clamp fork pin `09018564b8`; nothing re-captured,
no parity claim follows), and again at `19a3ee8`
(round 50: data/crates tests and gate-script zip
CRC/deflate verification only, fork pin unchanged;
nothing re-captured, no parity claim follows), and
again at `1ddccb1` (round 51: headless dark recapture
and first captures of the never-captured dock/settings/
projects/request surfaces, fixing the rail active fill,
missing rail divider + add-space chip, unsized symbol
icons, settings switch/card deltas, and the sidebar
working glyph via indeterminate progress paint on fork
`3576fac7e3`; those captures are
scratch bitmap-harness measurements, not manifest
captures, so nothing below is re-captured and no parity
claim follows; captures owed must be taken on the
current pin), and again at `4e2c896`
(round 52: data/crates tests and gate-script silent-pass
fixes only, fork pin unchanged at `3576fac7e3`; nothing
re-captured, no parity claim follows), and again at
`6bfa1e8` (round 53: data/crates tests and gate-script
silent-pass fixes plus the IME/mid-text fork pin
`a6be2ba2be`, now the data/logic pin; nothing
re-captured, no parity claim follows; captures owed
must be taken on the `a6be2ba2be` pin), and again at
`ffb5e57` (round 54: data/crates tests and docs plus the
dock Notes panel wired to daemon notes (`aac5455`, a new
surface joining the owed list below), the draft-composer
anchor under the checkout bar (`38d52aa`; headless draft
similarity 93.64% light / 93.75% dark, scratch bitmap-
harness measurements, not manifest captures), the schedules
list height cap (`27defc7`), and signed-out account text
dedupe (`ee72036`); nothing re-captured, no parity claim
follows), and again at `86a5797` (round 55: data bogus
shell text/filter args keep chosen state (`cc1c4ab`) and
crates padded/cased wire-word fixes (`03698de`) only, fork
pin unchanged at `a6be2ba2be`; nothing re-captured, no
parity claim follows), and again at `460e498` (rounds
56–57: data/crates tests (`add6f7e`, `1b8fa8f`), gate-script
silent-pass fixes (`3358a8b`), dock Notes loading vs
loaded-empty (`6057109`), and the Windows host now built
with the `directwrite` feature so shipped `koko.exe`
paints DirectWrite Geist labels instead of the bitmap
strike (`059780a`; before that fix the bundled Geist fonts
were never loaded by the shipped exe). That slice also adds
a headless boot-shell capture to the MVP job (bitmap vs
DirectWrite+Geist scored against the light shell/sidebar/
transcript/composer references, no daemon in CI) — scratch
CI evidence, not a manifest capture, and its light MVP run
50619739256 has since measured the DirectWrite deltas
(`docs/exact-fork-plan.md` slice 16); fork pin
unchanged at `a6be2ba2be`, nothing re-captured for the
manifest, no parity claim follows), and again at
`fc2cd5f` (round 57 merged at `4fece3b`, CI run
50625150504 10/10; parity-geist `7aa04a7` adds the dark
boot-shell capture alongside bitmap/DirectWrite and records
the Geist/DirectWrite deltas in slice 16 — scratch boot
shell only, no daemon, not a manifest capture;
windows-installer `4d3db02` merged in `fc2cd5f` adds the
unsigned per-user `koko-setup.exe` to the MVP artifact with
a silent install/uninstall CI test, device-untested by
Grope, signing a Grope decision, not release-ready; fork
pin unchanged at `a6be2ba2be`, nothing re-captured for the
manifest, no parity claim follows), and again at
`1e64d51` (round 58 merged, CI run 50632331548 10/10;
the dark boot-shell capture is now measured — light+dark
MVP run 50627816742, dark connecting mean-delta 1.73
bitmap → 1.48 DirectWrite Geist and empty-dark 3.22 →
2.96, `docs/exact-fork-plan.md` slice 16 — after `582f266`
staged the Geist font assets beside the dark scratch
`app.contract` (run 50624527682 had failed at
lower-font-unreadable); scratch boot shell only, no
daemon, not a manifest capture; fork pin unchanged at
`a6be2ba2be`, nothing re-captured for the manifest, no
parity claim follows), and again at
`ba4b9bf` (round 59 merged, CI run 50636862494 10/10;
data/crates/scripts fixes only — missing-numeric-arg
refusals and the dead cancel-turn button in data,
blank/padded-identity edges in the crates, script
silent-pass holes closed; fork pin unchanged at
`a6be2ba2be`, nothing re-captured for the manifest, no
parity claim follows), and again at
`9a71111` (round 60 merged, CI run 50639192443 10/10;
data/crates/scripts fixes only — whitespace-only ids
refuse fail-closed in data, marker-row/cron-range/
padded-identity edges in the crates, script silent-pass
holes closed; fork pin unchanged at `a6be2ba2be`,
nothing re-captured for the manifest, no parity claim
follows), and again at
`822eaf4` (round 61 merged — data/crates fixes, notes
page loading copy before first load (`e613a6b`), and
DirectWrite label unit tests added to the MVP fork step
(`ee0caa9`); CI run 50645475029 was red only on a stale
test and the fix `822eaf4` is pushed, its CI result not
claimed here; fork pin unchanged at `a6be2ba2be`, nothing
re-captured for the manifest, no parity claim follows),
and again at `8dd1345` (round 62 merged, CI run
50648969819 10/10; authored line-height/letter-spacing
in DirectWrite labels landed on fork `b97758dc9f`, host
branch, data/logic pin unchanged at `a6be2ba2be`;
capture re-score after that slice is still owed; MVP
run 50649782515 was cancelled, not a success, and no
artifact is claimed from it; nothing re-captured for
the manifest, no parity claim follows), and again at
`7b24b25` (round 63 merged; CI run 50657398152 10/10 on
`697a1f2`; quality40 scripts slice still in flight, not
merged; symbol tint, http(s) images, and multi-run
DirectWrite measure landed on fork `d68d5e229b`,
slice 17, host branch, data/logic pin unchanged at
`a6be2ba2be`; the seeded headless bitmap-harness
re-score is merged — sidebar selected 94.68% light /
94.62% dark, transcript rich-bottom 85.30% / 85.23%,
composer draft 93.64% / 93.75% similarity vs the
v0.3.2 references, `docs/exact-fork-plan.md` slice 16 —
but the bitmap painter ignores authored line-height, so
those numbers are a floor, not a parity claim, and
seeded DirectWrite/Geist numbers are still owed;
nothing re-captured for the manifest, device-untested,
not release-ready), and again at
`3a5ba72` (round 64 merged — docs36 `9681955`, tests48
`4690a51` persisted junk identities drop on restore
(data 661 tests), testscore38 `37241a0` padded/blank
ids fold by identity in core (core 558 tests); CI run
50660839583 10/10; quality40 scripts slice still in
flight, not merged; MVP run 50657218469 in progress,
no artifact claimed from it yet; fork pin unchanged at
`a6be2ba2be`; no new surfaces, nothing re-captured for
the manifest, device-untested, not release-ready), and again at
`f29d7bc` (round 65 merged — docs37 `ba69834`, tests49
`f45c879` wire identities fold canonical with junk
dropping (data 673 tests), testscore39 `fc1941d` padded
timestamps and folder spellings fold in core (core 564
tests); CI run 50665783280 10/10; quality40 scripts
slice still in flight, not merged; MVP run 50657218469
succeeded; parity-seeded-geist MVP run 50663825220 in
progress, no artifact or seeded Geist numbers claimed
from it yet; fork pin unchanged at `a6be2ba2be`; no new
surfaces, nothing re-captured for the manifest,
device-untested, not release-ready), and again at
`d2c101a` (round 66 merged — docs38 `f52c208`, tests50
`1bb43ea` stale/padded event folds drop or
canonicalize, testscore40 `d76c4f1` padded
paths/kinds/blank identities fold in crates; CI run
50671390506 10/10; quality40 scripts slice still
dirty/unmerged; parity-seeded-geist MVP run
50663825220 succeeded but its seeded Geist numbers are
documented on that branch only, not yet on integration
and not claimed here; dwrite-baseline-proof MVP run
50671090184 and svg-bound-paint-proof MVP run
50670956376 in progress, no artifact claimed from
either; fork pin unchanged at `a6be2ba2be`; no new
surfaces, nothing re-captured for the manifest,
device-untested, not release-ready; honest estimate
~89%, not 90%), and again at `0fb2172` (round 67
merged — docs39 `6f787fa`, testscore41 `cc218e9`
padded request/subscription identities, tests51
`e924dd8` padded identity picks; CI on prior head
`29ea313` run 50674615071 10/10; parity merge
`0fb2172` landed the seeded Geist capture (`f3136d6`)
and numbers (`c5f6b64`) from MVP run 50663825220 on
integration — sidebar 94.68% / 94.61%, transcript
85.51% / 85.43%, composer draft 93.47% / 93.60%,
model-picker 90.45% / 91.36% light/dark, mean-delta
better than the bitmap floor on every surface, top
deltas still seed/state offsets, not text; no parity
claim follows; quality40 scripts slice still
dirty/in flight; dwrite-baseline-proof `2f7ce11` and
svg-bound-paint-proof `96e8a11` still in flight, MVP
runs 50671090184 / 50670956376 running, not landed,
no artifact claimed from either; fork pin unchanged
at `a6be2ba2be`; device test still zero, unsigned
exe/installer, not release-ready; honest estimate
~89%, not 90%), and again at `210c8c0` (round 68
merged — docs40 `37d8b2a`, tests52 `4da8998` padded
compound ids and blank names act on nothing (data 699
tests), testscore42 `6525b0a` padded turn and ordering
identities fold (core 574 tests); CI run 50676646666
10/10; seeded Geist numbers from MVP run 50663825220
already landed at `0fb2172` — sidebar 94.68% / 94.61%,
transcript 85.51% / 85.43%, composer draft 93.47% /
93.60%, model-picker 90.45% / 91.36% light/dark, no
parity claim; quality40 scripts slice still
dirty/in flight; dwrite-baseline-proof `2f7ce11` and
svg-bound-paint-proof `96e8a11` still in flight, not
landed, no artifact claimed from either; fork pin
unchanged at `a6be2ba2be`; device test still zero,
unsigned exe/installer, not release-ready; honest
estimate ~89%, not 90%), and again at `e651e2a` (round
69 merged — docs41 `6867dd2`, tests53 `f36a21e` nested
wire identities fold canonical (data 709 tests),
testscore43 `57f0526` padded dock paths and
replace-list ids fold (core 579 tests); CI run
50679182885 10/10; fork slice 18 landed — editor
authored fonts `db770b5e98`, inline Svg bound paint
`51c85e30e5`, baseline verdict `0462d21671` (+1px
sidebar ink is row placement, not baseline, no paint
shift), merged fork head `7e8893f2a3`, recorded
`7dbdf76`, MVP fork-tests wired `5dfaffa`, MVP run
50679161379 in progress at audit spawn with no result
claimed; seeded Geist numbers unchanged, no parity
claim; quality40 scripts slice still dirty/in flight;
fork pin unchanged at `a6be2ba2be`; device test still
zero, unsigned exe/installer, not release-ready;
honest estimate ~89%, not 90%), and again at `cc8272c` (round
70 merged — docs42 `2611397`, tests54 `37456c7` surface
folds canonical, junk identities drop, testscore44
`46ba029` padded menu, note, and part identities fold;
CI run 50680981043 10/10; fork slice 18 landed — editor
authored fonts, inline Svg bound paint, baseline verdict
(see `e651e2a` entry above); seeded Geist numbers
unchanged — sidebar 94.68% / 94.61%, transcript 85.51% /
85.43%, composer draft 93.47% / 93.60%, model-picker
90.45% / 91.36% light/dark, no parity claim; quality40
scripts slice still dirty/in flight; fork pin unchanged
at `a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested, not
release-ready; honest estimate ~89%, not 90%), and again at `f39f275` (round
71 merged — docs43 `a63ce61`, tests55 `5a84807` raw
rows and nested fold fields canonical (data 730 tests),
testscore45 `835a3b7` padded outbound link identities
fold; CI run 50683382111 10/10; fork slice 18 landed;
seeded Geist numbers unchanged — sidebar 94.68% / 94.61%,
transcript 85.51% / 85.43%, composer draft 93.47% /
93.60%, model-picker 90.45% / 91.36% light/dark, no
parity claim; quality40 scripts slice still dirty/in
flight; MVP run 50681904107 queued, no result claimed
from it; fork pin unchanged at `a6be2ba2be`; device test
still zero, single-file `koko.exe` and unsigned installer
device-untested, not release-ready; honest estimate
~89%, not 90%), and again at `8069e20` (round
72 merged — docs44 `10afc73`, tests56 `2f36946`
persisted nested state canonical on restore (data 735
tests), testscore46 `e041e79` padded notifications route
and fold their ids; CI run 50686475245 10/10; fork
slice 18 landed; seeded Geist numbers unchanged —
sidebar 94.68% / 94.61%, transcript 85.51% / 85.43%,
composer draft 93.47% / 93.60%, model-picker 90.45% /
91.36% light/dark, no parity claim; quality40 scripts
slice still dirty/in flight; MVP run 50685023175 in
progress on `feat/editor-svg-integration-proof`, no
result claimed from it; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested, not
release-ready; honest estimate ~89%, not 90%), and again at `3642192` (round
73 merged — docs45 `c1d2660`, tests57 `b26580c` list
and detail folds canonicalize nested ids (data 741
tests), testscore47 `144dd13` fold session ids, clamp
seqs, sign rounded cost; CI run 50689386097 10/10; fork
slice 18 landed; seeded Geist numbers unchanged —
sidebar 94.68% / 94.61%, transcript 85.51% / 85.43%,
composer draft 93.47% / 93.60%, model-picker 90.45% /
91.36% light/dark, no parity claim; quality40 scripts
slice still dirty/in flight; MVP run 50689079130 in
progress on integration `8069e20`, no result claimed
from it; fork pin unchanged at `a6be2ba2be`; device test
still zero, single-file `koko.exe` and unsigned installer
device-untested, not release-ready; honest estimate
~89%, not 90%), and again at `80cd83c` (round
74 merged — docs46 `0da2af4`, tests58 `286d8a4` raw
nested payloads and detail folds canonical (data 751
tests), testscore48 `7bfdcd4` blank target kind, head
rewind, call deadline; CI run 50693290590 10/10; fork
slice 18 landed; seeded Geist numbers unchanged —
sidebar 94.68% / 94.61%, transcript 85.51% / 85.43%,
composer draft 93.47% / 93.60%, model-picker 90.45% /
91.36% light/dark, no parity claim; quality40 scripts
slice still dirty/in flight; MVP run 50689079130 on
integration `8069e20` settled failed (Windows Exact
preview job), no artifact claimed from it; MVP run
50692839168 in progress on integration `3642192`, no
result claimed from it; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested, not
release-ready; honest estimate ~89%, not 90%), and again at `58a0d5e` (round
75 merged — docs47 `285c19d`, tests59 `015b455` dock,
PR, diff, and org folds canonical, testscore49
`e24b230` server frames, home fallback, blocked pulls;
CI run 50695832081 10/10; fork slice 18 landed;
seeded Geist numbers unchanged — sidebar 94.68% /
94.61%, transcript 85.51% / 85.43%, composer draft
93.47% / 93.60%, model-picker 90.45% / 91.36%
light/dark, no parity claim; quality40 scripts slice
still dirty/in flight; MVP run 50692839168 on
integration `3642192` settled failed (Windows Exact
preview job), no artifact claimed from it; MVP run
50696426391 in progress on integration `58a0d5e`, no
result claimed from it; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested, not
release-ready; honest estimate ~89%, not 90%), and again at `68a1c0a` (round
76 merged — docs48 `46e93e0`, tests60 `d41008b` failed
fetches retry, image cache byte-capped, testscore50
`2ef337a` instant stamp sorts, search paging edges;
CI run 50698823372 10/10; fork slice 18 landed;
seeded Geist numbers unchanged — sidebar 94.68% /
94.61%, transcript 85.51% / 85.43%, composer draft
93.47% / 93.60%, model-picker 90.45% / 91.36%
light/dark, no parity claim; quality40 scripts slice
still dirty/in flight; MVP run 50692839168 on
integration `3642192` settled failed (Windows Exact
preview job), no artifact claimed from it; MVP run
50696426391 in progress on integration `58a0d5e`, no
result claimed from it; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested, not
release-ready; honest estimate ~89%, not 90%), and again at `cb0c385` (round
77 merged — docs49 `6d203eb`, tests61,
testscore51; last verified green CI run
50698823372 10/10 on `68a1c0a`; CI run
50702308715 failed the Rust job on `5192ab8`
(blank-name stale machine dropped), fixed by
`cb0c385`, new CI pending at this audit;
seeded Geist numbers unchanged — sidebar 94.68% /
94.61%, transcript 85.51% / 85.43%, composer draft
93.47% / 93.60%, model-picker 90.45% / 91.36%
light/dark, no parity claim; quality40 scripts slice
still dirty/in flight; MVP run 50701718111 in
progress on integration `68a1c0a`, no result
claimed from it; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested, not
release-ready; honest estimate ~89%, not 90%), and again at `3651936` (round
78 merged — docs50, testscore52 `3e5b263`,
tests62 `62a5993` (data 769 tests, core 590 /
client 121); CI run 50705517154 success 10/10;
MVP run 50701718111 succeeded — first success
after failures 50689079130, 50692839168, and
50696426391 (integration `68a1c0a`, fork head
`bb30a5e2f7`); latest seeded Geist numbers —
sidebar 94.65% / 94.58%, transcript 85.48% /
85.40%, composer 93.45% / 93.57%, model-picker
90.45% / 91.34% light/dark, no parity claim;
quality40 scripts slice still dirty/in flight;
fork pin unchanged at `a6be2ba2be`; device test
still zero, single-file `koko.exe` and unsigned
installer device-untested, not release-ready;
honest estimate ~89%, not 90%), and again at `d80727f` (round
79 merged — docs51 `f06418c`, testscore53
`f49ddf2`, tests63 `89d879f` (data 774 tests, core
595 / client 121); CI run 50708701535 success
10/10; latest seeded Geist numbers unchanged from
MVP run 50701718111 — sidebar 94.65% / 94.58%,
transcript 85.48% / 85.40%, composer 93.45% /
93.57%, model-picker 90.45% / 91.34% light/dark,
no parity claim; quality40 scripts slice still
dirty/in flight; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested,
not release-ready; honest estimate ~89%, not 90%), and again at `6ab0ab7` (round
80 merged — docs52 `74ffbc0`, testscore54
`ff25558`, tests64 `c97a5a6` (data 778 tests, core
595 / client 121); CI run 50714249238 success
10/10; latest seeded Geist numbers unchanged from
MVP run 50701718111 — sidebar 94.65% / 94.58%,
transcript 85.48% / 85.40%, composer 93.45% /
93.57%, model-picker 90.45% / 91.34% light/dark,
no parity claim; quality40 scripts slice still
dirty/in flight; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested,
not release-ready; honest estimate ~89%, not 90%), and again at `b814ba2` (round
81 merged at `12660eb` — docs53 `4c00461`, testscore55
`58a4e6a`, tests65 `947815d`, plus parity seed alignment
`c523b79`/`d61f2e7`/`7017d6e` merged `4bad53a` (per-scene
fakedaemon profiles, seeded catalog; local bitmap A/B
only, seeded Geist re-measure owed on next MVP windows
run); inline-code chip fork slice 19 recorded `5c1eb88`
merged `104b409` (fork branch `feat/code-chip-paint`
`83ca436e8`; merge to `koko-windows-host` and seeded
recapture pending) and image-redirect fork tests wired
`0765fe6` merged `b814ba2` (fork `feat/image-redirects`
`42765d1f0f`; windows-latest proof not yet claimed);
last verified green CI run 50718143738 success 10/10 on
`12660eb`, CI/MVP for `b814ba2` in progress at audit,
results not claimed; latest seeded Geist numbers
unchanged from MVP run 50701718111 — sidebar 94.65% /
94.58%, transcript 85.48% / 85.40%, composer 93.45% /
93.57%, model-picker 90.45% / 91.34% light/dark, no
parity claim; quality40 scripts slice still dirty/in
flight; fork pin unchanged at `a6be2ba2be`; device test
still zero, single-file `koko.exe` and unsigned installer
device-untested, not release-ready; honest estimate
~89%, not 90%), and again at `87f295a` (round 82
merged — docs54 `57bf6bf`, testscore56 `dc8d317`
(padded resaved wire words), tests66 `b8669ad`
(stale settings/picker generation drops; data 790
tests); CI run 50721096035 success 10/10;
inline-code chip + image-redirect fork slices
recorded pending recapture/device proof; MVP run
50718213876 was queued, no result claimed; latest
seeded Geist numbers unchanged from MVP run
50701718111 — sidebar 94.65% / 94.58%, transcript
85.48% / 85.40% (~85.5%, largest parity gap),
composer 93.45% / 93.57%, model-picker 90.45% /
91.34% light/dark, no parity claim; quality40
scripts slice still dirty/in flight; fork pin
unchanged at `a6be2ba2be`; device test still zero,
single-file `koko.exe` and unsigned installer
device-untested, not release-ready; honest estimate
~89-90%, not verified 90++), and again at `3ecc200`
(round 83 merged — docs55 `e1ed9d5`, testscore57
`df8b644` (padded tagged/remaining wire words;
protocol 171 tests), tests67 `8d3dd47` (stale
login/secret/scan answers drop; data 794 tests);
CI run 50723892526 success 10/10; inline-code chip
+ image-redirect fork slices recorded pending
recapture/device proof; MVP run 50718213876 still
in progress at audit, no result claimed; latest
seeded Geist numbers unchanged from MVP run
50701718111 — sidebar 94.65% / 94.58%, transcript
85.48% / 85.40% (~85.5%, largest parity gap),
composer 93.45% / 93.57%, model-picker 90.45% /
91.34% light/dark, no parity claim; quality40
scripts slice still dirty/in flight, main-chat
parity worker in flight; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested,
not release-ready; honest estimate ~89-90%, not
verified 90++), and again at `935ca56`
(round 84 merged — docs56 `568c081`, testscore58
`e6ffaf9` (seed dedupe, skill/task ties, padded
file tokens), tests68 `c5481c2` (stale m8 detail
answers drop); CI run 50726855663 success 10/10;
inline-code chip + image-redirect fork slices
recorded pending recapture/device proof; MVP run
50724873513 in progress at audit, no result
claimed; latest seeded Geist numbers unchanged
from MVP run 50701718111 — sidebar 94.65% /
94.58%, transcript 85.48% / 85.40% (~85.5%,
largest parity gap), composer 93.45% / 93.57%,
model-picker 90.45% / 91.34% light/dark, no parity
claim; quality40 scripts slice still dirty/in
flight; fork pin unchanged at `a6be2ba2be`; device
test still zero, single-file `koko.exe` and
unsigned installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at `2e40413`
(round 85 merged — docs57 `25a1b7e`, testscore59
`2271ea6` (sigma fold, table escapes, ghost
terminal toast), tests69 `e0d5753` (stale
list/status answers drop); CI run 50730295908
success 10/10; inline-code chip + image-redirect
fork slices recorded pending recapture/device
proof; MVP run 50724873513 in progress at audit,
no result claimed; latest seeded Geist numbers
unchanged from MVP run 50701718111 — sidebar
94.65% / 94.58%, transcript 85.48% / 85.40%
(~85.5%, largest parity gap), composer 93.45% /
93.57%, model-picker 90.45% / 91.34% light/dark,
no parity claim; quality40 scripts slice still
dirty/in flight; fork pin unchanged at
`a6be2ba2be`; device test still zero, single-file
`koko.exe` and unsigned installer device-untested,
not release-ready; honest estimate ~89-90%, not
verified 90++), and again at `b26eb5c`
(round 86 merged — docs58 `7b938ca`, testscore60
`342114e` (foreign events, split utf8, privacy
value leaks), tests70 `0d8c11e` (stale
projects.add picker answers drop); CI run
50737126645 success 10/10; MVP run 50724873513
success; popover/transcript-pitch main-chat
slices then in flight (landed round 87, below),
no recapture claimed from them; latest seeded Geist numbers unchanged
from MVP run 50701718111 — sidebar 94.65% /
94.58%, transcript 85.48% / 85.40% (~85.5%,
largest parity gap), composer 93.45% / 93.57%,
model-picker 90.45% / 91.34% light/dark, no parity
claim; quality40 scripts slice still in flight;
fork pin unchanged at `a6be2ba2be`; device test
still zero, single-file `koko.exe` and unsigned
installer device-untested, not release-ready;
honest estimate ~89-90%, not verified 90++), and
again at `e5f721f` (round 87 merged — docs59
`8718103`, tests71 `202bc64` stale dialog mutation
answers drop, data 807->815 tests; testscore61
`7c6c1e8` auth/url/jwt privacy leaks, core 605->612
tests; main-chat transcript-pitch `98155e4` +
popover-fit `a07ba12` merged at `d684a15`, no
recapture claimed from them; CI run 50740429525
success 10/10; MVP run 50740258258 in progress at
audit on `d684a15`, no result claimed, prior MVP
50724873513 success; latest seeded Geist numbers
unchanged from MVP run 50701718111 — sidebar
94.65% / 94.58%, transcript 85.48% / 85.40%
(~85.5%, largest parity gap), composer 93.45% /
93.57%, model-picker 90.45% / 91.34% light/dark,
no parity claim; quality40 scripts slice still
dirty/in flight; device test still zero,
single-file `koko.exe` and unsigned installer
device-untested, not release-ready; honest
estimate ~89-90%, not verified 90++), and
again at `78ea8c2` (round 88 merged — docs60
`95e5fc2`, tests72 `9e65f50` stale slot answers
drop on remaining surfaces, +5 data tests;
testscore62 `f280c64` json/cookie/auth privacy
leaks, quoted-key secret catch, +2 core tests;
CI run 50742905652 success 10/10; MVP run
50740258258 in progress at audit start, no result
claimed, prior MVP 50724873513 success; latest
seeded Geist numbers unchanged from MVP run
50701718111 — sidebar 94.65% / 94.58%, transcript
85.48% / 85.40% (~85.5%, largest parity gap),
composer 93.45% / 93.57%, model-picker 90.45% /
91.34% light/dark, no parity claim, nothing
re-captured; quality40 scripts slice still
dirty/in flight; `settings.machines.info` dead
call noted, not fixed in this docs round; device
test still zero, single-file `koko.exe` and
unsigned installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at `e4cd8d1` (round 89
merged — docs61 `75ea4b3`, tests73 `e3aace6` PR
detail scoped by project and dead `machines.info`
call dropped, superseding the round-88
noted-not-fixed claim, data 826 tests; testscore63
`582ca42` json/xml/block privacy leaks, scheme and
session shapes, core 616 tests; CI run 50746263147
success 10/10; MVP run 50740258258 in progress at
audit start, no result claimed, prior MVP
50724873513 success; latest seeded Geist numbers
unchanged from MVP run 50701718111 — sidebar
94.65% / 94.58%, transcript 85.48% / 85.40%
(~85.5%, largest parity gap), composer 93.45% /
93.57%, model-picker 90.45% / 91.34% light/dark,
no parity claim, nothing re-captured; quality40
scripts slice still in flight, not merged; device
test still zero, single-file `koko.exe` and
unsigned installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at `4a90978` (round 90
merged — docs62 `9947056`, tests74 `16936d5` dead
archive/merge/exit/revert answers fold, data 831
tests; testscore64 `bf17019` walrus/annotation/
object/xml privacy leaks and cli auth, core 619
tests; CI run 50750083976 success 10/10; MVP run
50748380465 in progress at audit start, no result
claimed; latest seeded Geist numbers unchanged —
sidebar 94.65% / 94.58%, transcript 85.48% /
85.40% (~85.5%, largest parity gap), composer
93.45% / 93.57%, model-picker 90.45% / 91.34%
light/dark, no parity claim, nothing re-captured;
quality40 scripts slice still dirty/in flight, not
merged; device test still zero, single-file
`koko.exe` and unsigned installer device-untested,
not release-ready; honest estimate ~89-90%, not
verified 90++), and again at `0d94ce7` (round 91
merged — docs63 `711fa8e`, tests75 `66df0fc`
archive/undo per-thread generation slots,
`projects.update` failure resync, onboarding sign-in
tagged + toast, `terminals.create`/`input`/
`subscribe` silent failures noted with error surface
still owed, data 835 tests; testscore65 `124acf5`
cli/netrc/webhook/presigned privacy leaks, core 623
tests; CI run 50753219214 success 10/10; MVP run
50748380465 success on `e4cd8d1`, superseding the
round-90 in-progress claim; latest seeded Geist
numbers unchanged — sidebar 94.65% / 94.58%,
transcript 85.48% / 85.40% (~85.5%, largest parity
gap), composer 93.45% / 93.57%, model-picker
90.45% / 91.34% light/dark, no parity claim, nothing
re-captured; device test still zero, single-file
`koko.exe` and unsigned installer device-untested,
not release-ready; honest estimate ~89-90%, not
verified 90++), and again at `d73ced7` (round 92
merged — docs64 `f433459`, tests76 `d46bd8e`
terminals failure surfacing landed:
`terminals.create`/`input`/`subscribe` failures now
toast, input line restored/named unsent, subscribe
marks its buffer, superseding the round-91 error-
surface-owed note; testscore66 `e1c5c19`
signature/session-id/form/name-value privacy leaks;
CI run 50757086124 success 10/10; latest seeded
Geist numbers unchanged — sidebar 94.65% / 94.58%,
transcript 85.48% / 85.40% (~85.5%, largest parity
gap), composer 93.45% / 93.57%, model-picker
90.45% / 91.34% light/dark, no parity claim, nothing
re-captured; device test still zero, single-file
`koko.exe` and unsigned installer device-untested,
not release-ready; honest estimate ~89-90%, not
verified 90++), and again at `22234bc` (round 93
merged — docs65 `fd1e0d6`, tests77 `27ed320`
terminals subscribe-on-list landed: terminals found
by `terminals.list` subscribe once, already-subscribed
never re-asked, refused/disconnect/close clear +
stale so the next list retries, stopped settles,
exited never resurrected; testscore67 `0644ab2`
provider/payment/labelled-code privacy leaks;
popover-host-placement `cc17b06`/`ebdf6fa` model
picker restored to 404px border-box and workspace-
card clip dropped so popovers paint unclipped, 322px
cap superseded; idle-flake fix `22234bc`; CI run
50764847410 failed only the measure-idle D-state
flake, fix pushed, re-verify pending, last green CI
run 50757086124 success 10/10 at `d73ced7`; MVP run
50765089914 in progress at audit start, no result
claimed; latest seeded Geist numbers unchanged —
sidebar 94.65% / 94.58%, transcript 85.48% / 85.40%
(~85.5%, largest parity gap), composer 93.45% /
93.57%, model-picker 90.45% / 91.34% light/dark, no
parity claim, nothing re-captured; device test still
zero, single-file `koko.exe` and unsigned installer
device-untested, not release-ready; honest estimate
~89-90%, not verified 90++), and again at `77cf887`
(round 94 merged — docs66 `c759e6f`, tests78 `0202725`
malformed shell answers settle like failures, data 851
tests; testscore68 `b33e5ae` hash/JWE/provider/path-token
privacy leaks, core 629; CI run 50772530653 success
10/10, measure-idle flake fix re-verified green;
latest seeded Geist numbers unchanged, transcript
~85.5% largest gap, nothing re-captured; device test
still zero, unsigned exe/installer device-untested,
not release-ready; honest estimate ~89-90%, not
verified 90++; quality40 still unmerged/dirty), and
again at `b58b8d2` (round 95 merged at `ac3d219` —
docs67 `bf4070d`, tests79 `147412a` malformed
settings answers settle like failures, data 857
tests; testscore69 `88c18dd` structured credential
format privacy leaks, core 630; quality41 `437a2e0`
fakedaemon/text-chunk silent passes closed,
test-scripts 1179, superseding the quality40
unmerged/dirty note; CI run 50778325009 failed the
Rust job on clippy `too_many_lines`, fixed at
`b58b8d2`, rerun pending, not claimed green, last
green CI run 50772530653 success 10/10 at `77cf887`;
latest seeded Geist numbers unchanged, transcript
~85.5% largest gap, nothing re-captured; device test
still zero, unsigned exe/installer device-untested,
not release-ready; honest estimate ~89-90%, not
verified 90++), and again at `8760d09` (round 96
merged — docs68 `106ab6b`, tests80 `624d6e2`
invalidate cleared searches/settle malformed
verdicts, data 862 tests; testscore70 `56e0b89`
network-device space-separated privacy leaks,
core 635; quality42 `a71250d` font-face
structure/set silent passes closed, test-scripts
1202; CI run 50786137011 success 10/10 at
`8760d09`, superseding the rerun-pending/
not-claimed-green note; latest seeded Geist
numbers unchanged (sidebar ~94.6, transcript
~85.5, composer ~93.5, model picker ~90.5-91.3),
transcript ~85.5% largest gap, nothing
re-captured; device test still zero, unsigned
exe/installer device-untested, not release-ready;
honest estimate ~89-90%, not
verified 90++), and again at `bf01c88` (round 97
merged — docs69 `2b76043`, tests81 `7d38b1c`
settle malformed onboarding answers like
failures, data 868 tests; testscore71 `bda3d14`
Huawei/H3C and WEP space-separated privacy
leaks, core 637; quality43 `0df3399` logic-dll
export silent passes closed, test-scripts 1224;
CI run 50792566759 success 10/10 at `bf01c88`;
latest seeded Geist numbers unchanged (sidebar
~94.6, transcript ~85.5, composer ~93.5, model
picker ~90.5-91.3), transcript ~85.5% largest
gap, nothing re-captured; device test still zero,
unsigned exe/installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at `81b98fa` (round 98
merged — docs70 `f261e72`, tests82 `ce0c2ea`
settle malformed visual, schedule, catalog
answers, data 875 tests; testscore72 `f8a997b`
mask command-led and nmcli credential forms,
core 638; quality44 `e5334af` ELF/Mach-O/
installer identity silent passes closed,
test-scripts 1271; CI run 50801989420 success
10/10 at `81b98fa`; latest seeded Geist numbers
unchanged (sidebar ~94.6, transcript ~85.5,
composer ~93.5, model picker ~90.5-91.3),
transcript ~85.5% largest gap, nothing
re-captured; device test still zero, unsigned
exe/installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at `1513bbd` (round 99
merged — docs71 `cc5e42d`, tests83 `2568810`
settle answers naming the wrong slot, data
885 tests; testscore73 `70d094f` mask split
and concatenated secret values, core 640;
quality45 `7a8042d` collect-artifacts identity
gates, test-scripts 1299; mdcomplete merged
`e43096a` markdown link fork tests on Windows;
CI run 50808588508 success 10/10 at `1513bbd`;
latest seeded Geist numbers unchanged (sidebar
~94.6, transcript ~85.5, composer ~93.5, model
picker ~90.5-91.3), transcript ~85.5% largest
gap, nothing re-captured; device test still zero,
unsigned exe/installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at `7b5af4e` (round 100
merged — docs72 `f55e8a2`, tests84 `2dafa78`
settle unreadable info, activity, reclaim
answers, data 892 tests; testscore74 `239e671`
mask builder, stdin, wifi, encoded secret
forms, core 644; quality46 `bce997d` font face
identity silent passes closed, test-scripts
1315; CI run 50819233440 success 10/10 at
`7b5af4e`; latest seeded Geist numbers unchanged
(sidebar ~94.6, transcript ~85.5, composer
~93.5, model picker ~90.5-91.3), transcript
~85.5% largest gap, nothing re-captured; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-90%, not verified 90++), and again at
`9a114dd` (round 101 merged — docs73 `475ddb6`,
tests85 `eaa1f74` account.usage failures settle,
dead accounts.offers slot deleted, data 897 tests;
testscore75 `8495632` mask setter, labelled-id,
obfuscated secret forms, core 649; quality47
`93c1ab6` verdict/grouped-count silent passes
closed, test-scripts +17 checks; CI run
50826809351 success 10/10 at `9a114dd`; latest
seeded Geist numbers unchanged (sidebar ~94.6,
transcript ~85.5, composer ~93.5, model picker
~90.5-91.3), transcript ~85.5% largest gap, nothing
re-captured; device test still zero, unsigned
exe/installer device-untested, not release-ready;
honest estimate ~89-90%, not verified 90++), and again at
`40a206a` (round 102 merged — docs74 `6107ad5`,
tests86 `8aa2ac8` settle wrong-slot map, split
shared problem lines, data 902 tests;
testscore76 `17fb5fb` mask operator, call,
command, labelled secret forms, core 654;
quality48 `aa7b60b` installer version defaults
gated in check-version; CI run 50833734044
(9/10 pass, macOS job failed with no runner/steps
after 15m queue, rerun requested) at `40a206a`;
latest seeded Geist numbers unchanged (sidebar
~94.6, transcript ~85.5, composer ~93.5, model
picker ~90.5-91.3), transcript ~85.5% largest
gap, nothing re-captured; device test still zero,
unsigned exe/installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at `aa73c17` (round 103
merged — docs75 `eb1385a`, tests87 `7866b5f`
uploads settle by copy path, data 902->907 on its
branch; testscore77 `e133fff` mask define,
char-array, passphrase, hash secret forms, core
659; quality49 `d6a7d1c` perf fixture line gated,
test-scripts 1356; transcript-delta `ce2e290`
landed just before — `373199a` spacer, bubble
pitch, icon size/colour, `be9c696` composer chip
provider fallback — with no re-capture after it;
CI run 50843183185 success all 10 jobs at
`aa73c17`; latest seeded Geist numbers are the
pre-delta ones (sidebar ~94.6, transcript ~85.5,
composer ~93.5, model picker ~90.5-91.3),
transcript ~85.5% largest gap; device test still
zero, unsigned exe/installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at `8e1ba72` (round 104
merged — docs76 `ed2cc46`, tests88 `c9d2406`
editor saves settle only on their own answer,
data 914; testscore78 `1762a63` mask plist,
tuple, digest, pgpass secret forms, core 661;
quality50 `ef1177c` escaped YAML keys decoded in
perf coverage, test-scripts 1362; transcript
parity still not re-captured after transcript-
delta `373199a`; CI run 50850054291 success all
10 jobs at `8e1ba72`; latest seeded Geist numbers
are still the pre-delta ones (sidebar ~94.6,
transcript ~85.5, composer ~93.5, model picker
~90.5-91.3), transcript ~85.5% largest gap;
device test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-90%, not verified 90++), and again at
`0bf9c23` (round 105 merged — docs77 `99e7fd8`,
tests89 `10f6ef3` tidy and members mutations settle
on their own answer, data 922; testscore79
`e745c91` mask sentinel, pulumi, ssm, cracker
secret forms, core 663; quality51 `9e892f2`
separator/summary/comment silent passes closed,
test-scripts 1414; mvp-verify-sigpipe `28e4ebd`
stop SIGPIPE failing real MVP bundles; transcript
parity still not re-captured after transcript-
delta `373199a`; CI run 50860321930 success all
10 jobs at `0bf9c23`; MVP build 50858931699 was
in progress, prior MVP 50850832381 failed; latest
seeded Geist numbers are still the pre-delta ones
(sidebar ~94.6, transcript ~85.5, composer ~93.5,
model picker ~90.5-91.3), transcript ~85.5%
largest gap; device test still zero, unsigned
exe/installer device-untested, not release-ready;
honest estimate ~89-90%, not verified 90++), and again at
`0a90028` (round 106 merged — docs78 `a5f9c8a`,
tests90 `78fbb98` in-flight mutation guards and
M8CallDone error-generation settle, data 929;
testscore80 `4b5d0e1` mask admin command, snmpd,
torrc secret forms, core 665; quality52 still in
flight, not landed; picker-parity still unmerged;
transcript parity still not re-captured after
transcript-delta `373199a`; CI run 50860321930
success all 10 jobs at `0bf9c23`; MVP build
50858931699 success at `53d32d0`; latest seeded
Geist numbers are still the pre-delta ones
(sidebar ~94.6, transcript ~85.5, composer ~93.5,
model picker ~90.5-91.3), transcript ~85.5%
largest gap; device test still zero, unsigned
exe/installer device-untested, not release-ready;
honest estimate ~89-90%, not verified 90++), and again at
`c212da2` (round 107 merged at `a0fdff3` —
docs79 `4909fc9`, tests91 `70b88eb` row/dock/
retry double-press guards, data 935;
testscore81 `279f2da` mask storage/mail admin
and provider token forms, core 667;
picker-parity merged at `c212da2` — `d56d58e`
model picker matched to reference panel +
`fa3c253` seed stored composer defaults for
captures; quality52 not landed; transcript
parity still not re-captured after transcript-
delta `373199a`; CI run 50880583602 pending at
`a0fdff3`, result not claimed; MVP build
50858931699 success at `53d32d0`; latest seeded
Geist numbers are still the pre-delta ones
(sidebar ~94.6, transcript ~85.5, composer ~93.5,
model picker 91.22 light / 91.64 dark
pre-picker-parity), transcript ~85.5% largest
gap, picker re-capture owed after `d56d58e`;
device test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-90%, not verified 90++), and again at
`e38ac02` (round 108 merged — docs80 `39e7198`,
tests92 `c128fb1` edits during editor saves kept,
data 943; testscore82 `4e266b2` mask stdin-piped
echo secrets in more forms; picker-parity merged
before that at `c212da2`; quality52 not landed;
transcript parity still not re-captured after
transcript-delta `373199a`; CI run 50887780394
in progress at `e38ac02`, result not claimed;
CI run 50880897834 success all 10 jobs at
`c212da2`; MVP build 50858931699 success at
`53d32d0`; latest seeded Geist numbers are still
the pre-delta ones (sidebar ~94.6, transcript
~85.5, composer ~93.5, model picker 91.22 light /
91.64 dark pre-picker-parity), transcript ~85.5%
largest gap, picker re-capture owed after
`d56d58e`; device test still zero, unsigned
exe/installer device-untested, not release-ready;
honest estimate ~89-90%, not verified 90++), and again at
`5a2bb2f` (round 109 merged — docs81 `c4b26ae`,
tests93 `79627a7` composer sends killed by a
socket drop settle, data 943->949; testscore83
`e8f219d` mask more stdin-fed and
password-command secrets, core 674; quality52
`30dc67f` verdict/roman/spliced-line silent
passes closed, test-scripts 1451/1451;
picker-parity `d56d58e`/`fa3c253` merged earlier
at `c212da2`, picker re-capture owed; transcript
parity still not re-captured after transcript-
delta `373199a`; CI run 50895748941 in progress
at `5a2bb2f` at audit time, 8/10 pass, Release
scripts + macos pending, result not claimed;
prior round 108 CI run 50887780394 success all
10 jobs at `e38ac02`; MVP build 50858931699
success at `53d32d0`; latest seeded Geist
numbers are still the pre-delta ones (sidebar
~94.6, transcript ~85.5, composer ~93.5, model
picker 91.22 light / 91.64 dark
pre-picker-parity), transcript ~85.5% largest
gap, picker re-capture owed after `d56d58e`;
device test still zero, unsigned
exe/installer device-untested, not release-ready;
honest estimate ~89-90%, not verified 90++), and again at
`dbf142f` (round 110 merged at `b2f3312` — docs82
`636d81c`, tests94 `e8f11b8` tray edits and
composer load race settle, data 949->958;
testscore84 `059fd63` mask opaque URL usernames
and passcommand env echoes; quality53 `c7f5853`
quoted-text silent passes closed, test-scripts
1477/1477; transcript-parity2 merged at
`dbf142f` — `0ec03d9` column offset, prose
baseline, footer ink, rail + `242b0e9` seed
previous turn the reference frames; transcript
recapture still owed after it, picker recapture
still owed after picker-parity `d56d58e`;
CI run 50904597736 in progress at `dbf142f` at
audit time, result not claimed; prior CI run
50902392374 success all 10 jobs at `b2f3312`;
MVP build 50858931699 success at `53d32d0`;
latest seeded Geist numbers are still the
pre-parity2 ones (sidebar ~94.6, transcript
90.21/90.11 light/dark, composer ~93.5, model
picker 91.22 light / 91.64 dark
pre-picker-parity); device test still zero,
unsigned exe/installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at
`584dd7f` (round 111 merged at `584dd7f` — docs83
`cb2714e`, tests95 `4b36558` shell load, cleared
drafts, and queue acks settle, data 958->971;
testscore85 `bff01b6` mask secret-command and
substitution echo literals; quality54 `950623b`
quoted-marker silent passes closed, test-scripts
1492/1492; transcript-parity2 merged earlier at
`dbf142f` — `0ec03d9` column offset, prose
baseline, footer ink, rail + `242b0e9` seed
previous turn the reference frames; transcript
recapture still owed after it, picker recapture
still owed after picker-parity `d56d58e`;
CI run 50911012471 in progress at `584dd7f` at
audit time, result not claimed; prior CI run
50904597736 success all 10 jobs at `dbf142f`;
MVP build 50858931699 success at `53d32d0`;
latest seeded Geist numbers are still the
pre-parity2 ones (sidebar ~94.6, transcript
90.21/90.11 light/dark, composer ~93.5, model
picker 91.22 light / 91.64 dark
pre-picker-parity); device test still zero,
unsigned exe/installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at
`c1738aa` (round 112 merged at `d4d00a2`, then
transcript slice merged at HEAD `c1738aa` —
docs84 `2afbbfb`, tests96 `5faf480` settings-ui
load race, queue ghost, and failed steer settle,
data 971->978; testscore86 `aceeec4` mask
interpreter producer literals in secret
commands, core 683; quality55 `4fe0373`
grouped-count and PNG-meta silent passes closed,
test-scripts 1515/1515; transcript `7732338`
prose baseline pad on a wrapper column merged
via `950c210`; seeded recapture MVP 50900361869
measured transcript 90.81/90.73 light/dark, up
from 90.21/90.11 pre-parity2, recapture still
owed after `7732338`, picker recapture still
owed after picker-parity `d56d58e`; CI run
50921487537 in progress at `c1738aa` at audit
time, result not claimed; prior CI run
50914762564 success all 10 jobs at `950c210`
and CI run 50911012471 success all 10 jobs at
`584dd7f`; MVP build 50914784907 in progress at
`950c210` at audit time, result not claimed;
prior MVP build 50858931699 success at
`53d32d0`; latest seeded Geist numbers: sidebar
~94.6, transcript 90.81/90.73 light/dark (MVP
50900361869, pre-`7732338`), composer ~93.5,
model picker 91.22 light / 91.64 dark
pre-picker-parity; device test still zero,
unsigned exe/installer device-untested, not
release-ready; honest estimate ~89-90%, not
verified 90++), and again at
`86e75d2` (round 113 merged at HEAD `86e75d2` —
docs85 `b0df662`, tests97 `9268000` queue ops
delivered while thread away settle, data 978->982;
testscore87 `dbe21fb` mask chr, heredoc, sed, and
quote-concat producers in secret commands;
quality56 `04f7c8d` unrenderable-font and
colour-meta silent passes closed, test-scripts
1515->1566; transcript `8adacde` prose wrapper
pad 7->3, seeded recapture MVP 50914784907 at
pad 7 measured transcript light 90.81->90.64,
glyphs 4px low, seeded transcript recapture still
owed after `8adacde`, picker recapture still owed
after picker-parity `d56d58e`; CI run 50931180843
in progress at `86e75d2` at audit time, result
not claimed; prior CI run 50921487537 success all
10 jobs at `c1738aa`; MVP build 50925660299
success at `8adacde`, seeded recapture measurement
after pad 3 not yet claimed; prior MVP build
50914784907 success at `950c210`; latest seeded
Geist numbers: sidebar ~94.6, transcript
90.81/90.73 light/dark (MVP 50900361869,
pre-`7732338`; pad-7 light 90.64 in MVP
50914784907), composer ~93.5, model picker 91.22
light / 91.64 dark pre-picker-parity; device test
still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-90%, not verified 90++), and again at
`702101e` (round 114 merged at HEAD `702101e` onto
concurrent transcript `241620e` prose wrapper
margin keeps 135px pitch, CI run 50931827551
success at `241620e`; docs86 `10544c2`; tests98
`578e9ba` queue settles scoped to their own
thread, data 982->985; testscore88 `52302a6` mask
transliteration, multi-heredoc, and expansion
producers in secret commands, core 687->691;
quality57 `b827d93` outline-less font and
profile-meta silent passes closed, test-scripts
1566->1606; seeded transcript recapture still
owed after `241620e`, picker recapture still owed
after picker-parity `d56d58e`; CI on `702101e`
pending at audit time, result not claimed; prior
CI run 50931180843 success all 10 jobs at
`86e75d2`; MVP build 50931866960 in progress at
audit time, result not claimed; prior MVP build
50925660299 success at `8adacde`, seeded
recapture measurement after pad 3 / margin not
yet claimed; latest seeded Geist numbers: sidebar
~94.6, transcript 90.81/90.73 light/dark (MVP
50900361869, pre-`7732338`; pad-7 light 90.64 in
MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++), and again at
`9aaa79a` (round 115 merged at HEAD `9aaa79a` —
docs87 `7452bef`; tests99 `59beb0d` dialog confirm
double-press creates guarded, data 985->992;
testscore89 `3f465e3` mask format, dc/bc, database,
and bare-ruby producers in secret commands, core
691->694; quality58 scripts slice still in flight
uncommitted, not merged; seeded transcript recapture
still owed after `241620e`, picker recapture still
owed after picker-parity `d56d58e`; CI on `9aaa79a`
pending at audit time, result not claimed; prior CI
run 50938394496 success all 10 jobs at `702101e`;
MVP build 50931866960 success, seeded recapture
measurement after pad 3 / margin not yet claimed;
latest seeded Geist numbers: sidebar ~94.6,
transcript 90.81/90.73 light/dark (MVP 50900361869,
pre-`7732338`; pad-7 light 90.64 in MVP
50914784907), composer ~93.5, model picker 91.22
light / 91.64 dark pre-picker-parity; device test
still zero, unsigned exe/installer device-untested,
not release-ready; honest estimate ~89-91%, not
verified 90++), and again at
`e294de8` (round 116 merged at HEAD `e294de8` —
docs88 `0bafe80`; tests100 `fad010c` request-card
submit double-press guarded, data 992->999;
testscore90 `911d052` mask template, small, nested,
and lisp producers in secret commands, core
694->696; quality58 `34fd1d1` degenerate glyph and
png metadata silent passes closed, test-scripts
1647 checks; seeded transcript recapture still
owed after `241620e`, picker recapture still owed
after picker-parity `d56d58e`; CI on `e294de8`
pending at audit time, result not claimed; prior CI
run 50948288605 at `9aaa79a` 9/10 jobs pass,
macos-latest never acquired a runner (capacity),
not a code failure; latest seeded Geist numbers:
sidebar ~94.6, transcript 90.81/90.73 light/dark
(MVP 50900361869, pre-`7732338`; pad-7 light 90.64
in MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++), and again at
`51b4f1b` (round 117 merged at HEAD `51b4f1b` —
docs89 `f766d8e`; tests101 `a2cba2b` act/record/offline
double-press guards, data 999->1005;
testscore91 `e3c27be` mask conditional-define
producer values in secret commands, core
696->697; seeded transcript recapture still
owed after `241620e`, picker recapture still owed
after picker-parity `d56d58e`; CI on `51b4f1b`
pending at audit time, result not claimed; prior CI
run 50951908314 at `e294de8` 9/10 jobs pass,
macos-latest cancelled (runner capacity),
not a code failure; latest seeded Geist numbers:
sidebar ~94.6, transcript 90.81/90.73 light/dark
(MVP 50900361869, pre-`7732338`; pad-7 light 90.64
in MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++), and again at
`bbd8ec7` (round 118 merged at HEAD `bbd8ec7` —
docs90 `cf75529`; tests102 `4fb33c8` settings busy
guards and offline presses, data 1005->1011;
testscore92 `5bbc30c` mask supplied-variable
producer values in secret commands, core
697->698; quality59 `7de83cf` summary-table and
png metadata silent passes closed, test-scripts
1772 checks; seeded transcript recapture still
owed after `241620e`, picker recapture still owed
after picker-parity `d56d58e`; CI on `bbd8ec7`
pending at audit time, result not claimed; prior CI
run 50957910522 at `51b4f1b` success, superseding
its pending note; latest seeded Geist numbers:
sidebar ~94.6, transcript 90.81/90.73 light/dark
(MVP 50900361869, pre-`7732338`; pad-7 light 90.64
in MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++), and again at
`b24277c` (round 119 merged at HEAD `b24277c` —
docs91 `ba97c0d`; tests103 `c73f980` settings busy
guards update-all/revoke-all/join/login, data
1011->1016; testscore93 `6e36bde` mask ansible
debug and jsonnet -e producer values in secret
commands, core 698->699; seeded transcript
recapture still owed after `241620e`, picker
recapture still owed after picker-parity
`d56d58e`; CI on `b24277c` pending at audit time,
result not claimed; prior CI run 50964672242 at
`bbd8ec7` success 10/10, superseding its pending
note; latest seeded Geist numbers:
sidebar ~94.6, transcript 90.81/90.73 light/dark
(MVP 50900361869, pre-`7732338`; pad-7 light 90.64
in MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++), and again at
`6fe3726` (round 120 merged at HEAD `6fe3726` —
docs92 `f66d86f`; tests104 `3eec96a` host-reported
busy rows and mixed share guards, data
1016->1019; testscore94 `8fd4053` mask cue, dhall,
consul-template, and build-tool defines in secret
commands, core 699->701; quality60 `ae3920d`
unowned-bytes and fake-CFF font silent passes
closed, test-scripts 1826; seeded transcript
recapture still owed after `241620e`, picker
recapture still owed after picker-parity
`d56d58e`; CI on `6fe3726` pending at audit time,
result not claimed; prior CI run 50977299219 at
`3f164d6` success and CI run 50971538458 at
`b24277c` success, superseding its pending
note; latest seeded Geist numbers:
sidebar ~94.6, transcript 90.81/90.73 light/dark
(MVP 50900361869, pre-`7732338`; pad-7 light 90.64
in MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++), and again at
`3cf5bd9` (round 123 merged at HEAD `3cf5bd9` —
docs95 `5c52a8b`; tests107 `a1e2fce` hold shell
one-shots over offline drops, data
1026->1029; testscore97 `cb41d94` mask run/exec
wrapper producers, core 703->704; quality62
`e65a474` validate PE optional header and data
directories, test-scripts 1839->1878; seeded
transcript recapture still owed after `241620e`,
picker recapture still owed after picker-parity
`d56d58e`; CI on `3cf5bd9` pending at audit time,
result not claimed; prior CI run 51051292025 at
`d68312f` success, superseding its not-claimed
note; latest seeded Geist numbers:
sidebar ~94.6, transcript 90.81/90.73 light/dark
(MVP 50900361869, pre-`7732338`; pad-7 light 90.64
in MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++), and again at
`d68312f` (round 122 merged at HEAD `d68312f` —
docs94 `d6ede77`; tests106 `311bfaf` hold share
base and one-shots over offline drops, data
1022->1026; testscore96 `f9be82a` mask nested,
env-split, literal-flag producers, core
702->703; seeded transcript recapture still
owed after `241620e`, picker recapture still owed
after picker-parity `d56d58e`; CI on `d68312f`
not claimed at audit time; prior
CI run 50997111208 at `fb12c94` 9/10 success,
macos cancelled (runner capacity), superseding its
pending note; latest seeded Geist numbers:
sidebar ~94.6, transcript 90.81/90.73 light/dark
(MVP 50900361869, pre-`7732338`; pad-7 light 90.64
in MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++), and again at
`fb12c94` (round 121 merged at HEAD `fb12c94` —
docs93 `f0ea992`; tests105 `8da876c` settle
concurrent shares per call, offline retry, data
1019->1022; testscore95 `cacbed4` mask
whole-argument-quoted producer flags, core
701->702; quality61 `fbbdfe1` validate every PE
section, not just entry, test-scripts
1826->1839; seeded transcript recapture still
owed after `241620e`, picker recapture still owed
after picker-parity `d56d58e`; CI on `fb12c94`
pending at audit time, result not claimed; prior
CI run 50978680229 at `6fe3726` 9/10 success,
macos cancelled (capacity), superseding its
pending note; latest seeded Geist numbers:
sidebar ~94.6, transcript 90.81/90.73 light/dark
(MVP 50900361869, pre-`7732338`; pad-7 light 90.64
in MVP 50914784907), composer ~93.5, model picker
91.22 light / 91.64 dark pre-picker-parity; device
test still zero, unsigned exe/installer
device-untested, not release-ready; honest
estimate ~89-91%, not verified 90++)
— capture counts below
are unchanged (shell 22, sidebar 32, transcript 33,
composer 61, settings LOG only) and nothing has been
re-captured since. Reference:
koko main `b482d8f` (v0.3.2). No new screenshots are
claimed here; this lists exactly what is owed and what host each
capture needs. Existing captures predate M5–M11 surfaces and the
Exact 3 contract migration, so even previously-paired surfaces
need a fresh pass where the contract changed under them.
Surfaces landed since `cf81bee` join the owed list below:
group-from-scan and add-project group scan step, members/map
panels, schedule runs, notes search/tidy offer, icon-pack glyph
rows, dock history paging, expired-question restore notice,
cross-machine login handoff card, remote account sign-in
fallback note, stale-machines usage-summary row, scope-grouped
notes with scope labels, snooze-wake reminder toast,
dock Notes panel.

## What exists

| Surface | Captures | Era | Status |
| :--- | :--- | :--- | :--- |
| shell | 22 files, paired | M1, 2026-12-09 | Stale: dock, settings gear, search palette, org controls added since |
| sidebar | 32 files, paired | M2 | Stale: snooze/promote/reopen hover, Activity toggle (duplicate Projects pill dropped in `e05c675`), search paging |
| transcript | 33 files, paired | M3 | Stale: export button, compact chips, find segments, diff comments |
| composer | 61 files, 15 states × 2 themes, 94.4–97.4% | M4, 2026-12-10 | Stale: compact attachment/quote chips, chip wrap, field-sizing/line-height/user-select removed in Exact 3 migration |
| settings | LOG only, zero screenshots | M6 audit | Never captured |
| dock (files/editor/changes/history/pulls/previews) | none | M7 | Never captured |
| projects/schedules/notes/tasks/search | none | M8 | Never captured |
| requests/approvals/questions | none | M5 | Never captured |

## Recapture list (both themes, 1280×820 unless noted)

Reference and new app at identical window size, same seeded
daemon, clock pinned to capture moment (per existing LOG method).

1. **Shell**: empty, onboarding, connecting, disconnected,
   reconnecting banner (re-shoot; contract changed), plus new:
   dock open (each tab), settings open, search palette open.
2. **Sidebar**: populated, selected, failed, search palette,
   search empty, project collapsed, min 208 / max 480, plus
   hover states (snooze/promote/reopen/settle/wake), Activity
   vs Projects toggle, archived tab, search Load-more page.
3. **Transcript**: empty, failed, rich tail/top/mid, work
   expanded, streaming, approval, plus export affordance,
   find-in-thread segments, compact chips, lightbox, queue tray.
4. **Composer**: all 15 M4 states, plus compact chips
   (pasted text/image/file), narrow-width chip wrap, diff
   comments queued.
5. **Settings** (first capture): each tab, search hits landing,
   privacy on (masked accounts), usage/accounts, icon picker.
6. **Dock** (first capture): files list, editor dirty/clean,
   changes with staged/unstaged, stash, commit draft, history
   (masked commands), pulls list, preview tab, terminal,
   notes panel (populated + empty).
7. **Projects** (first capture): projects list, schedules/
   notes/tasks lists + editor + preview, commit graph, roots.
8. **Requests** (first capture): approval card, question card,
   account rows masked/unmasked.

## Host required

- Reference shots: GPUIX app + seeded daemon, headless Linux
  (Xvfb + lavapipe, `KOKO_OPAQUE=1`, `KOKO_APPEARANCE` per shot)
  as in M1–M4. Glass/vibrancy parity additionally needs macOS
  and Windows captures — not available on this VM.
- New-app shots: Exact agent driver against the same seeded
  daemon. Blocked today: hostless driver session lacks
  format-7 constructs (paste/drop/decorations/file picker/
  selection/pan), and Linux plan refuses module calls +
  clipboard writer. The Windows preview now admits the real
  plan with no degrade flag (MVP run 50550362680), but it is
  still device-untested, so it is not yet a proven capture
  host. Recapture needs either framework support for those
  constructs or a macOS/Windows host running the built app.
  Until then parity percentages stay at their M1–M4 values and must not be quoted as current.

## Tooling (landed 2026-12-19, no captures taken)

Recapture is one command once a host exists; nothing below
claims parity, it only makes the owed pass mechanical:

- `scripts/parity/manifest.tsv` — every scene above as
  surface/state/themes/size rows (89 states × dark+light = 178
  scenes at 1280×820). Existing M1–M4 state names are kept so old
  captures pair by name; they are stale and must be re-shot.
  Expected files:
  `parity/<surface>/{reference,new}/<state>-<theme>-<size>.png`.
  Settings tabs each need their own row when shooting (the single
  `panel` row is a placeholder, noted in the manifest).
- `scripts/parity/run.sh` — compares the whole tree and writes
  diff images to `parity/<surface>/diffs/` (gitignored).
  `--surface NAME` narrows it; extra args pass through.
- `scripts/parity/compare.py` — stdlib-only PNG compare (own
  decoder: colour types 0/2/3/4/6, bit depths 1/2/4/8/16,
  interlaced or not; no PIL/ImageMagick needed on the host).
  `pair REF NEW` compares two files; `tree` walks the manifest.
  Metric: % of pixels whose worst channel delta is within
  `--tolerance` (default 8/255), plus mean/max delta. This is
  not the old framework-compare percentage in the M1–M4 LOGs —
  do not mix the two series in one table.
- Exit codes are honest: 0 = every expected pair compared and
  at/above `--min-similarity`; 1 = compared but below threshold
  or size-mismatched; 2 = missing/unreadable captures (a missing
  shot is never a pass; `--allow-missing` opts out of exit 2 but
  still lists them, and zero compared pairs still exits 2).
  Files on disk that the manifest does not expect print as
  UNLISTED warnings — stale shots never count as coverage.
- `--min-similarity` defaults to 95.0 uncalibrated (no real
  recapture pair has ever been measured with this metric; the
  stale M4 draft-dark pair scores 94.90). Calibrate on the first
  host run and record the chosen value in each surface LOG.
- `scripts/parity/test_parity.py` — self-tests on generated
  fixture PNGs (all colour types/filters/interlace, threshold and
  tolerance boundaries, missing/size-mismatch exit codes, tree
  mode, SWAR stats vs brute force); registered in
  `scripts/test-scripts.sh`.

Run steps when a host exists:

1. Seed the daemon as in M1–M4, pin the clock, window 1280×820.
2. Shoot reference (koko v0.3.2) and new app per manifest row,
   both themes, into `parity/<surface>/reference|new/` with the
   exact `<state>-<theme>-1280x820.png` names.
3. `scripts/parity/run.sh` (or `--surface NAME` per surface).
   Fix or accept-with-reason every FAIL/MISSING/UNLISTED line;
   inspect `parity/<surface>/diffs/*.diff.png` for the failures.
4. Record per-surface results in `parity/<surface>/LOG.md`
   (found / fixed / accepted), including the calibrated
   `--min-similarity`. Only final accepted pairs are committed.

Still needs the running host: every capture itself (reference
GPUIX + new app at identical size/theme/seed), hover states,
glass/vibrancy on macOS/Windows, and threshold calibration.
Until then the percentages above stay stale M1–M4 values.

## Rules

- Only final accepted pairs committed, compressed; intermediates
  gitignored (existing `parity/README.md` rule).
- Diffs logged per surface LOG.md: found / fixed / accepted
  with reason. No percentage without a paired capture.
- Hover states: driver has no hover op (M2 note); capture via
  real host or record as reasoning+unit-test covered, not shot.

## Driver tests (re-run 2026-12-19)

`exact test` still runs nothing hostless: every test fails on
the same missing format-7 constructs. Categorized:

- Real composer features, keep: `handlers.event.paste` (2),
  `handlers.drop-target` (2), `prop.decorations` (2),
  `command.showOpenFilePicker` (3),
  `command.setSelectionRange` (1),
  `handlers.event.selectionchange` (2).
- Layout-bearing, keep: `list.row-percentage-inset` (5) —
  the 80% max-width user/pending bubbles; converting to fixed
  px would change layout vs the reference, so it waits for
  framework support rather than a cosmetic rewrite.
- Already removed as cosmetic in earlier slices: rotate,
  field-sizing, line-height, user-select, outline, transform.

No test is fixable today without deleting a real feature or
changing reference layout. Re-run after each Exact pin bump.
The pure logic behind paste/drop/pick/diff-comments is covered
at core level instead (`docs/m9-transcript-composer.md`,
driver-test format-7 equivalents); the host constructs
themselves remain untestable hostless.

## Forma token disposition (2026-12-20, round 45)

Every token in `apps/koko/app.forma` was checked against
`app.contract` usage. Exactly four were defined but unused;
disposition per token, measured against the committed reference
captures (no invented values):

- `button.primary` / `button.primaryText` — wired. The
  onboarding hero CTA ("Get started") in
  `parity/shell/reference/onboarding-{dark,light}-1280x820.png`
  is an inverted pill (x 568–710, y 532–575): fill `#f1f0ea`
  dark / `#151515` light, exactly `button.primary`, with the
  inverse label. The contract painted it `accent.control` blue;
  it now uses `button.primary` + `button.primaryText`. Other
  primary-action buttons still use `accent.control`: no capture
  covers those surfaces (settings/dock/projects/requests were
  never captured, see table above), and the reference captures
  that do exist show blue only in small control glyphs, never
  as a button fill — so each remaining surface is a recapture
  question, not a blanket swap. Decide per surface when its
  pair is captured; do not flip them on inference.
- `surface.under` — kept, unused. Its transcribed role
  (`crates/koko-ui` tokens) is the window background behind the
  workspace card, but the shell captures measure the
  titlebar/rail/gutters as `surface.frame` (`#2a2a2a` dark,
  `#deddd7` light) and the card as `surface.content`; no
  visible surface measures `surface.under` (`#f1f0ea` /
  `#141414`). The `#141414` pixels in dark captures form the
  shadow band under the banner pill and composer popovers,
  which the contract has no shadow construct for. Wiring it
  anywhere today would diverge from the measured reference.
  Revisit if a capture shows an under-surface or the contract
  gains shadows.
- `ring.focus` — kept, unused. No reference capture shows a
  focus ring: the composer log records the reference textarea
  explicitly ringless (platform ring suppressed), and the
  search palette capture shows no ring on the focused field.
  The contract also has no outline/focus-visible construct in
  use (outline was removed as cosmetic, see driver tests
  above). Rename inputs use a 1px `accent.control` border;
  swapping in the 85%-alpha ring value without a capture would
  be a guess. Revisit with a keyboard-focus capture (M2
  focused state was never captured).

Removal was considered for the two kept tokens and rejected:
`app.forma` mirrors the transcribed reference palette in
`crates/koko-ui/src/tokens.rs`, so deleting a token here alone
desyncs the mirror, and both tokens name real reference roles
whose surfaces are simply uncaptured. All other forma tokens
are consumed by the contract.
