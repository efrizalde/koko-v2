#!/usr/bin/env bash
# Calibrated regression ceilings for perf_gate medians.
#
# perf_gate's own budgets are half a 60 Hz frame (8.333 ms) and
# 50 ms for the fold. Measured CI medians sit 6x-900x under
# those, so the gate as wired only catches a blow past half a
# frame, not a 3x regression. This script reads perf_gate
# stdout and enforces per-measurement ceilings calibrated at
# ~3x the worst median from five CI runs on 2026-12-19
# (ubuntu-24.04, Rust 1.100.1; runs and ranges recorded in
# docs/release-perf-gate.md). 3x, not the 2x the doc once
# floated: five samples from one evening, run-to-run spread
# already 1.65x, and the slower local VM's prepend median
# (3.315 ms) would fail a 2x-worst-CI ceiling. Recalibrate
# from recorded runs; never loosen a ceiling to make a red
# run green without recording why in the doc.
#
# Wired into CI: the ci.yml perf job runs perf_gate and this
# checker as two steps, so perf_gate's own exit code still
# gates and no pipefail assumption is made:
#
#   cargo run --release -p koko-core --example perf_gate > perf-gate.log
#   bash scripts/release/check-perf-medians.sh perf-gate.log
#
# A green CI perf job therefore proves the half-frame budgets
# and these loose (~3x worst observed CI median) ceilings --
# not painted-frame or idle numbers. Ceilings are
# calibrated to GitHub's ubuntu-24.04 runners; slower local
# hardware can exceed them without a code regression -- compare
# ratios on one machine, absolutes on the runner class.
# check-perf-coverage.sh guards these values against the doc.
#
# Usage: check-perf-medians.sh [perf-gate-log]   (default stdin)
# Exit 1: a median over its ceiling, a missing/duplicate/
# unknown measurement, a missing/duplicate/drifted fixture
# line, a FAIL line, no final PASS line, or any other
# non-blank line (perf_gate prints exactly the fixture, the
# five medians and the verdict; anything else is spliced or
# drifted evidence, never silence).
# Exit 2: usage error or unreadable input.
set -u

