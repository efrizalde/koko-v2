#!/usr/bin/env bash
# Exact contract warning ceiling.
#
# `exact check` exits 0 with warnings, so CI would silently accept
# new contract warnings (perf cliffs, colour/plural slips) forever.
# This gate fails when the warning count exceeds the ceiling.
#
# Ceiling is 1: the single remaining warning is the documented,
# bounded lower-row-lookup on shellDockRows (see
# docs/m9-transcript-composer.md). Lower the ceiling when it is
# fixed; raising it needs the same justification in that doc.
#
# Usage:
#   scripts/check-exact-warnings.sh            # run exact check
#   scripts/check-exact-warnings.sh LOGFILE    # parse a saved log
# Env: EXACT_BIN (default: exact on PATH),
#      EXACT_WARNING_CEILING (default: 1)
set -u

if [ $# -gt 1 ]; then
  echo "usage: check-exact-warnings.sh [LOGFILE]" >&2
  exit 2
fi

# No :- default: an explicitly empty ceiling is a caller bug,
# not a request for the default, and must not pass silently.
ceiling=${EXACT_WARNING_CEILING-1}
case "$ceiling" in
  ''|*[!0-9]*)
    echo "error: EXACT_WARNING_CEILING '$ceiling' is not a count" >&2
    exit 2 ;;
esac
# A ceiling beyond shell integer range makes [ -gt ] error out and
# the gate silently pass; no real warning count needs 10 digits.
if [ "${#ceiling}" -gt 9 ]; then
  echo "error: EXACT_WARNING_CEILING '$ceiling' is not a count" >&2
  exit 2
fi
# Set-but-empty EXACT_BIN is a caller bug, not the default
# binary: it used to surface as ': command not found' exit 127,
# indistinguishable from a broken exact install.
if [ -n "${EXACT_BIN+x}" ] && [ -z "$EXACT_BIN" ]; then
  echo "error: EXACT_BIN is set but empty" >&2
  exit 2
fi

