#!/usr/bin/env bash
# Only master saves a build cache. The repo has 10 GB of Actions cache, and
# a cache saved on a PR ref is readable only by that PR, so PR saves evict
# the master caches every PR restores. Every rust-cache step sets
# `with.save-if` and every cache-nix-action step sets `with.save` to the
# master test.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PASS=0
FAIL=0
source "$ROOT/scripts/contract-assert.sh"

# Print one line per cache step in the workflows under $1 that does not
# save on master only.
scan() {
  python3 - "$1" <<'PY'
import pathlib, re, sys
want = "${{ github.ref == 'refs/heads/master' }}"
inputs = {"Swatinem/rust-cache@": "save-if", "nix-community/cache-nix-action@": "save"}
bad = []
for path in sorted(pathlib.Path(sys.argv[1]).glob("*.yml")):
    lines = path.read_text().splitlines()
    for i, line in enumerate(lines):
        m = re.match(r"\s*(?:-\s+)?uses:\s+(\S+@)", line)
        if not m or m.group(1) not in inputs:
            continue
        key = inputs[m.group(1)]
        # The step's keys sit at this column, whether `uses:` opens the
        # step (`- uses:`) or follows its `- name:`.
        body = len(line) - len(line.lstrip())
        if line.lstrip().startswith("-"):
            body += len(line.lstrip()) - len(line.lstrip()[1:].lstrip())
        found = None
        in_with = False
        for nxt in lines[i + 1:]:
            stripped = nxt.strip()
            if not stripped or stripped.startswith("#"):
                continue
            col = len(nxt) - len(nxt.lstrip())
            if col < body or (col == body - 2 and stripped.startswith("-")):
                break
            if col == body:
                in_with = stripped == "with:"
                continue
            if in_with and re.match(rf"{re.escape(key)}\s*:", stripped):
                found = stripped.split(":", 1)[1].strip()
        if found != want:
            bad.append(f"{path.name}:{i + 1} with.{key}={found}")
print("\n".join(bad))
PY
}

bad="$(scan "$ROOT/.github/workflows")"
[[ -n "$bad" ]] && printf '%s\n' "$bad"
assert_ok "every cache step saves only on master" test -z "$bad"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/rbtc-cache-save-test.XXXXXX")"
trap 'rm -rf -- "$WORK"' EXIT
fixture() {
  rm -f "$WORK"/*.yml
  cat >"$WORK/w.yml"
}

fixture <<'YML'
jobs:
  a:
    steps:
      - uses: Swatinem/rust-cache@pin
        with:
          save-if: ${{ github.ref == 'refs/heads/master' }}
      - name: nix
        uses:  nix-community/cache-nix-action@pin
        with:
          save: ${{ github.ref == 'refs/heads/master' }}
YML
assert_ok "both forms, extra spaces included, pass" test -z "$(scan "$WORK")"

fixture <<'YML'
jobs:
  a:
    steps:
      - uses:   Swatinem/rust-cache@pin
        with:
          save-if: true
YML
assert_ok "extra spaces after uses: are still scanned" test -n "$(scan "$WORK")"

fixture <<'YML'
jobs:
  a:
    steps:
      - uses: nix-community/cache-nix-action@pin
        with:
          save: ${{ github.ref != 'refs/heads/master' }}
        env:
          save: ${{ github.ref == 'refs/heads/master' }}
YML
assert_ok "a save outside with: does not count" test -n "$(scan "$WORK")"

fixture <<'YML'
jobs:
  a:
    steps:
      - uses: Swatinem/rust-cache@pin
        with:
          shared-key: x
YML
assert_ok "a step with no save-if fails" test -n "$(scan "$WORK")"

echo "workflow-cache-save: $PASS passed, $FAIL failed"
((FAIL == 0))
