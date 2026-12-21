#!/usr/bin/env python3
"""Seed stored composer defaults for parity captures.

The M4 draft/model-picker references were captured with stored
client defaults (Codex / GPT-6.1-Sol / Low), not the app's
fresh-install default (Claude Code, no model pick, Default
effort). The seeded capture therefore scored a different
picker state than the reference: Claude selected, Sonnet/Opus
rows, segmented Default effort. Writing the same stored
state the reference client had -- `app:/data/composer.json`,
i.e. `<data-dir>/data/composer.json` under
EXACT_WINDOWS_DATA_DIR -- makes the capture render the
reference-era state instead of relabelling the catalog.

Usage: seed_composer_state.py <data-dir>
"""

import json
import os
import sys

STATE = {
    "drafts": {},
    "stash": [],
    "favorites": [],
    "recents": [],
    "draftTarget": {
        "kind": "codex",
        "instance": "default",
        "model": "gpt-6.1-sol",
        "effort": "low",
        "mode": "supervised",
    },
    "useWorktree": False,
    "baseBranch": None,
}


def seed(data_dir):
    path = os.path.join(data_dir, "data", "composer.json")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(STATE, fh)
        fh.write("\n")
    return path


def main(argv):
    if len(argv) != 2:
        print("usage: seed_composer_state.py <data-dir>",
              file=sys.stderr)
        return 2
    print("seeded composer state: %s" % seed(argv[1]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
