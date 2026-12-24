#!/usr/bin/env bash
# Runs the Mac part of site/src/assets/install.sh with a freshly built app and a key of its own. Usage: install-mac.test.sh <archive>
# Really installs the app, so only on a machine of GitHub.
set -u
[ -n "${GITHUB_ACTIONS:-}" ] || { echo "Only on a machine of GitHub, it replaces Trinday" >&2; exit 2; }
archive=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
cd "$(dirname "$0")/.." || exit
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
fail=0
check() { [ "$2" = "$3" ] && echo "ok   $1" || { echo "FAIL $1: expected $3, got $2"; cat "$work/out"; fail=1; }; }
app=/Applications/Trinday.app
# plutil writes what went wrong to the same place as the answer.
has() { if [ -d "$app" ]; then plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist"; else echo none; fi; }
age() { plutil -replace CFBundleShortVersionString -string 0.0.1 "$app/Contents/Info.plist"; }

{ echo "-----BEGIN PUBLIC KEY-----"; sed -n 's/^MAC_KEY=//p' site/src/assets/install.sh | fold -w 64; echo; echo "-----END PUBLIC KEY-----"; } | grep . | openssl ec -pubin -noout > "$work/out" 2>&1
check "has a key that macOS can read" $? 0

INSTALLER_KEY=$(openssl ecparam -name prime256v1 -genkey -noout); export INSTALLER_KEY
public=$(printf '%s\n' "$INSTALLER_KEY" | openssl ec -pubout 2> /dev/null | grep -v -- ----- | tr -d '\n')
sed "s|^MAC_KEY=.*|MAC_KEY=$public|" site/src/assets/install.sh > "$work/install.sh"

tar -xzf "$archive" -C "$work"
version=$(plutil -extract CFBundleShortVersionString raw "$work/Trinday.app/Contents/Info.plist")
mkdir "$work/bin" "$work/release" "$work/empty"
cp "$archive" "$work/release/Trinday.app.tar.gz"
scripts/sign-installer "$version" "$work/release/Trinday.app.tar.gz"
# Takes from the folder what the script wants from GitHub.
cat > "$work/bin/curl" << 'STUB'
#!/bin/sh
for last; do :; done
while [ "$1" != -o ]; do shift; done
cp "$RELEASE/${last##*/}" "$2"
STUB
chmod +x "$work/bin/curl"
run() { PATH="$work/bin:$PATH" RELEASE="$1" /bin/sh < "$work/install.sh" > "$work/out" 2>&1; }

cp -R "$work/release" "$work/damaged"; printf x >> "$work/damaged/Trinday.app.tar.gz"
run "$work/damaged"; check "refuses a damaged archive" "$? $(has)" "1 none"
cp -R "$work/release" "$work/forged"; sed "s/^$version/99.0.0/" "$work/release/install-mac.txt" > "$work/forged/install-mac.txt"
run "$work/forged"; check "refuses a changed list" "$? $(has)" "1 none"
run "$work/empty"; check "stops when there is no Mac app" "$? $(has)" "1 none"
run "$work/release"; check "installs" "$? $(has)" "0 $version"
codesign --verify --deep --strict "$app"; check "keeps the signature" $? 0
run "$work/release"; check "leaves the newest version alone" "$? $(grep -c already "$work/out")" "0 1"
age
run "$work/release"; check "replaces an older version" "$? $(has)" "0 $version"
open "$app"; sleep 10
pgrep -xq trinday; check "starts after the installation" $? 0
age
run "$work/release"; check "does not replace a running app" "$? $(has)" "1 0.0.1"
pkill -x trinday; rm -rf "$app"
exit $fail
