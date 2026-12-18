#!/bin/sh
# Run after cargo build --release -p auris from the same checkout.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name="auris-$version-linux-$(uname -m)"
out="$PWD/target/release"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
dir="$stage/$name"
mkdir -p "$dir/licenses"
install -m755 "$out/auris" packaging/install.sh "$dir/"
install -m644 app/icons/icon.png README.md "$dir/"
install -m644 app/notices/*.txt "$dir/licenses/"
install -m644 ui/src/fonts/LICENSE.md "$dir/licenses/Inter-OFL.md"
install -m644 ui/src/vendor/clrc/LICENSE "$dir/licenses/clrc-MIT.txt"
tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
cd "$out"
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
