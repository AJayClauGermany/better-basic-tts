#!/usr/bin/env bash
# Pack the release binary, its desktop entry and the installer into an archive
# that can be unpacked and installed on another machine.
#
# Usage: cargo build --release -p better-basic-tts && scripts/package-linux.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
binary="$root/target/release/better-basic-tts"
name="better-basic-tts-linux-$(uname -m)"

[ -x "$binary" ] || { echo "build first: cargo build --release -p better-basic-tts" >&2; exit 1; }

staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
mkdir "$staging/$name"
cp "$binary" "$root"/packaging/linux/* "$root/LICENSE" "$staging/$name/"
cp "$root/scripts/install-linux.sh" "$staging/$name/install.sh"
cp -r "$root/contrib" "$staging/$name/contrib"
tar -C "$staging" -czf "$root/target/release/$name.tar.gz" "$name"
echo "Created $root/target/release/$name.tar.gz"
