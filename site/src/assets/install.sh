#!/bin/sh
# Installs Trinday, or brings it up to date:
#
#   curl -fsSL https://trinday.com/install.sh | sh
#
# It fetches the newest version from GitHub and checks that it is signed with our key. On Linux it hands the package to
# apt, on a Mac it puts the app into the folder for apps.
# The app itself brings later updates.
set -eu

# The key that the app checks its updates with, see apps/desktop/tauri.package.json.
KEY=RWSgrKZaSksDC0qT4vAQZO0E/iK6y8mifJ4+OqNSGei1kbOH4szliOVq
# The openssl of macOS cannot use that key, so scripts/sign-installer has another one.
MAC_KEY=MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEKx3fS4sUUNtUGCedN4wZD3Ygc4d2UbJOdGzhU1bQf/7TSeHNWSZ+IHXToX0ULTSZOmeTvAiJvVDPlbKRKurpRA==
NEWEST=https://github.com/juliankoehn/trinday/releases/latest/download
WEB=https://app.trinday.com

say() { printf '%s\n' "$*"; }
fail() { printf '%s\n' "$*" >&2; exit 1; }
unsupported() { fail "$1" "Trinday also runs in the browser: $WEB"; }
has() { command -v "$1" > /dev/null 2>&1; }
fetch() { curl -fsSL --proto '=https' --retry 2 -o "$2" "$1" || fail "Could not download $1"; }

workspace() {
  folder=$(mktemp -d)
  trap 'rm -rf "$folder"' EXIT
  trap 'exit 130' INT TERM HUP
}

# field <name>: what latest.json says about our package. jq writes that file, one field a line.
field() { sed -n '/^ *"linux-x86_64-deb": {$/,/}/s/^ *"'"$1"'": "\([^"\\]*\)".*/\1/p' "$folder/latest.json"; }

# signed <file> <signature>: whether openssl accepts the signature.
signed() { openssl pkeyutl -verify -pubin -keyform DER -inkey "$folder/key" -rawin -in "$1" -sigfile "$2" > /dev/null 2>&1; }

# Checks the package like minisign does: one signature for the hash of the file, one for the line with its version.
check() {
  field signature | base64 -d > "$folder/signature" 2> /dev/null || return 1
  # An Ed25519 key in DER is this prefix and 32 bytes. Before them minisign puts 10 bytes of its own.
  { printf '\060\052\060\005\006\003\053\145\160\003\041\000'; printf %s "$KEY" | base64 -d | tail -c 32; } > "$folder/key"
  sed -n 2p "$folder/signature" | base64 -d 2> /dev/null | tail -c 64 > "$folder/of-hash"
  sed -n 4p "$folder/signature" | base64 -d 2> /dev/null > "$folder/of-line"
  line=$(sed -n '3s/^trusted comment: //p' "$folder/signature")
  openssl dgst -blake2b512 -binary "$1" > "$folder/hash" 2> /dev/null || return 1
  signed "$folder/hash" "$folder/of-hash" || return 1
  { cat "$folder/of-hash"; printf %s "$line"; } > "$folder/line"
  signed "$folder/line" "$folder/of-line" || return 1
  # Our key signs other files too, and older versions.
  [ "${line##*version:}" = "$version" ] && [ "$(dpkg-deb -f "$1" Package)" = trinday ] && [ "$(dpkg-deb -f "$1" Version)" = "$version" ]
}

