#!/usr/bin/env bash
# The rename is not text-neutral for rustfmt and Clippy: crate-name lengths change line
# widths, and a name-dependent wrap can produce a shape clippy rejects (seen:
# semicolon_if_nothing_returned when a 4-letter name let fmt collapse a match arm into a
# block that needed a ';'). This test copies the template under a 2-letter and a
# 16-letter name — the legal NAME extremes — and runs fmt --check and clippy
# -D warnings on each copy, so a template edit that is only stable at "starter"
# length fails here first.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;; esac
[ $# -eq 0 ] || { echo "test-copy-names.sh: takes no arguments (see --help)" >&2; exit 2; }
cd "$(dirname "$0")/.."

work=target/test-copy-names
rm -rf "$work"
mkdir -p "$work"
# The copies are throwaway: reserve their bands in a scratch registry, not the real one.
printf 'backend-platform 61400-61499\n' >"$work/port-bands"
export PORT_BANDS_FILE="$PWD/$work/port-bands"

band=62000
for name in ab abcdefghijklmnop; do
  dest="$PWD/$work/$name"
  scripts/copy-template.sh "$dest" "$name" "$band-$((band + 99))" >/dev/null
  band=$((band + 100))
  (
    cd "$dest"
    unset CARGO_TARGET_DIR
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --locked -q -- -D warnings
  )
  # The same leftover grep --verify runs: a rename rule that misses a template name
  # (seen: starter-attacks) ships a copy that still links the template's crates.
  # -a and LC_ALL=C: GNU grep skips lines it cannot decode, which is exactly
  # where a non-UTF-8 leftover (a fuzz corpus seed) would hide.
  left="$(LC_ALL=C grep -rIna --exclude-dir=target -E '(^|[^A-Za-z0-9])starter[-_]|(^|[^A-Z0-9])STARTER_|starterctl|(id|nologin|--service|is-active|-u|--value|stop|enable) starter\b' "$dest" | grep -v TEMPLATE_ORIGIN || true)"
  if [ -n "$left" ]; then
    echo "error: names the rename missed:" >&2
    echo "$left" >&2
    exit 1
  fi
  echo "name ok at length ${#name}: fmt --check, clippy and the leftover grep clean ($name)"
done

# Every reservation the registry promises must actually refuse — each fixture
# below must fail the copy, not slip through and ship a taken band.
grep -q '^ab 62000-62099$' "$PORT_BANDS_FILE" || {
  echo "error: the successful copy did not record its band in the registry" >&2
  exit 1
}
refused() { # label dest name band expected-message-regex
  local label=$1 dest=$2 name=$3 band=$4 want=$5
  local before
  before=$(grep -c . "$PORT_BANDS_FILE" || true)
  if scripts/copy-template.sh "$dest" "$name" "$band" >"$work/out" 2>&1; then
    echo "error: copy-template did not refuse $label ($name $band):" >&2
    cat "$work/out" >&2
    exit 1
  fi
  grep -Eq "$want" "$work/out" || {
    echo "error: the $label refusal printed the wrong error (wanted /$want/):" >&2
    cat "$work/out" >&2
    exit 1
  }
  # A refused copy must leave no reservation behind — and no half-made copy.
  [ "$(grep -c . "$PORT_BANDS_FILE" || true)" = "$before" ] || {
    echo "error: the refused $label copy still changed $PORT_BANDS_FILE:" >&2
    cat "$PORT_BANDS_FILE" >&2
    exit 1
  }
  [ ! -e "$dest" ] || {
    echo "error: the refused $label copy still left $dest" >&2
    exit 1
  }
  echo "refused: $label"
}
printf 'zz 61700-61799\n' >>"$PORT_BANDS_FILE"
refused "an overlapping band" "$work/o1" yy 61750-61850 "overlaps zz's reserved band"
refused "a duplicate product name" "$work/o2" zz 61900-61999 "already reserves a band for zz"
refused "the platform's own band" "$work/o3" yy 61400-61499 "61400-61499 is the platform's own band"
refused "a band at the ephemeral boundary" "$work/o4" yy 60900-60999 "BAND must be <low>-<high> above the ephemeral range"
refused "a band above 65535" "$work/o5" yy 65500-65600 "BAND must be <low>-<high> above the ephemeral range"
printf 'crlf 61500-61599\r\n' >>"$PORT_BANDS_FILE"
refused "a CRLF registry line" "$work/o6" yy 61600-61699 "is malformed"
printf 'tabbed\t61500-61599\n' >>"$PORT_BANDS_FILE"
refused "a tab-separated registry line" "$work/o7" yy 61600-61699 "is malformed"
printf 'backend-platform 61400-61499\ndash-owner 61500\342\200\22361599\n' >"$PORT_BANDS_FILE"
refused "an en dash registry line" "$work/o8" yy 61600-61699 "is malformed"
printf 'backend-platform 61400-61499\ninv 64099-64000\n' >"$PORT_BANDS_FILE"
refused "an inverted registry band" "$work/o9" yy 61600-61699 "out-of-range band"
printf 'backend-platform 61400-61499\nlow 60000-60099\n' >"$PORT_BANDS_FILE"
refused "a registry band below the ephemeral boundary" "$work/o10" yy 61600-61699 "out-of-range band"
printf 'backend-platform 61400-61499\n' >"$PORT_BANDS_FILE"
mkdir -p "$work/nonempty" && : >"$work/nonempty/file"
before=$(grep -c . "$PORT_BANDS_FILE" || true)
if scripts/copy-template.sh "$work/nonempty" yy 61600-61699 >"$work/out" 2>&1; then
  echo "error: copy-template did not refuse a non-empty destination" >&2; exit 1
fi
grep -q "exists and is not empty" "$work/out" || {
  echo "error: the non-empty-destination refusal printed the wrong error:" >&2
  cat "$work/out" >&2; exit 1
}
[ "$(grep -c . "$PORT_BANDS_FILE" || true)" = "$before" ] && [ -f "$work/nonempty/file" ] || {
  echo "error: the destination refusal reserved a band or touched the directory" >&2
  exit 1
}
echo "refused: a non-empty destination (registry unchanged, directory untouched)"
rm -rf "$work/nonempty"

# A seeded line is the product's reservation ahead of its copy: NAME and BAND
# both matching claims it under the lock; either alone is refused like any
# overlap or duplicate.
printf 'seedname 63000-63099\n' >>"$PORT_BANDS_FILE"
refused "a seeded name with a different band" "$work/s1" seedname 63100-63199 "already reserves a band for seedname"
refused "a seeded band under another name" "$work/s2" othername 63000-63099 "overlaps seedname's reserved band"
before=$(grep -c . "$PORT_BANDS_FILE" || true)
scripts/copy-template.sh "$work/seedname" seedname 63000-63099 >/dev/null
[ "$(grep -c . "$PORT_BANDS_FILE" || true)" = "$before" ] || {
  echo "error: claiming a seeded band appended a duplicate line:" >&2
  cat "$PORT_BANDS_FILE" >&2
  exit 1
}
grep -q '^seedname 63000-63099$' "$PORT_BANDS_FILE" || {
  echo "error: the seeded claim dropped the seed line" >&2
  exit 1
}
grep -q '^63000-63099$' "$work/seedname/scripts/port-band" || {
  echo "error: the claimed copy's scripts/port-band is wrong" >&2
  exit 1
}
echo "claimed: NAME seedname + BAND 63000-63099 took the seeded reservation"

# The lock must exclude while a live process holds it — a timed-out waiter may
# never proceed, overwrite the pid file, or reserve a band.
lockdir="$PORT_BANDS_FILE.lock.d"
rm -rf "$lockdir"
sleep 20 &
holder=$!
mkdir "$lockdir" && printf '%s\n' "$holder" >"$lockdir/pid"
before=$(grep -c . "$PORT_BANDS_FILE" || true)
if COPY_LOCK_TRIES=3 scripts/copy-template.sh "$work/locked" lockname 61600-61699 >"$work/out" 2>&1; then
  echo "error: copy-template acquired a lock a live process held" >&2
  kill "$holder"; rm -rf "$lockdir"; exit 1
fi
grep -q "lock is held" "$work/out" || {
  echo "error: the live-holder refusal printed the wrong error:" >&2
  cat "$work/out" >&2
  kill "$holder"; rm -rf "$lockdir"; exit 1
}
[ "$(grep -c . "$PORT_BANDS_FILE" || true)" = "$before" ] || {
  echo "error: a copy that never held the lock still reserved a band" >&2
  kill "$holder"; rm -rf "$lockdir"; exit 1
}
[ "$(cat "$lockdir/pid")" = "$holder" ] || {
  echo "error: the waiter overwrote the holder's pid file" >&2
  kill "$holder"; rm -rf "$lockdir"; exit 1
}
kill "$holder"; rm -rf "$lockdir"
echo "refused: a live lock holder excluded the waiter (pid file and registry untouched)"

# The proof lock lives in the shared git dir — a second prove-attacks while one
# runs must refuse, never clobber the holder's scratch trees. If a real run
# already holds it, that live hold is itself the exclusion being tested.
plock="$(git rev-parse --git-common-dir)/prove-attacks.lock.d"
if mkdir "$plock" 2>/dev/null; then
  sleep 20 &
  holder=$!
  printf '%s\n' "$holder" >"$plock/pid"
  if PROVE_LOCK_TRIES=3 scripts/prove-attacks.sh >"$work/out" 2>&1; then
    echo "error: prove-attacks acquired a lock a live process held" >&2
    kill "$holder"; rm -rf "$plock"; exit 1
  fi
  grep -q "another prove-attacks run" "$work/out" || {
    echo "error: the prove-attacks live-holder refusal printed the wrong error:" >&2
    cat "$work/out" >&2
    kill "$holder"; rm -rf "$plock"; exit 1
  }
  [ "$(cat "$plock/pid")" = "$holder" ] || {
    echo "error: the proof waiter overwrote the holder's pid file" >&2
    kill "$holder"; rm -rf "$plock"; exit 1
  }
  kill "$holder"; rm -rf "$plock"
  echo "refused: a live holder also excluded prove-attacks"
else
  holder="$(cat "$plock/pid" 2>/dev/null || true)"
  [ -n "$holder" ] && kill -0 "$holder" 2>/dev/null || {
    echo "error: $plock exists but holds no live process — refusing to trust it" >&2
    exit 1
  }
  echo "refused: prove-attacks lock is held by a live run (pid $holder) — exclusion already in effect"
fi

# The committed-registry check refuses the same malformed inputs the copy does.
bad_registry() { # label content
  local label=$1; shift
  printf '%b' "$1" >"$work/reg"
  if scripts/check-port-bands.sh "$work/reg" >"$work/out" 2>&1; then
    echo "error: check-port-bands accepted $label" >&2; exit 1
  fi
  echo "registry check refused: $label"
}
bad_registry "a tab-separated line" 'backend-platform 61400-61499\ntabbed\t61500-61599\n'
bad_registry "an inverted band" 'backend-platform 61400-61499\ninv 64099-64000\n'
bad_registry "a band at the ephemeral boundary" 'backend-platform 61400-61499\nlow 60000-60099\n'
bad_registry "an overlapping pair" 'a 61500-61549\nb 61540-61599\n'
bad_registry "a duplicate name" 'a 61500-61599\na 62000-62099\n'
rm -rf "$work"
echo "copy-names ok: the template is fmt- and clippy-clean at NAME lengths 2 and 16"