if [ $# -gt 1 ]; then
  echo "usage: check-perf-medians.sh [perf-gate-log]" >&2
  exit 2
fi
# No :- default: an explicit empty path is a caller bug, not
# a request to read stdin.
input="${1-/dev/stdin}"
if [ $# -eq 1 ] && { [ ! -r "$input" ] || [ -d "$input" ]; }; then
  # A directory is "readable" but read fails on it mid-loop,
  # which used to surface as an unbound-variable crash.
  echo "error: cannot read '$input'" >&2
  exit 2
fi

# Canonical ceilings, ms: perf_gate label|ceiling|budget.
# The budget column is perf_gate's own printed budget (fold
# 50 ms, per-frame 8.333 ms): a log whose budget column was
# loosened must not pass on ceilings alone while claiming
# PASS against a budget nobody calibrated.
# Keep in sync with docs/release-perf-gate.md (coverage-guarded).
ceilings='snapshot fold (1000 messages)|0.80|50.000
group_turns (all blocks)|0.80|8.333
scroll window derive (80 blocks)|0.05|8.333
build_rows (all blocks, live announce)|4.50|8.333
prepend 40-turn page|4.20|8.333'

ceiling_for() { # <label> -> "ceiling budget" or empty
  printf '%s\n' "$ceilings" | awk -F'|' -v l="$1" \
    '$1 == l { print $2, $3; exit }'
}

# Fullwidth ASCII (U+FF01-U+FF5E) folds to ASCII, as in
# check-exact-warnings: a spliced "ｐｅｒｆ gate: FAIL" matched
# no verdict spelling and was ignored beside the canonical
# PASS. Generated once (one s||| per codepoint, literal
# UTF-8 bytes in the pattern), reused per line below.
fw_sed=""
for ((fw_i=33; fw_i<=126; fw_i++)); do
  fw_cp=$((0xFF01 + fw_i - 33))
  printf -v fw_fmt '\\357\\%03o\\%03o' \
    $((0x80 | ((fw_cp >> 6) & 0x3F))) $((0x80 | (fw_cp & 0x3F)))
  printf -v fw_pat "$fw_fmt"
  printf -v fw_oct '%03o' "$fw_i"; printf -v fw_ch "\\$fw_oct"
  case "$fw_ch" in '|'|'&'|'\') fw_ch="\\$fw_ch" ;; esac
  fw_sed="${fw_sed}s|$fw_pat|$fw_ch|g;"
done

# Cyrillic/Greek homoglyphs respell the verdict itself, as
# in check-exact-warnings: "perf g<U+0430>te: FAIL" spliced
# beside the canonical PASS matched no verdict spelling and
# was ignored. Fold the lookalikes to ASCII (generated sed
# program, octal UTF-8 bytes); applied per line only when a
# Cyrillic/Greek lead byte is present.
hg_sed=""
for hg_pair in \
  320260:a 320262:b 320265:e 320267:3 320272:k 320274:m \
  320275:h 320276:o 320277:n 321200:p 321201:c 321202:t \
  321203:y 321205:x 321225:s 321226:i 321230:j 322273:h \
  320205:S 320206:I 320210:J 320220:A 320222:B 320225:E \
  320232:K 320234:M 320235:H 320236:O 320240:P 320241:C \
  320242:T 320245:X 322272:H \
  316261:a 316265:e 316267:n 316271:i 316272:k \
  316275:v 316277:o 311241:g 317200:n 317201:p 317202:u 317204:t \
  317205:u 317207:x 317211:w \
  316221:A 316222:B 316225:E 316226:Z 316227:H 316231:I \
  316232:K 316234:M 316235:N 316237:O 316241:P 316244:T \
  316245:Y 316247:X 316251:W; do
  hg_bytes=${hg_pair%:*}; hg_ch=${hg_pair##*:}
  printf -v hg_fmt '\\%s\\%s' "${hg_bytes:0:3}" "${hg_bytes:3:3}"
  printf -v hg_pat "$hg_fmt"
  hg_sed="${hg_sed}s|$hg_pat|$hg_ch|g;"
done
hg_a=$(printf '\320'); hg_b=$(printf '\321'); hg_c=$(printf '\322')
hg_d=$(printf '\316'); hg_e=$(printf '\317')

fail=0
seen=""
pass_line=0
fixture_line=0
# The fixture counts are part of the claim the ceilings were
# calibrated against (500 turns = 1500 entries/blocks, 1000
# messages): check-perf-coverage guards TURNS in the source,
# but this checker reads a log, and a log from a shrunk
# fixture (an older/local binary, a spliced run) kept every
# label and budget while its medians measured a smaller
# thing -- the fixture line was ignored outright, so shrunk,
# missing, duplicated, and case-drifted spellings all passed
# on the five canonical medians. Exactly one canonical line,
# before the measurements it describes.
canonical_fixture='fixture: 1500 entries, 1500 blocks (500 turns, 1000 messages)'
while IFS= read -r line || [ -n "$line" ]; do
  # A log saved on Windows arrives CRLF; the CR is not part of
  # the verdict and must not make every line unparseable.
  line=${line%$'\r'}
  # A log saved from a terminal (or a colour-forcing runner)
  # wraps the verdict in ANSI escapes, a BOM, or NBSP/ZWSP
  # padding: 'ESC[31mperf gate: FAIL' spliced beside the
  # canonical PASS matched no verdict spelling and was
  # ignored, so the log passed on the PASS alone. Strip the
  # decoration before any matching, as check-exact-warnings
  # does for diagnostics.
  esc=$(printf '\033'); bel=$(printf '\007')
  bom=$(printf '\357\273\277'); nbsp=$(printf '\302\240')
  zwsp=$(printf '\342\200\213'); zwnj=$(printf '\342\200\214')
  zwj=$(printf '\342\200\215'); wj=$(printf '\342\201\240')
  # The rest of the decoration family, as check-exact-warnings
  # normalizes it: Unicode spaces, soft hyphen and friends
  # split 'perf gate'/'median' so a spliced FAIL or an extra
  # measurement matched no drift spelling and was ignored
  # while the canonical lines passed.
  uspace=$(printf '\342\200'); uspace_lo=$(printf '\200')
  uspace_hi=$(printf '\212'); nnbsp=$(printf '\342\200\257')
  mmsp=$(printf '\342\201\237'); idsp=$(printf '\343\200\200')
  ogham=$(printf '\341\232\200'); shy=$(printf '\302\255')
  mvs=$(printf '\341\240\216'); cgj=$(printf '\314\217')
  vs16=$(printf '\357\270\217'); fwcolon=$(printf '\357\274\232')
  # The rest of check-exact-warnings' family, which this
  # checker lagged: U+2028/U+2029/NEL separators, bidi
  # controls, variation selectors, combining marks and C1
  # controls split 'perf gate'/'FAIL'/'median' exactly like
  # ZWSP -- "perf ga<U+202A>te: FAIL" spliced beside the
  # canonical PASS was ignored and the log passed.
  lsep=$(printf '\342\200\250'); psep=$(printf '\342\200\251')
  nel=$(printf '\302\205')
  lrm=$(printf '\342\200\216'); rlm=$(printf '\342\200\217')
  alm=$(printf '\330\234')
  bidi_lo=$(printf '\252'); bidi_hi=$(printf '\256')
  iso_prefix=$(printf '\342\201')
  iso_lo=$(printf '\246'); iso_hi=$(printf '\251')
  vs_prefix=$(printf '\357\270')
  vs_lo=$(printf '\200'); vs_hi=$(printf '\217')
  comb1=$(printf '\314'); comb2=$(printf '\315')
  comb_lo=$(printf '\200'); comb_hi=$(printf '\277')
  comb2_hi=$(printf '\257')
  c1=$(printf '\302'); c1_lo=$(printf '\200'); c1_hi=$(printf '\237')
  # LC_ALL=C: byte-range brackets match nothing in a UTF-8
  # locale, where the U+2000-U+200A spaces survived intact.
  line=$(printf '%s' "$line" | tr '\013\014' '  ' \
    | LC_ALL=C sed -E -e "s/$esc[]PX^_][^$bel$esc]*($bel|$esc\\\\)//g" \
    | LC_ALL=C sed -e "s/$bom//g" -e "s/$nbsp/ /g" -e "s/$zwsp//g" \
          -e "s/$zwnj//g" -e "s/$zwj//g" -e "s/$wj//g" \
          -e "s/$uspace[$uspace_lo-$uspace_hi]/ /g" \
          -e "s/$nnbsp/ /g" -e "s/$mmsp/ /g" -e "s/$idsp/ /g" \
          -e "s/$ogham/ /g" -e "s/$fwcolon/:/g" \
          -e "s/$shy//g" -e "s/$mvs//g" -e "s/$cgj//g" \
          -e "s/$vs16//g" \
          -e "s/$lsep/ /g" -e "s/$psep/ /g" -e "s/$nel/ /g" \
          -e "s/$lrm//g" -e "s/$rlm//g" -e "s/$alm//g" \
          -e "s/$uspace[$bidi_lo-$bidi_hi]//g" \
          -e "s/$iso_prefix[$iso_lo-$iso_hi]//g" \
          -e "s/$vs_prefix[$vs_lo-$vs_hi]//g" \
          -e "s/$comb1[$comb_lo-$comb_hi]//g" \
          -e "s/$comb2[$comb_lo-$comb2_hi]//g" \
          -e "s/$c1[$c1_lo-$c1_hi]//g" \
          -e "s/$esc\[[0-?]*[ -\/]*[@-~]//g" \
          -e "s/$esc[()][A-Za-z0-9]//g" \
          -e "s/$esc[@-Z\\\\-_]//g" \
    | tr -d '\001-\010\016-\037\177')
  # C0 controls (except tab/VT/FF/CR, normalized above) and
  # DEL split the verdict word like ZWSP: "perf ga<DEL>te:
  # FAIL" was ignored beside the canonical PASS. Stripped
  # last, after the ANSI passes, so ESC deletion cannot
  # strand "[31m" against the verdict word. The fullwidth
  # fold runs only when its EF BC/BD byte prefix is present.
  fw_a=$(printf '\357\274'); fw_b=$(printf '\357\275')
  case "$line" in
    *"$fw_a"*|*"$fw_b"*)
      line=$(printf '%s' "$line" | LC_ALL=C sed -e "$fw_sed") ;;
  esac
  case "$line" in
    *"$hg_a"*|*"$hg_b"*|*"$hg_c"*|*"$hg_d"*|*"$hg_e"*)
      line=$(printf '%s' "$line" | LC_ALL=C sed -e "$hg_sed") ;;
  esac
  # Whatever high bytes remain are not ASCII log text: a raw
  # invalid byte split a canonical label ("build<0xFF>_rows:
  # 999", unitless) so no label/statistic/timed pattern
  # matched it, and the spliced measurement passed beside
  # the canonical medians. Drop them, joining the ASCII
  # they split; canonical lines are pure ASCII already.
  # The square time units (U+33B1/U+33B2/U+33B3) become
  # their ASCII unit first: dropping them left "999 " with
  # no unit for the timed pattern to match.
  sq_ns=$(printf '\343\216\261'); sq_us=$(printf '\343\216\262')
  sq_ms=$(printf '\343\216\263')
  line=$(printf '%s' "$line" \
    | LC_ALL=C sed -e "s/$sq_ns/ns/g" -e "s/$sq_us/us/g" \
          -e "s/$sq_ms/ms/g" \
    | tr -d '\200-\377')
  # Drift detection is case-insensitive: an extra measurement
  # spelled 'Median' or a 'PERF GATE: FAIL' line was ignored
  # outright, so a spliced log carrying both still passed on
  # the five canonical lines. Exact spellings are matched on
  # $line below; anything median/verdict-shaped in another case
  # is unparseable drift, never silence.
  lower=$(printf '%s' "$line" | tr 'A-Z' 'a-z')
  # Leading whitespace is drift too: an indented
  # '  perf gate: FAIL' spliced beside the canonical PASS was
  # ignored outright, so the log passed on the PASS alone.
  trimmed=$(printf '%s' "$lower" | sed 's/^[[:space:]]*//')
  if [ "$line" = "$canonical_fixture" ]; then
    if [ "$fixture_line" -ne 0 ]; then
      echo "perf medians: duplicate fixture line" >&2
      fail=1
    fi
    if [ -n "$seen" ] || [ "$pass_line" -ne 0 ]; then
      # perf_gate prints the fixture before measuring; one
      # arriving after measurements/the verdict is spliced
      # from another run, however canonical its counts.
      echo "perf medians: fixture line after measurements" >&2
      fail=1
    fi
    fixture_line=1
    continue
  fi
  case "$line" in
    *": median "*" ms, budget "*" ms, "*) ;;
    *)
      # Any other fixture-shaped line is drift, never silence:
      # shrunk/grouped counts, a case/indented/suffixed
      # spelling, or the counts with the word fixture dropped
      # ('3 entries, 3 blocks (1 turns, 2 messages)' spliced
      # beside the canonical line). Canonical median labels
      # carry counts too ('(1000 messages)'), hence the
      # median-pattern exemption above; a drifted median
      # carrying a count fails here instead, still closed.
      if [[ $lower == *fixture* ]] ||
         [[ $lower =~ [0-9][[:space:]]*(entries|blocks|turns|messages)([^a-z]|$) ]] ||
         [[ $lower =~ (^|[^a-z])(entries|blocks|turns|messages)[[:space:]]*[:=][[:space:]]*[0-9] ]]; then
        echo "perf medians: unparseable fixture line: $line" >&2
        fail=1
        continue
      fi ;;
  esac
  case "$line" in
    "perf gate: PASS"|"perf gate: FAIL") ;;
    *)
      # A verdict anywhere in the line, not only at its start:
      # 'perf gate : FAIL', 'perf-gate: FAIL', or a timestamped
      # '...Z perf gate: FAIL' spliced beside the canonical
      # PASS matched no prefix spelling and was ignored.
      # Underscore spelling and colon-less verdicts
      # ('perf_gate: FAIL', 'perf gate FAIL') are the same
      # spliced verdict with no colon to match on.
      # Standalone verdict spellings beyond bare FAIL/FAILED
      # ('FAILURE', 'FAIL: 2 measurements', '[FAIL]') and a
      # labelled verdict ('result: FAIL') spliced beside the
      # canonical PASS were ignored the same way. So were the
      # shortened labels ('gate: FAIL', 'perf: FAIL') and a
      # parenthesized count ('FAIL (2 measurements)').
      # The parenthesized-count alternative cannot sit inline
      # in [[ =~ ]]: bash's conditional parser chokes on the
      # [^)] class. Keep that spelling in a variable.
      fail_re='^(\[|\()?(fail|failed|failure)(\]|\))?([:!]|[[:space:]]*\([^)]*\)|[[:space:]]*[:.-][[:space:]].*)?$'
      if [[ $lower =~ (^|[^a-z])perf[[:space:]_-]gate([[:space:]]*:|[[:space:]]+(pass|passed|fail|failed|failure)([^a-z]|$)) ]] ||
         [[ $lower =~ (^|[^a-z])(perf|gate)[[:space:]]*:[[:space:]]*(fail|failed|failure)([^a-z]|$) ]] ||
         [[ $trimmed =~ $fail_re ]] ||
         [[ $trimmed =~ ^(result|verdict|status|outcome)[[:space:]]*[:=][[:space:]]*(fail|failed|failure)([^a-z]|$) ]]; then
        echo "perf medians: unparseable verdict line: $line" >&2
        fail=1
        continue
      fi
      # A diagnostic line spliced beside the canonical lines
      # ('error: perf_gate panicked', 'problem: ...', 'thread
      # ... panicked at ...', 'Traceback ...') was ignored
      # outright, so a crashed run's log passed on the PASS
      # alone; so was a
      # labelled failure with no median in it ('build_rows:
      # FAIL'). perf_gate prints neither: any fail word
      # outside a canonical measurement/verdict line, and
      # any error-level diagnostic, is drift, never silence.
      # The warning levels and the separator-less spellings
      # lagged: 'warning: something broke', 'error - boom',
      # 'error boom', 'fatal error occurred' and a bare
      # 'error' spliced beside the canonical PASS were
      # ignored outright. perf_gate prints no diagnostic
      # line at all, in any level or spelling.
      if [[ $trimmed =~ ^(error|fatal|panic|exception|critical|severe|alert|emergency|crit|err|problem|warning|warn|caution|notice)s?([[:space:]]*[:!.?]|[[:space:]]+\(|[[:space:]]+[-–—][[:space:]]|[[:space:]]+|$) ]] ||
         [[ $trimmed =~ ^traceback([[:space:]]*[:!.]|[[:space:]]+\() ]] ||
         [[ $lower =~ (^|[^a-z])panicked([^a-z]|$) ]]; then
        echo "perf medians: diagnostic line in perf log: $line" >&2
        fail=1
        continue
      fi
      case "$line" in
        *": median "*" ms, budget "*" ms, "*) ;;
        *)
          if [[ $lower =~ (^|[^a-z])(fail|failed|failure|failures)([^a-z]|$) ]]; then
            echo "perf medians: unparseable verdict line: $line" >&2
            fail=1
            continue
          fi ;;
      esac ;;
  esac
  case "$line" in
    *": median "*" ms, budget "*" ms, "*) ;;
    *)
      case "$lower" in
        *median*)
          # A measurement line in a drifted format (median=1.0ms,
          # Median: 1.0) is a measurement nobody calibrated;
          # skipping it silently narrows what a green gate means,
          # exactly like dropping the line.
          echo "perf medians: unparseable median line: $line" >&2
          fail=1
          continue ;;
      esac
      # The same measurement under another statistic's name
      # (p50/mean/avg/max/p95/med/percentile, known label or
      # not) was ignored outright: an over-ceiling p50 line
      # spliced beside the canonical medians passed on those
      # alone. perf_gate prints medians only; any other
      # statistic carrying a timed value is drift, never
      # silence.
      # A canonical label carrying a timed value with no
      # statistic word at all ("build_rows: 999.000 ms"), or a
      # bare elapsed-time line ("took 999ms", "elapsed: 1.2
      # s"), was ignored outright beside the canonical
      # medians: an over-ceiling measurement in that spelling
      # passed on those alone, exactly like the p50 spelling.
      # The unit spellings lagged too: "999 milliseconds",
      # "0.999 seconds" and a micro-sign unit matched no
      # timed-value pattern, an unknown label's timed line
      # ("render_frame: 999 ms") matched no label/statistic/
      # elapsed word, and dropping the unit entirely
      # ("build_rows: 999", "p50: 999", "took 999") matched
      # nothing at all. perf_gate prints the five canonical
      # medians, the fixture counts and the verdict; any
      # other timed value, and any statistic/elapsed/
      # canonical label carrying a bare number, is a
      # measurement nobody calibrated.
      # Minute/hour units, the split unit "999 m s", the
      # abbreviation "999 millis", spread statistics
      # (stddev/variance/iqr) and rate measurements
      # (throughput/fps) matched nothing above: each spliced
      # beside the canonical medians passed on those alone.
      # A ceiling mention is drift like a budget mention.
      mu=$(printf '\302\265'); mu_greek=$(printf '\316\274')
      timed_re="[0-9][[:space:]]*(milliseconds?|microseconds?|nanoseconds?|millis|minutes?|seconds?|hours?|ms|us|ns|${mu}s|${mu_greek}s|secs?|mins?|hrs?|m[[:space:]]+s|s)([^a-z]|\$)"
      if [[ $lower =~ $timed_re ]] ||
         [[ $lower == *budget* ]] ||
         [[ $lower == *ceiling* ]] ||
         [[ $lower =~ (^|[^a-z])(mean|avg|average|max|min|med|stddev|std-dev|variance|iqr|p[0-9]{1,3}|percentile)([^a-z0-9]|$)[[:space:]]*[:=]?[[:space:]]*[0-9] ]] ||
         [[ $lower =~ (^|[^a-z])(mean|avg|average|max|min|med|percentile)[[:space:]]+[0-9] ]] ||
         [[ $lower =~ (^|[^a-z])(took|elapsed|duration|runtime|latency|timing|throughput|fps|qps|rps)([^a-z]|$)[[:space:]]*[:=]?[[:space:]]*[0-9] ]] ||
         [[ $lower =~ (snapshot[[:space:]]fold|group_turns|scroll[[:space:]]window[[:space:]]derive|build_rows|prepend[[:space:]]40-turn[[:space:]]page).*[:=][[:space:]]*[0-9] ]]; then
        echo "perf medians: unparseable measurement line: $line" >&2
        fail=1
        continue
      fi ;;
  esac
  case "$line" in
    "perf gate: PASS")
      # Exactly one PASS, after the measurements: a spliced log
      # (PASS from one run, medians from another) or a second
      # PASS line is not one perf_gate run's evidence.
      if [ "$pass_line" -ne 0 ]; then
        echo "perf medians: duplicate 'perf gate: PASS' line" >&2
        fail=1
      fi
      pass_line=1; continue ;;
    "perf gate: FAIL")
      echo "perf medians: perf_gate reported FAIL" >&2
      fail=1
      continue ;;
    "perf gate:"*)
      # A verdict line in a drifted spelling (PASS with a
      # suffix, FAIL (3 measurements)) is not the verdict this
      # checker calibrated against; ignoring it would let a
      # spliced or reworded log pass on medians alone.
      echo "perf medians: unparseable verdict line: $line" >&2
      fail=1
      continue ;;
    *": median "*" ms, budget "*" ms, "*) ;;
    *)
      # perf_gate prints exactly seven lines: the fixture,
      # five medians and the verdict, all handled above. Any
      # other non-blank line is spliced or drifted evidence
      # the drift patterns above did not name -- a labelled
      # verdict in another vocabulary ('result: ERROR',
      # 'gate: ERROR', 'status: broken'), a canonical label
      # with a bare space-separated value ('build_rows 999'),
      # a statistic or elapsed synonym with a unitless value
      # ('quartile: 999', 'wall time: 999'), a run-shape claim
      # ('samples: 3', 'warmup: 0') -- and ignoring it let a
      # log carrying it pass on the canonical lines alone.
      # Blank lines stay inert: they claim nothing.
      if [ -n "$trimmed" ]; then
        echo "perf medians: unparseable line: $line" >&2
        fail=1
      fi
      continue ;;
  esac
  if [ "$pass_line" -ne 0 ]; then
    echo "perf medians: measurement after 'perf gate: PASS' line" >&2
    fail=1
  fi
  # perf_gate prints exactly three decimals ({:.3}); any other
  # precision is format drift, and a sub-precision median like
  # 0.0001 slipped under the zero check below while claiming a
  # resolution the timer print never had.
  if [[ $line =~ ^(.+):\ median\ ([0-9]+\.[0-9]{3})\ ms,\ budget\ ([0-9]+\.[0-9]{3})\ ms,\ (PASS|FAIL)$ ]]; then
    label="${BASH_REMATCH[1]}"
    median="${BASH_REMATCH[2]}"
    budget="${BASH_REMATCH[3]}"
    verdict="${BASH_REMATCH[4]}"
  else
    echo "perf medians: unparseable median line: $line" >&2
    fail=1
    continue
  fi
  ceiling_line=$(ceiling_for "$label")
  ceiling=${ceiling_line%% *}
  want_budget=${ceiling_line##* }
  if [ -z "$ceiling" ]; then
    # A measurement perf_gate gained but nobody calibrated:
    # fail loudly instead of letting it ride ungated.
    echo "perf medians: no ceiling calibrated for '$label'" >&2
    fail=1
    continue
  fi
  case "|$seen|" in
    *"|$label|"*)
      echo "perf medians: duplicate measurement '$label'" >&2
      fail=1
      continue ;;
  esac
  seen="$seen|$label"
  # A zero median at perf_gate's 3-decimal print precision means
  # the timer or fixture produced nothing: every canonical
  # measurement (1,000-message fold down to an 80-block derive)
  # is orders of magnitude above 0.5 us. Zeroes would pass every
  # ceiling by construction, so they are a broken run, not speed.
  # Numeric, not spelling: 0.000 is the zero at print precision.
  if LC_ALL=C awk -v m="$median" 'BEGIN { exit !(m == 0) }'; then
    echo "perf medians: '$label' median is zero (broken timer/fixture)" >&2
    fail=1
  fi
  if [ "$budget" != "$want_budget" ]; then
    echo "perf medians: '$label' budget $budget ms != canonical $want_budget ms" >&2
    fail=1
  fi
  if [ "$verdict" != "PASS" ]; then
    echo "perf medians: '$label' blew its perf_gate budget" >&2
    fail=1
  fi
  if LC_ALL=C awk -v m="$median" -v c="$ceiling" \
       'BEGIN { exit !(m > c) }'; then
    echo "perf medians: $label median $median ms over ceiling $ceiling ms" >&2
    fail=1
  else
    echo "perf medians: $label median $median ms <= ceiling $ceiling ms"
  fi
done < <(tr '\r' '\n' < "$input")
# CR is a line separator, not only CRLF padding: a terminal
# log's 'building...<CR>perf gate: FAIL' hid the verdict
# mid-line where no prefix spelling matched it.

# Every canonical measurement must have been seen; a truncated
# log must not pass by measuring less.
while IFS='|' read -r label _ceiling; do
  case "|$seen|" in
    *"|$label|"*) ;;
    *)
      echo "perf medians: missing measurement '$label'" >&2
      fail=1 ;;
  esac
done <<EOF
$ceilings
EOF
if [ "$pass_line" -ne 1 ]; then
  echo "perf medians: no 'perf gate: PASS' line (truncated or failed run)" >&2
  fail=1
fi
if [ "$fixture_line" -ne 1 ]; then
  echo "perf medians: no fixture line (fixture scale unproven)" >&2
  fail=1
fi

if [ "$fail" -ne 0 ]; then
  echo "perf medians: FAIL" >&2
  exit 1
fi
echo "perf medians: OK (5 measurements under calibrated ceilings)"
