#!/usr/bin/env bash
# Only master saves a build cache. The repo has 10 GB of Actions cache, and
# a cache saved on a PR ref is readable only by that PR, so PR saves evict
# the master caches every PR restores. Every rust-cache step sets
# `save-if` and every cache-nix-action step sets `save` to the master test.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORKFLOWS="${1:-$ROOT/.github/workflows}"
PASS=0
FAIL=0
source "$ROOT/scripts/contract-assert.sh"

set +e
bad="$(python3 - "$WORKFLOWS" <<'PY'
import pathlib, re, sys
want = "${{ github.ref == 'refs/heads/master' }}"
inputs = {"Swatinem/rust-cache@": "save-if", "nix-community/cache-nix-action@": "save"}
bad = []
for path in sorted(pathlib.Path(sys.argv[1]).glob("*.yml")):
    lines = path.read_text().splitlines()
    for i, line in enumerate(lines):
        m = re.search(r"uses: (\S+@)", line)
        if not m or m.group(1) not in inputs:
            continue
        key = inputs[m.group(1)]
        # The step's keys sit at this column, whether `uses:` opens the
        # step (`- uses:`) or follows its `- name:`.
        body = len(line) - len(line.lstrip())
        if line.lstrip().startswith("- "):
            body += 2
        found = None
        for nxt in lines[i + 1:]:
            stripped = nxt.strip()
            col = len(nxt) - len(nxt.lstrip())
            if stripped and (col < body or (col == body - 2 and stripped.startswith("- "))):
                break
            if stripped.startswith(f"{key}:"):
                found = stripped.split(":", 1)[1].strip()
        if found != want:
            bad.append(f"{path.name}:{i + 1} {key}={found}")
print("\n".join(bad))
PY
)"
rc=$?
set -e
assert_ok "the scan ran" test "$rc" -eq 0
[[ -n "$bad" ]] && printf '%s\n' "$bad"
assert_ok "every cache step saves only on master" test -z "$bad"

echo "workflow-cache-save: $PASS passed, $FAIL failed"
((FAIL == 0))
