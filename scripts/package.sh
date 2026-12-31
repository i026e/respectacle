#!/bin/sh
# Builds the Windows version on Linux and packs it into respectacle-<version>-windows-x64.zip.
# Usage: scripts/package.sh [output folder]
# Needs the Rust target x86_64-pc-windows-gnu, MinGW-w64, cargo-about and zip.
set -eu
cd "$(dirname "$0")/.."

target=x86_64-pc-windows-gnu
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name="respectacle-$version-windows-x64"
output=${1:-target/package}
mkdir -p "$output"
output=$(cd "$output" && pwd)
built="${CARGO_TARGET_DIR:-target}/$target/release"

cargo build --release --locked --target "$target"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
folder="$work/$name"
mkdir "$folder"
cp "$built/respectacle.exe" "$built/respectacle-editor.exe" "$built/respectacle_core.dll" "$folder/"
# Next to the program, this file turns on portable mode
cp src/default_config.toml "$folder/config.toml"
cp README.md "$folder/README.md"
cp LICENSE "$folder/LICENSE.txt"
cargo about generate --locked --fail about.hbs -o "$folder/THIRD-PARTY-LICENSES.txt"

rm -f "$output/$name.zip"
(cd "$work" && zip -qr "$output/$name.zip" "$name")
echo "$output/$name.zip"
