#!/usr/bin/env bash
# check-port-bands.sh — every entry in the port-band registry is well-formed:
#   scripts/check-port-bands.sh [REGISTRY]
#
# The check copy-template.sh applies to each line it scans, applied to the WHOLE
# committed file as its own gate step: strict "<name> <low>-<high>" in ASCII
# with one literal space, ordered bands above the ephemeral range and not past
# 65535, unique names, and no two bands overlapping. A malformed registry must
# fail this check, never pass silently.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;; esac
cd "$(dirname "$0")/.."
registry="${1:-port-bands}"
[ -f "$registry" ] || { echo "error: no registry at $registry" >&2; exit 2; }
grep -q $'\r' "$registry" && { echo "error: $registry contains CR (LF only)" >&2; exit 1; }
python3 -I - "$registry" <<'PY'
import re, sys
path = sys.argv[1]
names = {}
bands = []
bad = 0
for lineno, raw in enumerate(open(path, newline=""), 1):
    line = raw.rstrip("\n")
    if not line or line.startswith("#"):
        continue
    m = re.fullmatch(r"([a-z][a-z0-9-]{0,30}) ([0-9]{2,5})-([0-9]{2,5})", line)
    if not m:
        print(f"error: {path}:{lineno} malformed (want '<name> <low>-<high>', one space): {line!r}")
        bad += 1
        continue
    name, low, high = m.group(1), int(m.group(2)), int(m.group(3))
    if not (60999 < low <= high <= 65535):
        print(f"error: {path}:{lineno} band {low}-{high} out of range (want 61000..65535, low <= high)")
        bad += 1
    if name in names:
        print(f"error: {path}:{lineno} duplicates the name {name} (first at line {names[name]})")
        bad += 1
    names[name] = lineno
    for other, olow, ohigh, olineno in bands:
        if low <= ohigh and high >= olow:
            print(f"error: {path}:{lineno} {name} {low}-{high} overlaps {other} {olow}-{ohigh} (line {olineno})")
            bad += 1
    bands.append((name, low, high, lineno))
sys.exit(1 if bad else 0)
PY
echo "bands ok: every reservation in $registry is well-formed, unique and non-overlapping"
