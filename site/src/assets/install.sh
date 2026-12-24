#!/bin/sh
# Installs Trinday, or brings it up to date:
#
#   curl -fsSL https://trinday.com/install.sh | sh
#
# It fetches the newest package from GitHub, checks that it is signed with our key and hands it to apt.
# The app itself brings later updates.
set -eu

# The key that the app checks its updates with, see apps/desktop/tauri.package.json.
KEY=RWSgrKZaSksDC0qT4vAQZO0E/iK6y8mifJ4+OqNSGei1kbOH4szliOVq
NEWEST=https://github.com/juliankoehn/trinday/releases/latest/download/latest.json
WEB=https://app.trinday.com

say() { printf '%s\n' "$*"; }
fail() { printf '%s\n' "$*" >&2; exit 1; }
unsupported() { fail "$1" "Trinday also runs in the browser: $WEB"; }
has() { command -v "$1" > /dev/null 2>&1; }
fetch() { curl -fsSL --proto '=https' --retry 2 -o "$2" "$1" || fail "Could not download $1"; }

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

  folder=$(mktemp -d)
  trap 'rm -rf "$folder"' EXIT
  trap 'exit 130' INT TERM HUP
  # apt reads the package as a user of its own.
  chmod 755 "$folder"

  fetch "$NEWEST" "$folder/latest.json"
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

main() {
  case $(uname -s) in
    Linux) linux ;;
    Darwin) unsupported "There is no Mac app yet." ;;
    *) unsupported "There is no app for this system yet." ;;
  esac
}

# On the last line, so that half a download does nothing.
main