linux() {
  has apt-get && has dpkg || unsupported "The Linux app needs Debian, Ubuntu or a system based on them."
  machine=$(dpkg --print-architecture)
  [ "$machine" = amd64 ] || unsupported "The Linux app needs a 64-bit PC (amd64), this one is $machine."
  # The package itself does not say so, and apt would install an app that does not start.
  libc=$(dpkg-query -W -f '${Version}' libc6 2> /dev/null || say 0)
  dpkg --compare-versions "$libc" ge 2.39 || unsupported "The Linux app needs Ubuntu 24.04, Debian 13 or newer."
  has curl || fail "Please install curl first: sudo apt install curl"
  has openssl || fail "Please install openssl first, it checks the package: sudo apt install openssl"
  root=
  if [ "$(id -u)" != 0 ]; then
    has sudo || fail "Please run this as root, sudo is missing."
    root=sudo
  fi

  workspace
  # apt reads the package as a user of its own.
  chmod 755 "$folder"

  fetch "$NEWEST/latest.json" "$folder/latest.json"
  url=$(field url)
  version=$(sed -n '1,2s/^ *"version": "\([^"\\]*\)",$/\1/p' "$folder/latest.json")
  [ -n "$url" ] && [ -n "$version" ] || fail "Could not find the newest version. Please try again later."
  if [ "$(dpkg-query -W -f '${db:Status-Status} ${Version}' trinday 2> /dev/null || :)" = "installed $version" ]; then
    say "Trinday $version is already installed."
    return
  fi

  say "Downloading Trinday $version"
  fetch "$url" "$folder/trinday.deb"
  check "$folder/trinday.deb" || fail "The package is not signed by Trinday or is damaged, so nothing was installed."

  say "Installing Trinday $version${root:+, sudo may ask for your password}"
  # A foreign source that is down is no reason to stop.
  $root apt-get update -qq < /dev/null || :
  $root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "$folder/trinday.deb" < /dev/null || fail "apt could not install Trinday."
  say "Trinday $version is installed. You find it among your apps. To remove it: sudo apt remove trinday"
}

mac() {
  [ -n "$MAC_KEY" ] || unsupported "There is no Mac app yet."
  [ "$(sw_vers -productVersion | cut -d . -f 1)" -ge 15 ] || unsupported "The Mac app needs macOS 15 or newer."
  workspace
  # One line: version, hash and name of the archive.
  curl -fsSL --proto '=https' --retry 2 -o "$folder/list" "$NEWEST/install-mac.txt" 2> /dev/null || unsupported "Could not find a Mac app. Please try again later."
  fetch "$NEWEST/install-mac.txt.sig" "$folder/list.sig"
  printf -- '-----BEGIN PUBLIC KEY-----\n%s\n-----END PUBLIC KEY-----\n' "$(printf %s "$MAC_KEY" | fold -w 64)" > "$folder/key"
  openssl dgst -sha256 -verify "$folder/key" -signature "$folder/list.sig" "$folder/list" > /dev/null 2>&1 || fail "The Mac app is not signed by Trinday, so nothing was installed."
  read -r version hash name < "$folder/list"

  # Without a password, so for this user alone if the shared folder is closed to them.
  apps=/Applications
  if [ ! -d "$apps/Trinday.app" ] && { [ -d "$HOME/Applications/Trinday.app" ] || [ ! -w "$apps" ]; }; then apps=$HOME/Applications; fi
  app=$apps/Trinday.app
  if [ "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist" 2> /dev/null || :)" = "$version" ]; then
    say "Trinday $version is already installed."
    return
  fi
  if pgrep -xq trinday; then fail "Please quit Trinday first."; fi

  say "Downloading Trinday $version"
  fetch "https://github.com/juliankoehn/trinday/releases/download/v$version/$name" "$folder/archive"
  [ "$(openssl dgst -sha256 -r "$folder/archive" | cut -d ' ' -f 1)" = "$hash" ] || fail "The download is damaged, so nothing was installed."
  tar -xzf "$folder/archive" -C "$folder"
  mkdir -p "$apps"
  # What is there stays until the new app is in place.
  if [ -d "$app" ]; then mv "$app" "$folder/old" || fail "Could not replace $app."; fi
  if ! mv "$folder/Trinday.app" "$app"; then
    rm -rf "$app"
    [ ! -d "$folder/old" ] || mv "$folder/old" "$app"
    fail "Could not write to $apps."
  fi
  say "Trinday $version is installed in $apps. To remove it, move it to the bin."
}

main() {
  case $(uname -s) in
    Linux) linux ;;
    Darwin) mac ;;
    *) unsupported "There is no app for this system yet." ;;
  esac
}

# On the last line, so that half a download does nothing.
main
