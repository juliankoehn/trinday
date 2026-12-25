#!/usr/bin/env bash
# Runs the Linux part of site/src/assets/install.sh against the newest release, whole and damaged. Installs nothing: apt and sudo are stand-ins.
set -u
cd "$(dirname "$0")/.." || exit
script=$PWD/site/src/assets/install.sh
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
fail=0
check() { [ "$2" = "$3" ] && echo "ok   $1" || { echo "FAIL $1: expected $3, got $2"; cat "$work/out"; fail=1; }; }

key=$(sed -n 's/.*"pubkey": "\(.*\)".*/\1/p' apps/desktop/tauri.package.json | base64 -d | tail -1)
grep -q "^KEY=$key\$" "$script"; check "has the key of the app" $? 0

release=https://github.com/juliankoehn/trinday/releases/latest/download
curl -fsSL -o "$work/latest.json" "$release/latest.json" || exit 1
curl -fsSL -o "$work/deb" "$(jq -r '.platforms["linux-x86_64-deb"].url' "$work/latest.json")" || exit 1

mkdir "$work/bin"
stub() { printf '#!/bin/sh\n%s\n' "$2" > "$work/bin/$1"; chmod +x "$work/bin/$1"; }
stub curl 'for last; do :; done; while [ "$1" != -o ]; do shift; done; case $last in *latest.json) cp "$JSON" "$2" ;; *) cp "$DEB" "$2" ;; esac'
stub apt-get 'echo "apt-get $*" >> "$LOG"'
stub sudo 'exec "$@"'
stub uname 'echo "$SYSTEM"'
stub dpkg 'if [ "$1" = --print-architecture ]; then echo "$MACHINE"; else exec /usr/bin/dpkg "$@"; fi'
stub dpkg-query 'case "$*" in *libc6) echo "$LIBC" ;; *) echo "$HAS" ;; esac'

# try <what> <expected exit code> <whether it installs> [settings]
try() {
  local what=$1 code=$2 installs=$3; shift 3
  : > "$work/log"
  env PATH="$work/bin:$PATH" LOG="$work/log" JSON="$work/latest.json" DEB="$work/deb" SYSTEM=Linux MACHINE=amd64 LIBC=2.39-0ubuntu8 HAS= "$@" sh < "$script" > "$work/out" 2>&1
  check "$what" "$? $(grep -c 'apt-get install' "$work/log")" "$code $installs"
}

version=$(jq -r .version "$work/latest.json")
try "installs the newest release" 0 1
try "replaces an older version" 0 1 HAS="installed 0.1.0"
try "leaves the newest version alone" 0 0 HAS="installed $version"

cp "$work/deb" "$work/damaged"; printf x >> "$work/damaged"
try "refuses a damaged package" 1 0 DEB="$work/damaged"
jq '.platforms["linux-x86_64-deb"].signature = ""' "$work/latest.json" > "$work/unsigned.json"
try "refuses a package without a signature" 1 0 JSON="$work/unsigned.json"
jq '.version = "99.0.0"' "$work/latest.json" > "$work/newer.json"
try "refuses an old package under a new version" 1 0 JSON="$work/newer.json"
jq '.platforms["linux-x86_64-deb"].signature |= (@base64d | sub("version:.*"; "version:99.0.0") | @base64) | .version = "99.0.0"' "$work/latest.json" > "$work/line.json"
try "refuses a changed line with the version" 1 0 JSON="$work/line.json"
jq '.platforms = {}' "$work/latest.json" > "$work/none.json"
try "stops when there is no package" 1 0 JSON="$work/none.json"

try "refuses ARM" 1 0 MACHINE=arm64
try "refuses an old system" 1 0 LIBC=2.36-9+deb12u10
try "refuses other systems" 1 0 SYSTEM=FreeBSD
grep -q https://app.trinday.com "$work/out"; check "names the web app" $? 0

head -c -5 "$script" > "$work/half"; : > "$work/log"
PATH="$work/bin:$PATH" LOG="$work/log" sh < "$work/half" > "$work/out" 2>&1
check "half a script does nothing" "$(wc -l < "$work/log")" 0
exit $fail