# Read the logfile before cd so a relative path resolves against
# the caller's cwd, not the repo root.
if [ $# -ge 1 ]; then
  out=$(cat "$1") || exit 1
  status=0
fi
cd "$(dirname "$0")/.." || exit 1

if [ $# -ge 1 ]; then
  :
else
  out=$(cd apps/koko && "${EXACT_BIN-exact}" check app.contract 2>&1)
  status=$?
fi
printf '%s\n' "$out"

if [ "$status" -ne 0 ]; then
  echo "error: exact check failed (exit $status)" >&2
  exit "$status"
fi

# Empty output is no evidence a check ran: a truncated logfile,
# or EXACT_BIN pointing at /bin/true, would otherwise pass the
# ceiling with zero warnings by construction.
if [ -z "$(printf '%s' "$out" | tr -d ' \t\r\n')" ]; then
  echo "error: exact check produced no output; nothing was verified" >&2
  exit 1
fi

# Strip ANSI escapes and a UTF-8 BOM before counting: a log saved
# from a terminal (or a colour-forcing exact) prefixes each
# warning with ESC[...m, and '^warning' would count none of them.
# Count 'warning[' and 'warning:' alike, indented or not: if the
# diagnostic format drifts, the gate must keep counting warnings
# rather than silently counting zero of a new spelling.
esc=$(printf '\033')
bel=$(printf '\007')
bom=$(printf '\357\273\277')
nbsp=$(printf '\302\240')
zwsp=$(printf '\342\200\213')
zwnj=$(printf '\342\200\214')
zwj=$(printf '\342\200\215')
wj=$(printf '\342\201\240')
# The rest of the decoration family: Unicode spaces (U+2000-
# U+200A, U+202F, U+205F, U+3000, U+1680) separate the word
# from its colon exactly like NBSP, soft hyphen / Mongolian
# vowel separator / combining grapheme joiner / variation
# selector split the word itself like ZWSP, and a fullwidth
# colon is the same separator in a CJK-exported log. Each
# counted zero warnings before normalization.
uspace=$(printf '\342\200')
uspace_lo=$(printf '\200')
uspace_hi=$(printf '\212')
nnbsp=$(printf '\342\200\257')
mmsp=$(printf '\342\201\237')
idsp=$(printf '\343\200\200')
ogham=$(printf '\341\232\200')
shy=$(printf '\302\255')
mvs=$(printf '\341\240\216')
cgj=$(printf '\314\217')
vs16=$(printf '\357\270\217')
fwcolon=$(printf '\357\274\232')
# U+2028/U+2029 line/paragraph separators and U+0085 NEL are
# line breaks in exported logs: 'warning<U+2028>: x' split the
# word from its colon exactly like NBSP and counted zero.
lsep=$(printf '\342\200\250'); psep=$(printf '\342\200\251')
nel=$(printf '\302\205')
# Bidi controls (LRM/RLM/ALM, embeddings U+202A-U+202E,
# isolates U+2066-U+2069), variation selectors U+FE00-U+FE0E
# (VS16 above is U+FE0F) and combining diacriticals
# U+0300-U+036F split the diagnostic word itself exactly like
# ZWSP: "warn<U+202A>ing:", "warn<VS1>ing:" and
# "warnin<U+0301>g:" each counted zero warnings.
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
# C1 controls U+0080-U+009F (NEL above becomes a space first)
# split the word like C0 controls do. Fullwidth ASCII
# (U+FF01-U+FF5E, a CJK-exported log's whole alphabet, not
# just its colon) folds to ASCII: "ｗａｒｎｉｎｇ：５" counted
# zero warnings and its summary digit was invisible too.
# The fold is a generated sed program (one s||| per
# codepoint, literal UTF-8 bytes in the pattern).
c1=$(printf '\302'); c1_lo=$(printf '\200'); c1_hi=$(printf '\237')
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
# Cyrillic/Greek homoglyphs respell the diagnostic word
# itself: "w<U+0430>rning:" (Cyrillic a) and "warnin<U+0261>:"
# counted zero warnings, and a spliced "err<U+043E>r:" passed
# as no error at all. Fold the lookalikes to the ASCII letter
# they imitate (generated sed program, octal UTF-8 bytes).
# Unicode decimal digits do the same to the summary count:
# "warnings: <U+0665>" read as one diagnostic, so five
# passed a ceiling of 1. Fold every Nd digit block to ASCII.
hg_sed=""
for hg_pair in \
  320260:a 320262:b 320265:e 320267:3 320272:k 320274:m \
  320275:h 320276:o 320277:n 321200:p 321201:c 321202:t \
  321203:y 321205:x 321225:s 321226:i 321230:j 322273:h \
  320205:S 320206:I 320210:J 320220:A 320222:B 320225:E \
  320232:K 320234:M 320235:H 320236:O 320240:P 320241:C \
  320242:T 320245:X 322272:H \
  316261:a 316265:e 316267:n 316271:i 316272:k \
  316275:v \
  316277:o 311241:g 317200:n 317201:p 317202:u 317204:t \
  317205:u \
  317207:x 317211:w \
  316221:A 316222:B 316225:E 316226:Z 316227:H 316231:I \
  316232:K 316234:M 316235:N 316237:O 316241:P 316244:T \
  316245:Y 316247:X 316251:W; do
  hg_bytes=${hg_pair%:*}; hg_ch=${hg_pair##*:}
  printf -v hg_fmt '\\%s\\%s' "${hg_bytes:0:3}" "${hg_bytes:3:3}"
  printf -v hg_pat "$hg_fmt"
  hg_sed="${hg_sed}s|$hg_pat|$hg_ch|g;"
done
digit_sed=""
digit_sed_add() { # <codepoint> <digit>
  local digit_cp=$1 digit_fmt digit_pat
  if [ "$digit_cp" -lt 2048 ]; then
    printf -v digit_fmt '\\%03o\\%03o' \
      $((192 | (digit_cp >> 6))) $((128 | (digit_cp & 63)))
  elif [ "$digit_cp" -lt 65536 ]; then
    printf -v digit_fmt '\\%03o\\%03o\\%03o' \
      $((224 | (digit_cp >> 12))) \
      $((128 | ((digit_cp >> 6) & 63))) \
      $((128 | (digit_cp & 63)))
  else
    printf -v digit_fmt '\\%03o\\%03o\\%03o\\%03o' \
      $((240 | (digit_cp >> 18))) \
      $((128 | ((digit_cp >> 12) & 63))) \
      $((128 | ((digit_cp >> 6) & 63))) \
      $((128 | (digit_cp & 63)))
  fi
  printf -v digit_pat "$digit_fmt"
  digit_sed="${digit_sed}s|$digit_pat|$2|g;"
}
for digit_base in 1632 1776 1984 2406 2534 2662 2790 2918 \
    3046 3174 3302 3430 3664 3792 3872 4160 6112 6160 6470 \
    6608 6784 6800 6992 7088 7232 7248 8320 42528 43216 43264 \
    43472 43504 43600 44016 120782 120792 120802 120812 \
    120822; do
  for ((digit_i = 0; digit_i < 10; digit_i++)); do
    digit_sed_add $((digit_base + digit_i)) "$digit_i"
  done
done
# Superscript, subscript (base 8320 above) and circled digits
# are not Nd blocks, so no base covers them: "warnings: ⁵"
# and "warnings: ⑤" read as the one diagnostic the colon
# spelling counts, and five passed a ceiling of 1.
for digit_pair in 8304:0 185:1 178:2 179:3 8308:4 8309:5 \
    8310:6 8311:7 8312:8 8313:9 9450:0 9312:1 9313:2 \
    9314:3 9315:4 9316:5 9317:6 9318:7 9319:8 9320:9; do
  digit_sed_add "${digit_pair%:*}" "${digit_pair##*:}"
done
# CR is a line separator too: a terminal log's progress line
# overwritten by a warning ("building...\rwarning[a]: ...")
# is one physical line, and '^warning' counted none of it.
# OSC/DCS/APC string sequences (hyperlinks and friends) prefix
# a warning the same way CSI colour does.
# CSI is ESC[ + parameter bytes (0x30-0x3F: digits ; : < = > ?)
# + intermediate bytes (0x20-0x2F) + a final byte (0x40-0x7E).
# The old [0-9;?]* class missed the colon form truecolor SGR
# (ESC[38:2::255:0:0m) and private-parameter sequences
# (ESC[>4;2m): the surviving final 'm' sat directly before
# 'warning' and the count pattern needs a non-letter there, so
# every such warning counted as zero. Single-character Fe
# escapes (ESC M, ESC 7, ...) prefix a warning the same way.
# NBSP is a separator a terminal/log exporter substitutes for
# space ("warning<NBSP>: x" counted zero), zero-width
# joiners/spaces and a mid-line BOM split the diagnostic word
# itself; normalize all of them before counting.
# LC_ALL=C: the byte-range bracket below is not a character
# range in a UTF-8 locale, where sed silently matched none
# of the U+2000-U+200A spaces (CI's C.UTF-8 included).
clean=$(printf '%s\n' "$out" | tr '\r\013\014' '\n  ' \
  | LC_ALL=C sed -E -e "s/$esc[]PX^_][^$bel$esc]*($bel|$esc\\\\)//g" \
  | LC_ALL=C sed -e "s/$bom//g" -e "s/$nbsp/ /g" \
        -e "s/$zwsp//g" -e "s/$zwnj//g" -e "s/$zwj//g" -e "s/$wj//g" \
        -e "s/$uspace[$uspace_lo-$uspace_hi]/ /g" \
        -e "s/$nnbsp/ /g" -e "s/$mmsp/ /g" -e "s/$idsp/ /g" \
        -e "s/$ogham/ /g" -e "s/$fwcolon/:/g" \
        -e "s/$shy//g" -e "s/$mvs//g" -e "s/$cgj//g" -e "s/$vs16//g" \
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
  | LC_ALL=C sed -e "$hg_sed" -e "$digit_sed" \
  | tr -d '\001-\010\016-\037\177')
# C0 controls (except tab/VT/FF/CR, normalized above) and DEL
# split the diagnostic word exactly like ZWSP: "warn<SOH>ing:"
# and "warn<DEL>ing:" counted zero. Stripped last, after the
# ANSI passes: deleting ESC first would strand "[31m" directly
# before the word, where the count pattern needs a non-letter.
# The fullwidth fold runs only when its EF BC/BD byte prefix
# is present: 94 substitutions over every log is wasted work
# on the canonical ASCII output.
fw_a=$(printf '\357\274'); fw_b=$(printf '\357\275')
case "$clean" in
  *"$fw_a"*|*"$fw_b"*)
    clean=$(printf '%s\n' "$clean" | LC_ALL=C sed -e "$fw_sed") ;;
esac
# Whatever high bytes remain are not ASCII diagnostic text:
# a raw invalid byte (warn<0xFF>ing:, a Latin-1 NBSP/soft
# hyphen) or an unhandled Unicode letter/quote split the
# diagnostic word exactly like ZWSP and counted zero. The
# em/en dash and bullet/middot/ellipsis separators become
# their ASCII separator first; every other high byte is
# dropped, joining the ASCII it split. Message text loses
# its non-ASCII, which counting never needed.
emdash=$(printf '\342\200\224'); endash=$(printf '\342\200\223')
bullet=$(printf '\342\200\242'); middot=$(printf '\302\267')
ellipsis=$(printf '\342\200\246')
clean=$(printf '%s\n' "$clean" \
  | LC_ALL=C sed -e "s/$emdash/-/g" -e "s/$endash/-/g" \
        -e "s/$bullet/:/g" -e "s/$middot/:/g" \
        -e "s/$ellipsis/:/g" \
  | tr -d '\200-\377')
# Error diagnostics fail the gate even in logfile mode, where
# there is no exit status to propagate: a saved log of a failed
# check (errors, no warnings) would otherwise pass the ceiling
# with zero warnings by construction. Bracketed and
# space-before-colon spellings ([warning] / warning :) count
# too: they are the same diagnostic under format drift, and
# counting zero of them passes any ceiling by construction.
# Count occurrences, not lines: grep -c counted a line holding
# two diagnostics ("warning: a; warning: b", or adjacent
# "warning:warning:") once, so a spliced/compacted log passed
# the ceiling with warnings to spare. The awk scan consumes
# each whole diagnostic, including a bracketed code: the real
# format "warning[check.warning] finding: ..." is ONE warning,
# and rescanning inside the brackets counted its code as a
# second one.
count_diag() { # <error|warning|fatal>
  printf '%s\n' "$clean" | awk -v word="$1" '
    {
      line = tolower($0)
      # Dash/bang separators and a parenthesized code with no
      # colon ("warning - x", "warning! x", "warning (E123) x")
      # are the same diagnostic under format drift; counting
      # zero of them passed any ceiling by construction.
      # Plural / "(s)" per-diagnostic spellings ("warnings: x",
      # "error(s): boom") counted zero: only the summary forms
      # ("warnings: 5") were handled, so an error-only log in
      # that spelling passed any ceiling.
      # Period/comma/double-dash/em-dash separators
      # ("warning. x", "error, x", "warning -- x") are the
      # same diagnostic under format drift and counted zero.
      # Parenthesized/curly-braced levels ("(warning) x",
      # "{error} x"), an en-dash separator ("warning – x")
      # and a pipe separator ("warning|x") counted zero too.
      # Slash/greater/equals/tilde separators ("warning/ x",
      # "warning> x", "warning= x", "warning~ x"), a quoted
      # level ("'warning': x") and a hash prefix ("#warning x",
      # the preprocessor spelling) are the same diagnostic
      # under format drift and counted zero.
      # The hash spelling carries no separator at all
      # ("#warning message"), so it is its own alternative;
      # the hash stays in the main prefix for "#warning: x".
      # A dotted code (the real code shape, check.warning)
      # after the level counted zero in every wrapper but
      # brackets: "warning (check.x):", "warning <check.x>:",
      # "warning {check.x}:" and the bare "warning check.x:"
      # are the same diagnostic the bracketed form counts.
      # The @/# code prefixes ("warning @check.x:",
      # "warning #123:") did the same.
      # The remaining ASCII punctuation separators ("warning?
      # x", "warning& x", "warning* x", "warning% x",
      # "warning^ x", "warning+ x", "warning$ x",
      # "warning\\ x") and the labelled-noun spelling
      # ("warning message: x") counted zero, exactly like
      # the slash/greater spellings above.
      pat = "(^|[^a-z])(#" word "([ \t]|$)|" \
            "(\\[[ \t]*|\\([ \t]*|\\{[ \t]*|#[ \t]*)?" word \
            "[ \t]*(s|\\(s\\))?[ \t]*[\"\047]?[ \t]*" \
            "(\\]|\\[|\\)|\\}|:|;|!|\\.|,|\\||/|>|=|~|\\?|&|" \
            "%|\\^|\\*|\\+|\\$|\\\\|" \
            "[ \t]+(message|text|details?)[ \t]*:|" \
            "--|- |\342\200\224|\342\200\223[ \t]|" \
            "\\(([a-z0-9_-][a-z0-9_-]+|[a-rt-z0-9_-])\\)[ \t]*:?|" \
            "\\([a-z0-9_-]+(\\.[a-z0-9_-]+)+\\)[ \t]*:?|" \
            "<[a-z0-9_-]+(\\.[a-z0-9_-]+)*>[ \t]*:?|" \
            "\\{[a-z0-9_-]+(\\.[a-z0-9_-]+)*\\}[ \t]*:?|" \
            "[@#][a-z0-9_-]+(\\.[a-z0-9_-]+)*[ \t]*:|" \
            "[a-z0-9_-]+(\\.[a-z0-9_-]+)+[ \t]*:))"
      while (match(line, pat)) {
        n++
        matched = substr(line, RSTART, RLENGTH)
        line = substr(line, RSTART + RLENGTH)
        if (substr(matched, length(matched)) == "[") {
          # Only a code-shaped bracket body is consumed: an
          # unconditional skip to the first ] swallowed every
          # diagnostic spliced inside it ("warning[a
          # warning: b warning: c]" counted once). A body
          # with spaces/colons is not a code, so scanning
          # resumes inside it and inner diagnostics count.
          close_at = index(line, "]")
          if (close_at > 0 &&
              substr(line, 1, close_at - 1) ~ \
                /^[a-z0-9_.-]+$/)
            line = substr(line, close_at + 1)
        }
      }
    }
    END { print n + 0 }'
}
# Summary spellings ("warnings: 5", "5 warnings generated",
# "errors: 2") carry the count with no per-diagnostic lines to
# count; a log in that format passed the ceiling with zero.
# The summary is a floor, not an addition: a log printing both
# diagnostics and their summary must not double-count.
count_summary() { # <warning|error>
  printf '%s\n' "$clean" | awk -v word="$1" '
    BEGIN {
      split("zero one two three four five six seven eight " \
            "nine ten eleven twelve thirteen fourteen " \
            "fifteen sixteen seventeen eighteen nineteen", \
            ones, " ")
      for (i in ones) val[ones[i]] = i - 1
      split("twenty thirty forty fifty sixty seventy " \
            "eighty ninety", tens, " ")
      for (i in tens) val[tens[i]] = (i + 1) * 10
      num_re = "(zero|one|two|three|four|five|six|seven|" \
        "eight|nine|ten|eleven|twelve|thirteen|fourteen|" \
        "fifteen|sixteen|seventeen|eighteen|nineteen|" \
        "twenty|thirty|forty|fifty|sixty|seventy|eighty|" \
        "ninety)([- ](one|two|three|four|five|six|seven|" \
        "eight|nine))?([ \t]+hundred)?([ \t]+thousand)?" \
        "([ \t]+(and[ \t]+)?(twenty|thirty|forty|fifty|" \
        "sixty|seventy|eighty|ninety)([- ](one|two|three|" \
        "four|five|six|seven|eight|nine))?)?"
    }
    # Value of the spelled-out number in a matched segment:
    # tokens before the first number word are the label, the
    # first non-number token after it ends the number.
    function hexval(s,   v, i, q) {
      v = 0
      for (i = 1; i <= length(s); i++) {
        q = index("0123456789abcdef", substr(s, i, 1))
        if (q == 0) return 0
        v = v * 16 + q - 1
      }
      return v
    }
    function radixval(s, base,   v, i, q) {
      v = 0
      for (i = 1; i <= length(s); i++) {
        q = index("0123456789abcdef", substr(s, i, 1))
        if (q == 0 || q - 1 >= base) return 0
        v = v * base + q - 1
      }
      return v
    }
    # Roman-numeral summary value, or 0 when the token is not
    # a well-formed numeral (a repeated v/l/d, four repeats
    # of i/x/c/m, or a subtractive pair outside iv/ix/xl/xc/
    # cd/cm): "warnings: V" read as the one diagnostic the
    # colon spelling counts, so five passed a ceiling of 1.
    function romanval(s,   v, i, c, n, prev, run) {
      v = 0; prev = 0; run = 0
      for (i = length(s); i >= 1; i--) {
        c = substr(s, i, 1)
        n = (c == "i") ? 1 : (c == "v") ? 5 : (c == "x") ? 10 : \
            (c == "l") ? 50 : (c == "c") ? 100 : \
            (c == "d") ? 500 : 1000
        if (n < prev) {
          if (!((n == 1 && (prev == 5 || prev == 10)) || \
                (n == 10 && (prev == 50 || prev == 100)) || \
                (n == 100 && (prev == 500 || prev == 1000))))
            return 0
          v -= n; run = 0
        } else {
          run = (n == prev) ? run + 1 : 1
          if (run > 3) return 0
          if (run > 1 && (n == 5 || n == 50 || n == 500))
            return 0
          v += n
        }
        prev = n
      }
      return v
    }
    function parse_num(s,   n, tok, i, total, cur, started) {
      n = split(s, tok, /[^a-z]+/)
      total = 0; cur = 0; started = 0
      for (i = 1; i <= n; i++) {
        if (tok[i] in val) { cur += val[tok[i]]; started = 1 }
        else if (tok[i] == "hundred" && started) cur *= 100
        else if (tok[i] == "thousand" && started) {
          total += (cur ? cur : 1) * 1000; cur = 0
        } else if (tok[i] == "and" && started) continue
        else if (started) break
      }
      total += cur
      return (total > 999999999) ? 999999999 : total
    }
    {
      line = tolower($0)
      rest = line
      while (match(rest, "(^|[^a-z0-9])([0-9]+)[ \t]+" word "s?([^a-z]|$)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+/)) {
          num = substr(seg, RSTART, RLENGTH)
          # Cap absurd digit runs instead of overflowing awk
          # arithmetic into a small plausible count.
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word "s?[ \t]*[:=][ \t]*([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # "error(s): 2" / "2 warning(s)" / "warnings total: 5" /
      # "warning count: 5" / "5 total warnings" carry the
      # count with no per-diagnostic lines, exactly like the
      # spellings above; counting zero of them passed.
      rest = line
      while (match(rest, "(^|[^a-z])" word "\\(s\\)[ \t]*[:=][ \t]*([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z0-9])([0-9]+)[ \t]+" word "\\(s\\)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word "s?[ \t]+(total|count|tally)[ \t]*[:=][ \t]*([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z0-9])([0-9]+)[ \t]+total[ \t]+" word "s?([^a-z]|$)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # "warnings found: 5" is the same summary with the count
      # after a participle instead of directly after the word;
      # the other participles a summary prints (emitted,
      # reported, detected, generated, raised, produced,
      # logged, issued) and the tally label ("warning tally:
      # 5") counted zero in every labelled form.
      rest = line
      while (match(rest, "(^|[^a-z])" word "(s|\\(s\\))?[ \t]+(found|emitted|reported|detected|generated|raised|produced|logged|issued)[ \t]*[:=][ \t]*\\(?([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # "warnings (5)" carries the count parenthesized with
      # no colon; the per-diagnostic scan counted it as one
      # warning (the "(5)" read as a code), so five passed a
      # ceiling of 1.
      rest = line
      while (match(rest, "(^|[^a-z])" word "s?[ \t]*\\(([0-9]+)\\)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # "warnings - 5" / "errors – 2": the dash-separated
      # summary read as one dash diagnostic, so five passed
      # a ceiling of 1 exactly like "warnings (5)" did.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?[ \t]+(-|\342\200\223|\342\200\224)[ \t]*([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # Spelled-out counts ("five warnings generated",
      # "warnings: five", "warnings found: twenty-five")
      # carry the same summary with no digit to match; a log
      # in that spelling passed the ceiling with zero.
      rest = line
      while (match(rest, "(^|[^a-z])" num_re "[ \t]+" word \
                   "s?([^a-z]|$)")) {
        v = parse_num(substr(rest, RSTART, RLENGTH))
        if (v > best) best = v
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*\\(?[ \t]*" \
                   num_re "([^a-z]|$)")) {
        v = parse_num(substr(rest, RSTART, RLENGTH))
        if (v > best) best = v
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]+(found|emitted|reported|detected|generated|raised|produced|logged|issued)[ \t]*[:=][ \t]*" \
                   "\\(?[ \t]*" num_re "([^a-z]|$)")) {
        v = parse_num(substr(rest, RSTART, RLENGTH))
        if (v > best) best = v
        rest = substr(rest, RSTART + RLENGTH)
      }
      # The labelled spelled forms lagged the numeric ones:
      # "warning count: five", "warnings total five",
      # "warnings found five" and "five total warnings"
      # counted zero, so an error-only log in the first
      # spelling passed any ceiling.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]+(total|count|tally|found|emitted|reported|detected|generated|raised|produced|logged|issued)" \
                   "[ \t]*[:=]?[ \t]*(is[ \t]+)?" \
                   num_re "([^a-z]|$)")) {
        v = parse_num(substr(rest, RSTART, RLENGTH))
        if (v > best) best = v
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" num_re \
                   "[ \t]+total[ \t]+" word "s?([^a-z]|$)")) {
        v = parse_num(substr(rest, RSTART, RLENGTH))
        if (v > best) best = v
        rest = substr(rest, RSTART + RLENGTH)
      }
      # A bound/approx prefix on the count ("warnings: ~5",
      # "warnings: >5", "warnings: >=5", "warnings: #5")
      # matched no decimal pattern and read as the one
      # diagnostic the colon spelling counts.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*" \
                   "(~|>=|>|#)[ \t]*([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # Non-decimal summary counts ("warnings: 0x5",
      # "warnings: +5", "warnings: 1e1") matched no decimal
      # summary pattern and read as the one diagnostic the
      # colon spelling counts, so five/ten passed a ceiling
      # of 1. Repeat notation ("warning (x5)", "warnings x5")
      # did the same: "(x5)" read as a diagnostic code.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*0x([0-9a-f]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /0x[0-9a-f]+$/)) {
          num = substr(seg, RSTART + 2, RLENGTH - 2)
          v = (length(num) > 7) ? 999999999 : hexval(num)
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # A leading-dot mantissa ("warnings: .5e1") matched no
      # exponent pattern, which wanted a digit before the
      # point, and read as one diagnostic.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*\\+?" \
                   "([0-9]+(\\.[0-9]*)?|\\.[0-9]+)[eE][+-]?[0-9]+")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /([0-9]+(\.[0-9]*)?|\.[0-9]+)[eE][+-]?[0-9]+$/)) {
          v = substr(seg, RSTART, RLENGTH) + 0
          if (v > 999999999) v = 999999999
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*\\+([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # The repeat count after a bracketed code
      # ("warning[check.x] (x5)") matched neither repeat
      # pattern, which wanted the count right after the
      # word, and read as the one diagnostic the bracketed
      # spelling counts.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?([ \t]*\\[[a-z0-9_.-]+\\])?" \
                   "[ \t]*\\(x([0-9]+)\\)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /x[0-9]+\)$/)) {
          num = substr(seg, RSTART + 1, RLENGTH - 2)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?([ \t]*\\[[a-z0-9_.-]+\\])?" \
                   "[ \t]+x([0-9]+)([^a-z0-9]|$)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /x[0-9]+[^0-9]*$/)) {
          num = substr(seg, RSTART + 1)
          sub(/[^0-9].*$/, "", num)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # The same summary count wrapped or in another radix
      # ("warnings: (5)", "warnings: [5]", "warnings: \"5\"",
      # "warnings: 0b101", "warnings: 0o10") matched no
      # decimal pattern and read as the one diagnostic the
      # colon spelling counts, so five passed a ceiling of
      # 1 exactly like the 0x spelling did. So did the
      # lower-bound and repeat spellings "5+ warnings
      # generated", "warning *5" and "warning (5x)", and
      # the colon-less "warnings total 5" / "warning count
      # is 5" beside the colon forms already counted.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*" \
                   "[\\(\\[\\{\"\047]([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*0[bB]([01]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[01]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 30) ? 999999999 : radixval(num, 2)
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*0[oO]([0-7]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-7]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 10) ? 999999999 : radixval(num, 8)
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z0-9])([0-9]+)\\+[ \t]*" \
                   word "s?([^a-z]|$)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?[ \t]*\\*([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?[ \t]*\\(([0-9]+)x\\)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?[ \t]+(total|count|tally|found|emitted|reported|detected|generated|raised|produced|logged|issued)[ \t]+" \
                   "(is[ \t]+)?([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # Grouped digits ("warnings: 1,000", "warnings: 1_0",
      # "1,000 warnings") read as their first group: ten
      # and a thousand each passed a ceiling of 1 as the
      # one diagnostic / one summary the plain patterns saw.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?[ \t]*[:=][ \t]*" \
                   "([0-9][0-9,_]*[0-9])")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9][0-9,_]*[0-9]$/)) {
          num = substr(seg, RSTART, RLENGTH)
          gsub(/[,_]/, "", num)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z0-9])" \
                   "([0-9][0-9,_]*[0-9])[ \t]+" word \
                   "s?([^a-z]|$)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9][0-9,_]*[0-9]/)) {
          num = substr(seg, RSTART, RLENGTH)
          gsub(/[,_]/, "", num)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # The other thousands groupings (SI space, European dot,
      # Swiss apostrophe) read as their first group or as no
      # summary at all: "warnings: 1 000" and "warnings:
      # 1.000" passed a ceiling of 1 as the one diagnostic,
      # and "1 000 warnings" counted zero. Strict 3-digit
      # groups only, so "warnings: 1 5" stays one warning
      # beside a stray digit. (NBSP/thin-space groupings
      # normalize to the space spelling above.)
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "(s|\\(s\\))?([ \\t]+(total|count|tally))?" \
                   "[ \\t]*[:=][ \\t]*" \
                   "([0-9][0-9]?[0-9]?([ .\047][0-9][0-9][0-9])+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9][0-9]?[0-9]?([ .\047][0-9][0-9][0-9])+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          gsub(/[ .\047]/, "", num)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z0-9])" \
                   "([0-9][0-9]?[0-9]?([ .\047][0-9][0-9][0-9])+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        tail = substr(rest, RSTART + RLENGTH)
        if (tail ~ "^[ \\t]+" word "s?([^a-z]|$)") {
          if (match(seg, /[0-9][0-9]?[0-9]?([ .\047][0-9][0-9][0-9])+$/)) {
            num = substr(seg, RSTART, RLENGTH)
            gsub(/[ .\047]/, "", num)
            v = (length(num) > 9) ? 999999999 : num + 0
            if (v > best) best = v
          }
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # A wrapped count with no colon ("warnings [5]",
      # "warnings {5}", "warnings <5>") read as the one
      # bracket diagnostic, and a labelled parenthesized
      # count ("warnings (total 5)") as no diagnostic at
      # all; an arrow summary ("warnings -> 5") likewise.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?[ \t]*[\\[\\{<]([0-9]+)[\\]\\}>]")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?[ \t]*([:=][ \t]*)?\\([ \t]*" \
                   "(total|count|tally)[ \t]*[:=]?[ \t]*" \
                   "([0-9]+)[ \t]*\\)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s?[ \t]*(->|=>)[ \t]*([0-9]+)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+$/)) {
          num = substr(seg, RSTART, RLENGTH)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # A roman-numeral summary ("warnings: V", "errors:
      # XII") matched no decimal/spelled pattern and read as
      # the one diagnostic the colon spelling counts. Plural
      # only: the singular is a diagnostic message, and
      # "warning: x" is a message, not ten warnings.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "s[ \t]*[:=][ \t]*([ivxlcdm]+)([^a-z]|$)")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[ivxlcdm]+[^a-z]?$/)) {
          num = substr(seg, RSTART, RLENGTH)
          sub(/[^ivxlcdm].*$/, "", num)
          v = romanval(num)
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
      # A repeat count in words ("warning: x (repeated 5
      # times)", "warning repeated 5 times: x") is the
      # "(x5)" summary spelled out; it read as the one
      # diagnostic printed, so five passed a ceiling of 1.
      rest = line
      while (match(rest, "(^|[^a-z])" word \
                   "[^0-9]*repeated[ \t]+([0-9]+)[ \t]+times")) {
        seg = substr(rest, RSTART, RLENGTH)
        if (match(seg, /[0-9]+[ \t]+times$/)) {
          num = substr(seg, RSTART, RLENGTH)
          sub(/[^0-9].*$/, "", num)
          v = (length(num) > 9) ? 999999999 : num + 0
          if (v > best) best = v
        }
        rest = substr(rest, RSTART + RLENGTH)
      }
    }
    END { print best + 0 }'
}
errors=$(count_diag error)
# A fatal diagnostic is a failed check with no error line:
# "fatal: ..." alone passed the ceiling exactly like an
# error-only log did before errors were counted. The
# abbreviated spellings (warn:/err:) are the same diagnostics
# under format drift and counted zero of either.
fatals=$(count_diag fatal)
errs=$(count_diag err)
# Critical is the level above error in the same logging
# vocabularies (and crit its syslog abbreviation): a
# "critical: ..." / "crit: ..." only log passed the ceiling
# exactly like a fatal-only log did.
criticals=$(count_diag critical)
crits=$(count_diag crit)
# Severe (java.util.logging, above warning), alert/emergency
# (syslog, above crit) and exception are the same failed-check
# levels in other vocabularies: a log in only those spellings
# passed the ceiling exactly like a critical-only log did.
severes=$(count_diag severe)
alerts=$(count_diag alert)
emergencies=$(count_diag emergency)
exceptions=$(count_diag exception)
# Fail/failure/failed/problem are the verdict vocabulary
# other gates print ("FAIL: ...", "failure: ...",
# "problem: ..."): a log in only those spellings, with no
# warning line, passed the ceiling with zero of everything
# counted above.
fails=$(count_diag fail)
failures=$(count_diag failure)
faileds=$(count_diag failed)
problems=$(count_diag problem)
# Danger/hazard are the error level in alert vocabularies,
# and aborted/crash/timeout the verdict a killed check
# prints: a log in only those spellings passed the ceiling
# exactly like a problem-only log did.
dangers=$(count_diag danger)
hazards=$(count_diag hazard)
aborteds=$(count_diag aborted)
crashes=$(count_diag crash)
timeouts=$(count_diag timeout)
# A bare verdict with no separator ("check failed", "BUILD
# FAILED", a lone "FAILED" line) matched no diagnostic
# spelling, which all want punctuation after the word, and
# passed the ceiling with zero of everything counted above.
bare_verdicts=$(printf '%s\n' "$clean" | awk '
  {
    line = tolower($0)
    while (match(line, "(^|[^a-z])(check|build|gate|exact|compilation|tests?)[ \t]+(failed|failure)([^a-z]|$)|^[ \t]*(failed|failure)[ \t]*[.!]?$")) {
      n++
      line = substr(line, RSTART + RLENGTH)
    }
  }
  END { print n + 0 }')
# A crashed check saved to a log ("panic: ...", "thread ...
# panicked at ...") has no error diagnostic either and passed
# the ceiling exactly like a fatal-only log.
panics=$(printf '%s\n' "$clean" | awk '
  {
    line = tolower($0)
    while (match(line, "(^|[^a-z])panic[ \t]*[:!.]|(^|[^a-z])panicked([ \t]+at([^a-z]|$)|[ \t]*[:!.])|(^|[^a-z])traceback([ \t]*[:!.]|[ \t]+\\()")) {
      n++
      line = substr(line, RSTART + RLENGTH)
    }
  }
  END { print n + 0 }')
errors=$((errors + fatals + errs + criticals + crits + severes \
  + alerts + emergencies + exceptions + fails + failures \
  + faileds + problems + dangers + hazards + aborteds \
  + crashes + timeouts + bare_verdicts + panics))
error_summary=$(count_summary error)
[ "$error_summary" -gt "$errors" ] && errors=$error_summary
if [ "$errors" -gt 0 ]; then
  echo "error: exact check reported $errors error(s)" >&2
  exit 1
fi
count=$(count_diag warning)
warns=$(count_diag warn)
# Caution/notice are the warning level in other vocabularies
# (notice is syslog's level below warning, caution the same
# diagnostic renamed): a log in only those spellings, per-
# diagnostic or summary ("cautions: 5"), passed the ceiling
# exactly like a warn-only log did.
cautions=$(count_diag caution)
notices=$(count_diag notice)
# Advisory is the warning level in security/lint
# vocabularies: an advisory-only log passed the ceiling
# exactly like a caution-only log did.
advisories=$(count_diag advisory)
count=$((count + warns + cautions + notices + advisories))
warning_summary=$(count_summary warning)
# The warn abbreviation got per-diagnostic counting but no
# summary floor: "warns: 5" / "warn count: 5" / "5 warns"
# read as one diagnostic and passed a ceiling of 1, exactly
# like the caution/notice summaries below once did.
warn_summary=$(count_summary warn)
[ "$warn_summary" -gt "$warning_summary" ] && \
  warning_summary=$warn_summary
caution_summary=$(count_summary caution)
notice_summary=$(count_summary notice)
# The plural is advisories, not advisorys: scan both stems
# so "advisories: 5" floors like "advisory: x" counts.
advisory_summary=$(count_summary advisory)
advisories_summary=$(count_summary advisorie)
[ "$advisories_summary" -gt "$advisory_summary" ] && \
  advisory_summary=$advisories_summary
[ "$caution_summary" -gt "$warning_summary" ] && \
  warning_summary=$caution_summary
[ "$notice_summary" -gt "$warning_summary" ] && \
  warning_summary=$notice_summary
[ "$advisory_summary" -gt "$warning_summary" ] && \
  warning_summary=$advisory_summary
[ "$warning_summary" -gt "$count" ] && count=$warning_summary
echo "exact check warnings: $count (ceiling $ceiling)"
if [ "$count" -gt "$ceiling" ]; then
  echo "error: $count exact warnings exceed ceiling $ceiling;" >&2
  echo "fix the new warning(s) or justify raising the ceiling in" >&2
  echo "docs/m9-transcript-composer.md and this script." >&2
  exit 1
fi
