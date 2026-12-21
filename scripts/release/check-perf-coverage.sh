#!/usr/bin/env bash
# Guard the perf gate's coverage against silent shrinkage.
#
# The CI perf job gates on perf_gate's exit code only, so
# deleting or renaming a measurement, loosening a budget
# constant, or dropping the CI step would keep every check
# green while measuring less. This script cross-checks the
# places that must agree:
#
#   crates/koko-core/examples/perf_gate.rs  (what is measured)
#   scripts/release/check-perf-medians.sh   (calibrated ceilings)
#   docs/release-perf-gate.md               (what is claimed)
#   .github/workflows/ci.yml                (what CI runs)
#
# plus measure-idle.sh's defaults against the documented idle
# procedure, and the doc's honesty markers for what is NOT
# measured (painted scroll, value_gate) and what is (the
# medians ceilings wired into CI). It measures nothing
# itself; painted scroll and windowed idle still need a real host
# (docs/release-perf-gate.md).
#
# Usage: check-perf-coverage.sh [repo-root]
# Exit 1 lists every disagreement; fix the code, the doc, and
# this script's canonical list together, in one commit.
set -u

if [ $# -gt 1 ]; then
  echo "usage: check-perf-coverage.sh [repo-root]" >&2
  exit 2
fi
# No :- default: an explicit empty root checked the real repo
# and passed, whatever tree the caller meant to guard.
if [ $# -eq 1 ] && [ -z "$1" ]; then
  echo "error: repo root is empty" >&2
  exit 2
fi
root="${1:-$(cd "$(dirname "$0")/../.." && pwd)}"
gate_rs="$root/crates/koko-core/examples/perf_gate.rs"
doc="$root/docs/release-perf-gate.md"
ci="$root/.github/workflows/ci.yml"
idle="$root/scripts/release/measure-idle.sh"
medians="$root/scripts/release/check-perf-medians.sh"

fail=0
need() { # <file> <fixed-string> <what>
  if [ ! -f "$1" ]; then
    echo "perf coverage: missing file $1" >&2
    fail=1
  elif ! grep -qF -- "$2" "$1"; then
    echo "perf coverage: $3 -- '$2' not in ${1#"$root"/}" >&2
    fail=1
  fi
}
# Strip full-line and trailing comments (Rust //, shell #).
# A trailing comment carrying the guarded text while the code
# beside it shrank (const TURNS = 50; // const TURNS = 500;)
# is the same silent shrinkage as commenting the line out.
strip_comments() {
  # Quote-aware: a # inside quotes is text, not a comment, so
  # 'echo "x #"; seconds=5' truncated at the quoted # and the
  # reassignment after it was never counted. // is not a shell
  # comment at all ('echo //x; seconds=5' hid the same way).
  # A # starts a comment only at a word boundary (line start
  # or after whitespace/;/|/&/() outside quotes; ${x#y}, $#,
  # foo#bar and >#file keep their #. $'...' escapes its
  # quotes like a basic string; plain '...' does not.
  awk '
    BEGIN { in_sq = 0; in_dq = 0; ansi = 0 }
    {
      out = ""; i = 1; n = length($0)
      while (i <= n) {
        c = substr($0, i, 1)
        if (in_sq) {
          out = out c
          if (ansi && c == "\\" && i < n) {
            out = out substr($0, i + 1, 1); i += 2; continue
          }
          if (c == "\047") { in_sq = 0; ansi = 0 }
          i++; continue
        }
        if (in_dq) {
          out = out c
          if (c == "\\" && i < n) {
            out = out substr($0, i + 1, 1); i += 2; continue
          }
          if (c == "\"") in_dq = 0
          i++; continue
        }
        if (c == "\\" && i < n) {
          out = out substr($0, i, 2); i += 2; continue
        }
        if (c == "\047") {
          in_sq = 1
          ansi = (i > 1 && substr($0, i - 1, 1) == "$")
          out = out c; i++; continue
        }
        if (c == "\"") { in_dq = 1; out = out c; i++; continue }
        if (c == "#") {
          prev = (i > 1) ? substr($0, i - 1, 1) : ""
          if (prev == "" || prev ~ /[ \t;|&()]/) break
        }
        out = out c; i++
      }
      print out
    }
  ' "$1"
}
# YAML comments, quote-aware like strip_comments: a # inside
# a quoted scalar is text, so a flow mapping
# 'env: { NOTES: "a #", BASH_ENV: /tmp/evil.sh }' truncated
# at the quoted # and the hook after it was never seen.
# A quote only opens a scalar where YAML allows one to start
# (after whitespace/:/[/{/,, or a list dash), so an
# apostrophe in a plain scalar (don't) opens nothing; a #
# starts a comment only at line start or after whitespace.
yaml_code() { # [file] (default stdin)
  awk '
    {
      out = ""; i = 1; n = length($0); q = ""
      while (i <= n) {
        c = substr($0, i, 1)
        if (q != "") {
          out = out c
          if (q == "\"" && c == "\\" && i < n) {
            out = out substr($0, i + 1, 1); i += 2; continue
          }
          if (c == q) {
            if (q == "\047" && substr($0, i + 1, 1) == "\047") {
              out = out "\047"; i += 2; continue
            }
            q = ""
          }
          i++; continue
        }
        if (c == "\"" || c == "\047") {
          prev = (i > 1) ? substr($0, i - 1, 1) : ""
          if (prev == "" || prev ~ /[ \t:[{,-]/) q = c
          out = out c; i++; continue
        }
        if (c == "#") {
          prev = (i > 1) ? substr($0, i - 1, 1) : ""
          if (prev == "" || prev ~ /[ \t]/) break
        }
        out = out c; i++
      }
      print out
    }
  ' "$@"
}
# Rust block comments nest and span lines: a measurement
# label left inside /* ... */ while the measurement itself
# was renamed counted as present, exactly like the //
# spelling strip_comments already removes. Strip block
# comments (depth-aware, string/line-comment aware, newlines
# preserved so line anchoring holds) for Rust files only;
# shell has no block comments, and /* in a guarded shell
# script is code whose removal could hide a reassignment.
# Char literals and raw strings are string state too: a
# '"' char literal (or a lone quote inside r#"..."#) left
# the scanner believing it was inside a string for the rest
# of the file, so every later /* ... */ survived stripping
# and a renamed measurement's old label inside one counted
# as present.
strip_rust_comments() {
  awk '
    BEGIN { depth = 0; in_str = 0; in_line = 0; in_raw = 0 }
    {
      out = ""; i = 1; n = length($0)
      while (i <= n) {
        c = substr($0, i, 1); d = substr($0, i, 2)
        if (depth > 0) {
          if (d == "/*") { depth++; i += 2 }
          else if (d == "*/") { depth--; i += 2 }
          else i++
          continue
        }
        if (in_line) break
        if (in_raw) {
          if (c == "\"") {
            hashes = 0
            while (substr($0, i + 1 + hashes, 1) == "#") hashes++
            if (hashes >= raw_hashes) {
              out = out substr($0, i, 1 + raw_hashes)
              i += 1 + raw_hashes; in_raw = 0; continue
            }
          }
          out = out c; i++; continue
        }
        if (in_str) {
          out = out c
          if (c == "\\") { out = out substr($0, i + 1, 1); i += 2; continue }
          if (c == "\"") in_str = 0
          i++; continue
        }
        if (d == "//") { in_line = 1; break }
        if (d == "/*") { depth = 1; i += 2; continue }
        # Raw string opener: r"..." / r#"..."# / br##"..."##,
        # not glued to an identifier (r#type is a raw ident).
        prev = (i > 1) ? substr($0, i - 1, 1) : ""
        if ((c == "r" || c == "b" || c == "c") &&
            prev !~ /[A-Za-z0-9_]/) {
          j = i
          if (c == "b" || c == "c") j++
          if (substr($0, j, 1) == "r") {
            k = j + 1; hashes = 0
            while (substr($0, k, 1) == "#") { hashes++; k++ }
            if (substr($0, k, 1) == "\"") {
              out = out substr($0, i, k - i + 1)
              i = k + 1; in_raw = 1; raw_hashes = hashes
              continue
            }
          }
        }
        # Char literal (lifetimes do not match: no closing
        # quote after one char/escape).
        if (c == "'\''" &&
            match(substr($0, i),
              /^'\''(\\u\{[0-9a-fA-F_]+\}|\\x[0-9a-fA-F][0-9a-fA-F]|\\.|[^'\''\\])'\''/)) {
          out = out substr($0, i, RLENGTH); i += RLENGTH; continue
        }
        if (c == "\"") in_str = 1
        out = out c; i++
      }
      in_line = 0
      print out
    }
  ' "$1"
  # No second grep/sed pass: the awk above already removed
  # // and /* */ comments, and a quote-blind sed pass after
  # it truncated 'let _s = "x //"; let TURNS = 5;' (or the
  # "x #" spelling) at the quoted marker, hiding the shadow
  # declaration behind it. # is not a Rust comment.
}
strip_for() { # <file>: comment stripper for its language
  case "$1" in
    *.rs) strip_rust_comments "$1" ;;
    *) strip_comments "$1" ;;
  esac
}
need_code() { # <file> <fixed-string> <what>: like need, but a
  # commented-out line does not count -- commenting out the
  # measurement/budget/default is exactly the silent shrinkage
  # this script exists to catch, and the text would still grep.
  if [ ! -f "$1" ]; then
    echo "perf coverage: missing file $1" >&2
    fail=1
  elif ! strip_for "$1" | grep -qF -- "$2"; then
    echo "perf coverage: $3 -- '$2' not in ${1#"$root"/} (outside comments)" >&2
    fail=1
  fi
}
need_code_re() { # <file> <extended-regex> <what>: anchored
  # variant of need_code. A fixed-string search counts the
  # guarded text inside a string literal beside shrunken code
  # (const TURNS = 50; const _S = "const TURNS: i64 = 500;";)
  # exactly like a trailing comment; anchoring to the line
  # shape the declaration actually has closes that spelling.
  if [ ! -f "$1" ]; then
    echo "perf coverage: missing file $1" >&2
    fail=1
  elif ! strip_for "$1" | grep -qE -- "$2"; then
    echo "perf coverage: $3 -- /$2/ not in ${1#"$root"/} (outside comments)" >&2
    fail=1
  fi
}
forbid() { # <file> <fixed-string> <what>
  if [ ! -f "$1" ]; then
    echo "perf coverage: missing file $1" >&2
    fail=1
  elif grep -qF -- "$2" "$1"; then
    echo "perf coverage: $3 -- '$2' present in ${1#"$root"/}" >&2
    fail=1
  fi
}
need_count() { # <file> <fixed-string> <count> <what>
  local got=0
  if [ -f "$1" ]; then
    got=$(strip_for "$1" | grep -oF -- "$2" | wc -l)
    got=${got//[[:space:]]/}
  fi
  if [ "$got" -ne "$3" ]; then
    echo "perf coverage: $4 -- '$2' x$got in ${1#"$root"/}, want x$3" >&2
    fail=1
  fi
}

# YAML double-quoted escapes in a key are still that key:
# "continue\u002don\u002derror": true, "i\U00000066": false,
# a workflow env "BASH\x5fENV", or a second "per\u0066": job
# decode to the guarded spellings for the YAML reader while
# every key grep below saw a different word -- the job was
# neutralized (or replaced under a last-wins reader) with all
# guarded text intact. Normalize ci.yml once, decoding
# \xXX / \uXXXX / \UXXXXXXXX escapes that yield a key
# character ([A-Za-z0-9_-]) inside double-quoted strings
# only: single-quoted strings have no escapes, and escapes
# yielding punctuation stay encoded (a \u003a inside a quoted
# key is part of that key, not its colon). A quote only opens
# a string where YAML allows one to start, so an apostrophe
# in a plain scalar (don't) cannot suppress decoding of a
# later key on the line. All checks below read the
# normalized copy; an honest escaped spelling of a guarded
# value (runs-on: "ubuntu\u002d24.04") decodes to the
# canonical text it actually names.
ci_norm=""
doc_norm=""
trap '[ -n "$ci_norm" ] && rm -f "$ci_norm"; [ -n "$doc_norm" ] && rm -f "$doc_norm"' EXIT
if [ -f "$ci" ]; then
  ci_norm=$(mktemp "${TMPDIR:-/tmp}/koko-perf-ci.XXXXXX") || ci_norm=""
  if [ -z "$ci_norm" ] || ! awk '
    function hexval(s,   v, i, q) {
      v = 0
      for (i = 1; i <= length(s); i++) {
        q = index("0123456789abcdef", tolower(substr(s, i, 1)))
        if (q == 0) return -1
        v = v * 16 + q - 1
      }
      return v
    }
    function decode(s,   out, i, c, n, w, code, prev, q) {
      out = ""; i = 1
      while (i <= length(s)) {
        c = substr(s, i, 1)
        prev = (i > 1) ? substr(s, i - 1, 1) : ""
        if ((c == "\"" || c == "\047") &&
            (prev == "" || prev ~ /[ \t\[{,:-]/)) {
          q = c; out = out c; i++
          while (i <= length(s)) {
            c = substr(s, i, 1)
            if (q == "\"" && c == "\\") {
              n = substr(s, i + 1, 1)
              w = (n == "x") ? 2 : (n == "u") ? 4 : \
                  (n == "U") ? 8 : 0
              if (w > 0) {
                code = hexval(substr(s, i + 2, w))
                if (code >= 48 && code <= 57 || \
                    code >= 65 && code <= 90 || \
                    code >= 97 && code <= 122 || \
                    code == 45 || code == 95) {
                  out = out sprintf("%c", code)
                  i += 2 + w; continue
                }
              }
              out = out substr(s, i, 2); i += 2; continue
            }
            out = out c; i++
            if (c == q) {
              # Doubled single quote is an escaped quote, not
              # the end of the string.
              if (q == "\047" && substr(s, i, 1) == "\047") {
                out = out "\047"; i++; continue
              }
              break
            }
          }
          continue
        }
        out = out c; i++
      }
      return out
    }
    { print decode($0) }
  ' "$ci" > "$ci_norm"; then
    echo "perf coverage: cannot normalize ci.yml; gate keys unverified" >&2
    fail=1
  else
    ci=$ci_norm
  fi
fi

# HTML comments are not doc claims: an honesty marker or a
# ceiling-table row moved inside <!-- ... --> kept every
# need() substring while no reader of the rendered doc saw
# it, exactly like a commented-out CI step. A fenced code
# block is example text the same way (the changelog gate in
# dry-run.sh already treats it so): a marker whose only
# occurrence sat in a ``` fence passed here, and a <!--
# inside a fence opened a comment that swallowed real
# claims after it. Normalize the doc once, stripping HTML
# comments (multi-line and unterminated included, as a
# renderer treats them) and fenced blocks; all doc checks
# below read the normalized copy.
if [ -f "$doc" ]; then
  doc_norm=$(mktemp "${TMPDIR:-/tmp}/koko-perf-doc.XXXXXX") || doc_norm=""
  if [ -z "$doc_norm" ] || ! awk '
    BEGIN { in_comment = 0; fence = "" }
    function fence_run(line,   s, i, c, run) {
      s = line; i = 0
      while (substr(s, 1, 1) == " " && i < 4) { s = substr(s, 2); i++ }
      if (i > 3) return 0
      c = substr(s, 1, 1)
      if (c != "`" && c != "~") return 0
      run = 0
      while (substr(s, run + 1, 1) == c) run++
      if (run < 3) return 0
      fr_char = c; fr_len = run; fr_rest = substr(s, run + 1)
      return run
    }
    {
      if (fence != "") {
        if (fence_run($0) && fr_char == fence &&
            fr_len >= fence_len && fr_rest ~ /^[ \t]*$/)
          fence = ""
        print ""
        next
      }
      if (!in_comment && fence_run($0) &&
          (fr_char == "~" || index(fr_rest, "`") == 0)) {
        fence = fr_char; fence_len = fr_len
        print ""
        next
      }
      out = ""; rest = $0
      while (length(rest) > 0) {
        if (in_comment) {
          end = index(rest, "-->")
          if (end == 0) { rest = ""; break }
          rest = substr(rest, end + 3); in_comment = 0
        } else {
          start = index(rest, "<!--")
          if (start == 0) { out = out rest; rest = ""; break }
          out = out substr(rest, 1, start - 1)
          rest = substr(rest, start + 4); in_comment = 1
        }
      }
      print out
    }
  ' "$doc" > "$doc_norm"; then
    echo "perf coverage: cannot normalize doc; doc claims unverified" >&2
    fail=1
  else
    doc=$doc_norm
  fi
fi

# The workflow must trigger on pull requests: dropping the
# pull_request trigger keeps every job/step text below while
# the gate never runs on the changes it exists to gate.
# Block form ('  pull_request:') and inline form
# ('on: [push, pull_request]') both count; a commented trigger
# does not -- including a trailing comment ('on: push #
# pull_request' is push-only and satisfied the grep before).
# The inline form needs a word boundary: 'on: [push,
# pull_request_target]' contains the substring while running
# in the base-repo context on base code, never on the PR's
# changes (pull_request_review and friends likewise).
if [ -f "$ci" ] &&
   ! yaml_code "$ci" |
     grep -qE '^[[:space:]]*["'\'']?pull_request["'\'']?[[:space:]]*:|^on:.*pull_request([^_a-z]|$)'; then
  echo "perf coverage: ci.yml has no pull_request trigger; gate never runs on PRs" >&2
  fail=1
fi
# A pull_request trigger filtered to a branch/path/type set
# that never matches keeps the trigger text while the gate
# never runs on the PRs it gates. Any filter child under
# pull_request (block or flow spelling) narrows it.
if [ -f "$ci" ]; then
  pr_block=$(yaml_code "$ci" |
    awk '
      /^  ["'\'']?pull_request["'\'']?[[:space:]]*:/ { f = 1; print; next }
      f && /^  [^ ]/ { exit }
      f && /^[^ ]/ { exit }
      f { print }
    ')
  if printf '%s\n' "$pr_block" |
       grep -qE "(^[[:space:]]*(-[[:space:]]*)?|[{,][[:space:]]*)[\"']?(branches|branches-ignore|paths|paths-ignore|types)[\"']?[[:space:]]*:" ||
     yaml_code "$ci" |
       grep -qE '^on:.*pull_request[^}]*[{,][[:space:]]*["'\'']?(branches|branches-ignore|paths|paths-ignore|types)["'\'']?[[:space:]]*:'; then
    echo "perf coverage: pull_request trigger is filtered; gate may not run on PRs" >&2
    fail=1
  fi
  # Workflow-level defaults/env apply to the perf job too: a
  # top-level defaults.run.shell neutralizes the exact run:
  # lines exactly like a job-level one, a top-level
  # working-directory moves them off the tree, and a PATH in
  # env (any level) shadows the cargo/bash the steps name.
  top_block() { # <key>: top-level block incl. flow-style line
    yaml_code "$ci" |
      awk -v key="$1" '
        $0 ~ "^[\"'\'']?" key "[\"'\'']?[[:space:]]*:" { f = 1; print; next }
        f && /^[^ ]/ { exit }
        f { print }
      '
  }
  if top_block defaults |
       grep -qE "(^[[:space:]]*(-[[:space:]]*)?|[{,][[:space:]]*)[\"']?(shell|working-directory)[\"']?[[:space:]]*:"; then
    echo "perf coverage: workflow defaults set shell/working-directory; gate may not run" >&2
    fail=1
  fi
  if top_block env |
       grep -qE "(^[[:space:]]*(-[[:space:]]*)?|[{,][[:space:]]*)[\"']?PATH[\"']?[[:space:]]*:"; then
    echo "perf coverage: workflow env sets PATH; gate commands may be shadowed" >&2
    fail=1
  fi
  # RUSTFLAGS/RUSTC in env recompile the gate with different
  # codegen (opt-level/target-cpu) or a different compiler
  # while every step text stays; ceilings calibrated on the
  # pinned toolchain then measure another build.
  # BASH_ENV is sourced by the non-interactive bash running
  # the medians step (it can exit 0 before the script runs),
  # LD_PRELOAD/LD_LIBRARY_PATH/LD_AUDIT and DYLD_* inject
  # into or re-resolve libraries for cargo/bash,
  # NODE_OPTIONS injects into the JS setup actions, and a rustc
  # wrapper replaces the compiler the gate builds with; any
  # of them in env keeps every guarded step text while
  # changing what executes. RUSTUP_TOOLCHAIN overrides the
  # pinned toolchain step outright, RUSTUP_HOME/CARGO_HOME/
  # HOME relocate the toolchain and cargo config it reads,
  # CARGO_BUILD_TARGET changes what is built, and
  # CARGO_PROFILE_* rewrites the release profile (opt-level,
  # lto, codegen-units) the ceilings were calibrated under.
  # CARGO_BUILD_RUSTC names another compiler outright (the
  # wrapper spellings were guarded, the direct one was not),
  # CARGO_TARGET_<triple>_RUSTFLAGS/_LINKER/_RUNNER recompile
  # or re-execute per-target, RUSTC_BOOTSTRAP and
  # CARGO_UNSTABLE_* unlock uncalibrated compiler/cargo
  # behaviour: each kept every guarded step text while
  # changing the build. (CARGO_INCREMENTAL is set to "0" by
  # the workflow itself, the calibrated setting, so the
  # name alone is not a hook.)
  if top_block env |
       grep -qE "(^[[:space:]]*(-[[:space:]]*)?|[{,][[:space:]]*)[\"']?(BASH_ENV|ENV|LD_PRELOAD|LD_LIBRARY_PATH|LD_AUDIT|NODE_OPTIONS|DYLD_INSERT_LIBRARIES|DYLD_LIBRARY_PATH|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|CARGO_BUILD_RUSTC_WRAPPER|RUSTFLAGS|CARGO_BUILD_RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|RUSTDOCFLAGS|RUSTC|CARGO_TARGET_DIR|RUSTUP_TOOLCHAIN|RUSTUP_HOME|CARGO_HOME|CARGO_BUILD_TARGET|CARGO_PROFILE_[A-Z0-9_]+|CARGO_BUILD_RUSTC|RUSTC_BOOTSTRAP|CARGO_UNSTABLE_[A-Z0-9_]+|CARGO_TARGET_[A-Z0-9_]+_(RUSTFLAGS|LINKER|RUNNER)|HOME)[\"']?[[:space:]]*:"; then
    echo "perf coverage: workflow env sets a shell/loader/compiler hook; gate may not run" >&2
    fail=1
  fi
  # A YAML merge key imports an anchored mapping wholesale:
  # '<<: *bad' under the perf job (or top env/defaults) brings
  # continue-on-error/BASH_ENV/shell in with none of those
  # keys spelled where the greps above look. Anchors defined
  # for other jobs are fine; merging one anywhere in this
  # workflow is not a spelling this guard can see through.
  if yaml_code "$ci" |
       grep -qE "(^|[[:space:]{,])[\"']?<<[\"']?[[:space:]]*:"; then
    echo "perf coverage: ci.yml uses a YAML merge key; gate keys may be imported unseen" >&2
    fail=1
  fi
  # A duplicate mapping key is the same unseen import without
  # an anchor: a second top-level on:/env:/defaults:/jobs:
  # (or a second perf job under jobs:) is a definition every
  # block extraction above reads past -- the first env block
  # was checked for PATH while a second env: set it, and the
  # first perf job's steps were counted while a second perf:
  # replaced them under a last-wins YAML reader. Quoted keys
  # are the same key. Exactly one definition each.
  for dup_key in on env defaults jobs; do
    dup_n=$(yaml_code "$ci" |
      grep -cE "^[\"']?${dup_key}[\"']?[[:space:]]*:" || true)
    if [ "$dup_n" -gt 1 ]; then
      echo "perf coverage: ci.yml defines top-level '$dup_key:' $dup_n times; later definitions are unseen" >&2
      fail=1
    fi
  done
  dup_n=$(yaml_code "$ci" |
    grep -cE "^  [\"']?perf[\"']?[[:space:]]*:" || true)
  if [ "$dup_n" -gt 1 ]; then
    echo "perf coverage: ci.yml defines the perf job $dup_n times; later definitions are unseen" >&2
    fail=1
  fi
  # A workflow-level concurrency group queues or cancels
  # whole runs exactly like the job-level one guarded below:
  # 'concurrency: {group: x, cancel-in-progress: true}' at
  # the top level kept every perf-job key while a newer push
  # could cancel the run the gate was in.
  if [ -n "$(top_block concurrency)" ]; then
    echo "perf coverage: workflow has a top-level concurrency group; gate run may be cancelled" >&2
    fail=1
  fi
fi

# CI must actually run the gate, in release mode (debug timings
# would blow the half-frame budgets and mean nothing), inside
# the perf job itself -- not in a comment or another job -- and
# the job must not be neutralized with continue-on-error or a
# false condition while keeping the step text.
perf_job=""
if [ -f "$ci" ]; then
  perf_job=$(awk '
    /^  perf:/ { in_job = 1 }
    in_job && /^  [A-Za-z0-9_-]+:/ && !/^  perf:/ { exit }
    in_job { print }
  ' "$ci")
fi
if [ -z "$perf_job" ]; then
  echo "perf coverage: no perf job in .github/workflows/ci.yml" >&2
  fail=1
else
  # Commented-out steps keep the command text while running
  # nothing; only uncommented lines count as CI running the gate.
  # Strip YAML comments (full-line and trailing, e.g. a step
  # neutralized to 'run: # cargo run ...') before matching.
  perf_job_code=$(printf '%s\n' "$perf_job" | yaml_code)
  # A YAML block scalar (env: NOTES: |) holds plain text, not
  # steps: the two gate 'run:' lines inside one counted as
  # steps line-wise while CI ran neither. No block scalar is
  # legitimate in this job.
  if printf '%s\n' "$perf_job_code" |
       grep -qE ':[[:space:]]*[|>][+-]?[0-9]*[[:space:]]*$'; then
    echo "perf coverage: perf job has a block scalar; gate steps may be plain text" >&2
    fail=1
  fi
  # The step must be exactly the command, not a substring of
  # one: 'run: echo cargo run ... > perf-gate.log' kept every
  # guarded character while running nothing but echo.
  if ! printf '%s\n' "$perf_job_code" | grep -qE \
      '^[[:space:]]*(-[[:space:]]*)?run:[[:space:]]*cargo run --release -p koko-core --example perf_gate > perf-gate\.log[[:space:]]*$'; then
    echo "perf coverage: CI perf job does not run perf_gate to perf-gate.log" >&2
    fail=1
  fi
  if ! printf '%s\n' "$perf_job_code" | grep -qE \
      '^[[:space:]]*(-[[:space:]]*)?run:[[:space:]]*bash scripts/release/check-perf-medians\.sh perf-gate\.log[[:space:]]*$'; then
    echo "perf coverage: CI perf job does not run check-perf-medians" >&2
    fail=1
  fi
  # Any continue-on-error value other than a literal false
  # neutralizes the gate: bare/quoted/expression true, and
  # truthy expressions with no 'true' in them (1 == 1, !false)
  # alike. Only false spellings are provably inert.
  # YAML keys may be quoted ("if": false), spaced before the
  # colon (if : false), or a list item's first key (- if:
  # false); the bare-key spelling is only one of them.
  coe_bad=$(printf '%s\n' "$perf_job_code" |
    grep -E "^[[:space:]]*(-[[:space:]]*)?[\"']?continue-on-error[\"']?[[:space:]]*:" |
    grep -vE "continue-on-error[\"']?[[:space:]]*:[[:space:]]*(false|'false'|\"false\"|\\$\\{\\{[[:space:]]*false[[:space:]]*\\}\\})[[:space:]]*$" |
    head -1)
  if [ -n "$coe_bad" ]; then
    echo "perf coverage: perf job has continue-on-error; gate is advisory" >&2
    fail=1
  fi
  # Any condition in the perf job makes the gate conditional:
  # literal-comparison spellings (1 == 2, github.ref == 'never')
  # disable it with no falsy literal to enumerate. A gate that
  # only sometimes runs is not the gate the doc claims.
  if printf '%s\n' "$perf_job_code" |
       grep -qE "^[[:space:]]*(-[[:space:]]*)?[\"']?if[\"']?[[:space:]]*:"; then
    echo "perf coverage: perf job/step has an if: condition; gate is conditional" >&2
    fail=1
  fi
  # A strategy/matrix can shrink to zero jobs (empty include
  # list) and an environment can hold the job for approval
  # forever; both keep every step text while the gate does
  # not run. The perf job is one unconditional job.
  if printf '%s\n' "$perf_job_code" |
       grep -qE "^[[:space:]]*[\"']?(strategy|matrix|environment)[\"']?[[:space:]]*:"; then
    echo "perf coverage: perf job has strategy/matrix/environment; gate may not run" >&2
    fail=1
  fi
  # A custom shell neutralizes the exact run: lines above:
  # 'shell: echo {0}' prints the script path and exits 0, and
  # defaults.run.shell does it for every step at once. The
  # perf job needs no shell override; any shell: key (quoted,
  # spaced, list-item, or nested under defaults) is suspect.
  if printf '%s\n' "$perf_job_code" |
       grep -qE "^[[:space:]]*(-[[:space:]]*)?[\"']?shell[\"']?[[:space:]]*:"; then
    echo "perf coverage: perf job/step has a shell: override; gate may not run" >&2
    fail=1
  fi
  # A container image or a working-directory (job defaults or
  # step, block or flow spelling) runs the exact run: lines
  # somewhere other than the calibrated ubuntu runner/tree,
  # and a PATH in env shadows the cargo/bash they name; all
  # keep every guarded step text while changing what runs.
  if printf '%s\n' "$perf_job_code" |
       grep -qE "(^[[:space:]]*(-[[:space:]]*)?|[{,][[:space:]]*)[\"']?(container|working-directory)[\"']?[[:space:]]*:"; then
    echo "perf coverage: perf job has container/working-directory; gate may not run as calibrated" >&2
    fail=1
  fi
  if printf '%s\n' "$perf_job_code" |
       grep -qE "(^[[:space:]]*(-[[:space:]]*)?|[{,][[:space:]]*)[\"']?PATH[\"']?[[:space:]]*:"; then
    echo "perf coverage: perf job env sets PATH; gate commands may be shadowed" >&2
    fail=1
  fi
  if printf '%s\n' "$perf_job_code" |
       grep -qE "(^[[:space:]]*(-[[:space:]]*)?|[{,][[:space:]]*)[\"']?(BASH_ENV|ENV|LD_PRELOAD|LD_LIBRARY_PATH|LD_AUDIT|NODE_OPTIONS|DYLD_INSERT_LIBRARIES|DYLD_LIBRARY_PATH|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|CARGO_BUILD_RUSTC_WRAPPER|RUSTFLAGS|CARGO_BUILD_RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|RUSTDOCFLAGS|RUSTC|CARGO_TARGET_DIR|RUSTUP_TOOLCHAIN|RUSTUP_HOME|CARGO_HOME|CARGO_BUILD_TARGET|CARGO_PROFILE_[A-Z0-9_]+|CARGO_BUILD_RUSTC|RUSTC_BOOTSTRAP|CARGO_UNSTABLE_[A-Z0-9_]+|CARGO_TARGET_[A-Z0-9_]+_(RUSTFLAGS|LINKER|RUNNER)|HOME)[\"']?[[:space:]]*:"; then
    echo "perf coverage: perf job env sets a shell/loader/compiler hook; gate may not run" >&2
    fail=1
  fi
  # Ceilings are calibrated to ubuntu-24.04 runners: a
  # runs-on change (another OS, a self-hosted label that
  # never schedules) keeps every step text while the numbers
  # stop meaning what the doc claims, or the job never runs.
  runs_on=$(printf '%s\n' "$perf_job_code" |
    grep -E "^[[:space:]]*[\"']?runs-on[\"']?[[:space:]]*:" || true)
  if [ "$runs_on" != "    runs-on: ubuntu-24.04" ]; then
    echo "perf coverage: perf job runs-on is not exactly ubuntu-24.04" >&2
    fail=1
  fi
  # A uses: step is code too: a local action (or any extra
  # action) can rewrite perf_gate.rs, the medians checker, or
  # the toolchain before the guarded steps run, and the
  # rust-toolchain step's version is part of the calibration
  # (nightly/other codegen, same step text). Exactly the
  # three pinned setup actions, toolchain 1.100.1.
  uses_lines=$(printf '%s\n' "$perf_job_code" |
    grep -E "^[[:space:]]*(-[[:space:]]*)?[\"']?uses[\"']?[[:space:]]*:" || true)
  uses_count=$(printf '%s\n' "$uses_lines" | grep -c . || true)
  uses_bad=$(printf '%s\n' "$uses_lines" |
    grep -vE "^[[:space:]]*-[[:space:]]*uses:[[:space:]]*(actions/checkout@11d5960a326750d5838078e36cf38b85af677262|dtolnay/rust-toolchain@d915a31d3cb64096b97269d1c7dd6373c82e7d31|Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0)[[:space:]]*$" |
    head -1)
  if [ "$uses_count" -ne 3 ] || [ -n "$uses_bad" ]; then
    echo "perf coverage: perf job uses steps are not exactly the three pinned setup actions" >&2
    fail=1
  fi
  if ! printf '%s\n' "$perf_job_code" | grep -qE \
      '^[[:space:]]*toolchain:[[:space:]]*1\.100\.1[[:space:]]*$'; then
    echo "perf coverage: perf job toolchain is not pinned 1.100.1" >&2
    fail=1
  fi
  # A second toolchain: under the same with: (duplicate
  # mapping key) replaces the pinned one under a last-wins
  # reader while the pinned line still greps; exactly one.
  # The same duplicate-key import at job level: a second
  # steps:/env:/defaults: after the guarded block replaces
  # it wholesale ('steps: []' ran nothing at all).
  toolchain_count=$(printf '%s\n' "$perf_job_code" |
    grep -cE "^[[:space:]]*[\"']?toolchain[\"']?[[:space:]]*:" || true)
  if [ "$toolchain_count" -ne 1 ]; then
    echo "perf coverage: perf job toolchain defined $toolchain_count times, want 1" >&2
    fail=1
  fi
  for job_key in steps env defaults; do
    job_key_count=$(printf '%s\n' "$perf_job_code" |
      grep -cE "^    [\"']?${job_key}[\"']?[[:space:]]*:" || true)
    if [ "$job_key_count" -gt 1 ]; then
      echo "perf coverage: perf job defines '$job_key:' $job_key_count times; later definitions are unseen" >&2
      fail=1
    fi
  done
  # Any other run step can rewrite perf_gate.rs, the medians
  # checker, or perf-gate.log before the guarded steps run;
  # the perf job needs exactly the two gate steps.
  run_count=$(printf '%s\n' "$perf_job_code" |
    grep -cE "^[[:space:]]*(-[[:space:]]*)?[\"']?run[\"']?[[:space:]]*:" || true)
  if [ "$run_count" -ne 2 ]; then
    echo "perf coverage: perf job has $run_count run steps, want exactly 2" >&2
    fail=1
  fi
  # A checkout ref/path pins or relocates the tree the gate
  # measures: old code, or a subdirectory, under the same
  # step text. A checkout repository: swaps the whole tree
  # for another repo's default branch the same way.
  if printf '%s\n' "$perf_job_code" |
       grep -qE "(^[[:space:]]*(-[[:space:]]*)?|[{,][[:space:]]*)[\"']?(ref|path|repository)[\"']?[[:space:]]*:"; then
    echo "perf coverage: perf job sets a checkout ref/path/repository; gate may measure another tree" >&2
    fail=1
  fi
  # needs: makes the gate wait on another job: a failed,
  # skipped or never-scheduled need skips the perf job while
  # every step text stays. A job-level uses: turns it into a
  # reusable-workflow call whose steps are elsewhere, and a
  # job concurrency group can cancel it in favour of a newer
  # run. The perf job is one unconditional job.
  if printf '%s\n' "$perf_job_code" |
       grep -qE "^[[:space:]]*[\"']?(needs|concurrency)[\"']?[[:space:]]*:" ||
     printf '%s\n' "$perf_job_code" |
       grep -qE "^    [\"']?uses[\"']?[[:space:]]*:"; then
    echo "perf coverage: perf job has needs/uses/concurrency; gate may not run" >&2
    fail=1
  fi
  # Exactly one of each gate step, medians after perf_gate: a
  # medians step spliced before the gate step checks whatever
  # perf-gate.log was already in the tree, and a duplicate
  # step is a second, unreviewed spelling of the gate.
  gate_count=$(printf '%s\n' "$perf_job_code" | grep -cE \
    '^[[:space:]]*(-[[:space:]]*)?run:[[:space:]]*cargo run --release -p koko-core --example perf_gate > perf-gate\.log[[:space:]]*$' || true)
  medians_count=$(printf '%s\n' "$perf_job_code" | grep -cE \
    '^[[:space:]]*(-[[:space:]]*)?run:[[:space:]]*bash scripts/release/check-perf-medians\.sh perf-gate\.log[[:space:]]*$' || true)
  gate_line=$(printf '%s\n' "$perf_job_code" | grep -nE \
    '^[[:space:]]*(-[[:space:]]*)?run:[[:space:]]*cargo run --release -p koko-core --example perf_gate > perf-gate\.log[[:space:]]*$' |
    head -1 | cut -d: -f1)
  medians_line=$(printf '%s\n' "$perf_job_code" | grep -nE \
    '^[[:space:]]*(-[[:space:]]*)?run:[[:space:]]*bash scripts/release/check-perf-medians\.sh perf-gate\.log[[:space:]]*$' |
    head -1 | cut -d: -f1)
  if [ "$gate_count" -ne 1 ] || [ "$medians_count" -ne 1 ]; then
    echo "perf coverage: perf_gate step x$gate_count, medians step x$medians_count, want x1 each" >&2
    fail=1
  elif [ "$medians_line" -lt "$gate_line" ]; then
    echo "perf coverage: medians step runs before perf_gate; it checks a stale log" >&2
    fail=1
  fi
  # Any false condition in the job (job- or step-level, any
  # spacing or ${{ }} wrapping) disables the gate while keeping
  # every step text this script greps for. GitHub's other falsy
  # spellings (0, '', "", null) disable it just as completely.
  if printf '%s\n' "$perf_job_code" |
       grep -qE '^[[:space:]]*if:.*\bfalse\b' ||
     printf '%s\n' "$perf_job_code" |
       grep -qE '^[[:space:]]*if:.*![[:space:]]*true\b' ||
     printf '%s\n' "$perf_job_code" |
       grep -qE '^[[:space:]]*if:.*(!=[[:space:]]*true|==[[:space:]]*false)\b' ||
     printf '%s\n' "$perf_job_code" |
       grep -qE "^[[:space:]]*if:[[:space:]]*(\\\$\\{\\{[[:space:]]*)?(0|''|\"\"|null)([[:space:]]*\\}\\})?[[:space:]]*$"; then
    echo "perf coverage: perf job/step is disabled with a false if:" >&2
    fail=1
  fi
fi

# The doc claims these do not run in CI. If a workflow slice
# wires one in, the doc and this script must change in the
# same commit, or the honesty markers become false claims.
forbid "$ci" "value_gate" "value_gate now in CI but doc says manual-only"
forbid "$ci" "measure-idle" "measure-idle now in CI but doc says manual-only"

# Canonical measurements: perf_gate label | doc table phrase.
# A measurement removed from either side fails here instead of
# silently narrowing what a green gate means.
while IFS='|' read -r label phrase; do
  need_code "$gate_rs" "$label" "measurement missing from perf_gate"
  need "$doc" "$phrase" "measurement missing from perf-gate doc"
done <<'EOF'
snapshot fold (1000 messages)|Snapshot fold
group_turns (all blocks)|`group_turns` over all blocks
scroll window derive (80 blocks)|Scroll-window derive
build_rows (all blocks, live announce)|`build_rows` over all blocks
prepend 40-turn page|Prepend a 40-turn page
EOF

# Fixture scale and repetition count are part of the claim:
# shrinking TURNS or REPS keeps every label and budget while
# measuring a smaller, noisier thing.
need_code_re "$gate_rs" '^[[:space:]]*const TURNS: i64 = 500;[[:space:]]*$' "fixture turn count changed"
need_code_re "$gate_rs" '^[[:space:]]*const REPS: usize = 51;[[:space:]]*$' "repetition count changed"
# A let/static shadow inside main or a helper (let TURNS: i64
# = 5;) shrinks the fixture while the guarded const still
# greps; each name must be declared exactly once. (Budget
# consts are already exact-count guarded below.)
for decl in TURNS REPS; do
  decl_count=0
  if [ -f "$gate_rs" ]; then
    # No type annotation needed to shadow: 'let TURNS = 5;'
    # shrinks the fixture exactly like the typed spelling.
    # A fn/closure parameter ('fn f(TURNS: i64)') or a for
    # binding shadows it with no declaration keyword at all.
    decl_count=$(strip_for "$gate_rs" |
      grep -cE "(const|let|static)[[:space:]]+(mut[[:space:]]+)?$decl[[:space:]]*(:|=)|[(,|][[:space:]]*(mut[[:space:]]+)?$decl[[:space:]]*:|for[[:space:]]+(mut[[:space:]]+)?$decl[[:space:]]+in([[:space:]]|$)" || true)
  fi
  if [ "$decl_count" -ne 1 ]; then
    echo "perf coverage: $decl declared $decl_count times in perf_gate.rs, want 1" >&2
    fail=1
  fi
done
need "$doc" "500 turns, 1,000 messages" "fixture scale missing from doc"
need "$doc" "medians over 51" "repetition count missing from doc"
# The log-side half of the fixture claim: perf_gate prints
# its counts and check-perf-medians requires exactly that
# line, so a log from a shrunk fixture cannot pass on labels
# alone. Deleting either side reopens that silent pass while
# the source constants above still grep.
need_code "$gate_rs" \
  '"fixture: {} entries, {} blocks ({} turns, 1000 messages)"' \
  "fixture print changed in perf_gate"
need_code "$medians" \
  "fixture: 1500 entries, 1500 blocks (500 turns, 1000 messages)" \
  "medians fixture gate changed"

# Budgets: half a 60 Hz frame per-frame, 50 ms one-shot fold.
# Changing a constant without updating the doc (and this list)
# is exactly the silent loosening this script exists to catch.
# Use counts too: swapping one per-frame measurement onto
# FOLD_BUDGET loosens it to 50 ms while both constants and all
# labels stay put. FRAME_BUDGET = definition + 4 uses,
# FOLD_BUDGET = definition + 1 use.
need_code_re "$gate_rs" '^[[:space:]]*const FRAME_BUDGET: Duration = Duration::from_micros\(8_333\);[[:space:]]*$' "per-frame budget changed"
need_code_re "$gate_rs" '^[[:space:]]*const FOLD_BUDGET: Duration = Duration::from_millis\(50\);[[:space:]]*$' "fold budget changed"
need_count "$gate_rs" "FRAME_BUDGET" 5 "per-frame budget uses changed"
need_count "$gate_rs" "FOLD_BUDGET" 2 "fold budget uses changed"
need "$doc" "8.33 ms" "per-frame budget missing from doc"
need "$doc" "50 ms" "fold budget missing from doc"

# Calibrated ceilings: every label|ceiling pair in
# check-perf-medians.sh must appear in the doc's calibration
# table on one line, so a ceiling cannot be loosened (or a
# measurement dropped from the checker) without the doc's
# recorded basis changing in the same commit.
if [ ! -f "$medians" ]; then
  echo "perf coverage: missing file $medians" >&2
  fail=1
else
  extracted=0
  while IFS='|' read -r label ceiling _budget; do
    [ -n "$label" ] || continue
    extracted=$((extracted + 1))
    ceiling=${ceiling%\'}
    # The ceiling must appear as a whole number token on the
    # label's doc line: a substring match lets the doc drift
    # 0.80 -> 10.80 (or 0.800) while this check stays green.
    if ! awk -v l="$label" -v c="$ceiling" '
        index($0, l) {
          rest = $0
          while ((i = index(rest, c)) > 0) {
            before = (i > 1) ? substr(rest, i - 1, 1) : ""
            after = substr(rest, i + length(c), 1)
            if (before !~ /[0-9.]/ && after !~ /[0-9.]/) found = 1
            rest = substr(rest, i + length(c))
          }
        }
        END { exit !found }
      ' "$doc" 2>/dev/null; then
      echo "perf coverage: ceiling $label|$ceiling not in perf-gate doc table" >&2
      fail=1
    fi
  done <<EOF
$(awk '/^ceilings=/{in_c=1} in_c{print} in_c && /'\''$/{in_c=0}' "$medians" \
    | sed -e "s/^ceilings='//" -e "s/'$//")
EOF
  # Zero extracted pairs (the ceilings= assignment renamed or
  # reformatted past the awk above) must fail, not skip the
  # doc cross-check entirely and report OK.
  if [ "$extracted" -ne 5 ]; then
    echo "perf coverage: extracted $extracted ceilings from check-perf-medians.sh, want 5" >&2
    fail=1
  fi
fi
need "$doc" "check-perf-medians.sh" "medians checker missing from doc"
need "$doc" "ceilings are wired into CI" "medians CI status missing from doc"
forbid "$doc" "not yet wired" "doc still calls medians ceilings unwired"

# Idle procedure: script defaults must stay the documented
# 30 s window at 1% of one core (ADR 0001 operationalization).
need_code_re "$idle" '^seconds="\$\{2-30\}"$' "measure-idle default window changed"
need_code_re "$idle" '^budget="\$\{3-1\}"$' "measure-idle default budget changed"
need "$doc" "measure-idle.sh <pid> 30 1" "idle procedure missing from doc"
# A later reassignment (seconds=5 after the guarded default)
# shrinks the window while the default line still greps; the
# same for a second ceilings= assignment overriding the first.
# Indented, semicolon-joined, exported, and append (seconds+=)
# spellings reassign just as completely as the column-0 form.
for guarded in "$idle:seconds" "$idle:budget" "$medians:ceilings"; do
  gfile=${guarded%:*}; gvar=${guarded##*:}
  if [ -f "$gfile" ]; then
    # awk -v budget="$budget" passes the value, it does not
    # reassign the shell variable.
    # declare/typeset and arithmetic assignment ((seconds=5))
    # reassign just as completely as the plain spelling.
    gcount=$(strip_comments "$gfile" |
      grep -vE -- "-v[[:space:]]+$gvar\+?=" |
      grep -cE "(^|[[:space:];(])(export[[:space:]]+|readonly[[:space:]]+|local[[:space:]]+|declare[[:space:]]+(-[A-Za-z]+[[:space:]]+)?|typeset[[:space:]]+(-[A-Za-z]+[[:space:]]+)?)?$gvar\+?=([^=]|$)" || true)
    # printf -v / read / mapfile / for-in / select /
    # getopts / array-element spellings reassign with no
    # 'var=' text at all: a
    # 'printf -v ceilings ...' after the guarded block raised
    # every ceiling while this count stayed 1.
    gextra=$(strip_comments "$gfile" |
      grep -cE "(^|[[:space:];|])(printf[[:space:]]+-v[[:space:]]+$gvar([[:space:]]|$)|read([[:space:]]+-[A-Za-z]+)*[[:space:]][^;|]*([[:space:]]|^)$gvar([[:space:]]|$|;)|(mapfile|readarray)([[:space:]]+-[A-Za-z]+)*[[:space:]]+$gvar([[:space:]]|$)|for[[:space:]]+$gvar[[:space:]]+in([[:space:]]|$)|select[[:space:]]+$gvar([[:space:]]|$)|getopts[[:space:]][^;|]*[[:space:]]$gvar([[:space:]]|$|;))|(^|[[:space:];(])$gvar\[" || true)
    gcount=$((gcount + gextra))
    if [ "$gcount" -ne 1 ]; then
      echo "perf coverage: $gvar assigned $gcount times in ${gfile#"$root"/}, want 1" >&2
      fail=1
    fi
  fi
done

# eval/source/dot/exec and namerefs reassign the guarded
# variables with no 'var=' text at all: 'eval "seconds=1"'
# appended to measure-idle.sh, or 'declare -n r=seconds;
# r=1', shrank the window while every assignment count above
# stayed 1. Neither guarded script needs any of them.
for gfile in "$idle" "$medians"; do
  if [ -f "$gfile" ] && strip_comments "$gfile" |
       grep -qE '(^|[[:space:];|&])(eval|source|exec)([[:space:]]|$)|(^|[[:space:];|&])\.[[:space:]]|(declare|typeset|local)[[:space:]]+-[A-Za-z]*n([[:space:]]|=)'; then
    echo "perf coverage: ${gfile#"$root"/} uses eval/source/exec/nameref; guarded values may be reassigned unseen" >&2
    fail=1
  fi
done

# Honesty markers: the doc must keep saying what the gate does
# not prove. Losing these turns a CPU-side ceiling into an
# implied frame-rate claim.
need "$doc" "Painted scroll" "painted-scroll section missing from doc"
need "$doc" "unmeasured" "unmeasured disclaimer missing from doc"
need "$doc" "value_gate" "value_gate status missing from doc"
need "$doc" "not run in CI" "value_gate CI status missing from doc"
need "$doc" "windowed idle" "windowed idle status missing from doc"

if [ "$fail" -ne 0 ]; then
  echo "perf coverage: FAIL" >&2
  exit 1
fi
echo "perf coverage: OK (5 measurements, budgets, ceilings, CI step, idle defaults)"
