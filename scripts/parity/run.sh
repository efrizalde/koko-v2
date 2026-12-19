#!/usr/bin/env bash
# One-command parity recapture check: compare every manifest scene
# under parity/ and write diff images to parity/<surface>/diffs/
# (gitignored). Extra args pass through to compare.py tree, e.g.
#   scripts/parity/run.sh --surface composer
#   scripts/parity/run.sh --min-similarity 97
# Exit codes are compare.py's: 0 all pass, 1 below threshold or
# size mismatch, 2 missing/unreadable captures. A missing capture
# is never a pass. See docs/parity-recapture-plan.md.
set -u
cd "$(dirname "$0")/../.." || exit 2
exec python3 scripts/parity/compare.py tree --write-diffs "$@"
