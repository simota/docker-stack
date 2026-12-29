#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
APP=docker-stack
DIST=target/dist

die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }

[ $# -eq 0 ] || die "usage: scripts/package.sh (writes the release archive for this OS to $DIST)"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
[ -n "$version" ] || die "could not read the version from Cargo.toml"

cargo fetch --locked
staging=target/package
rm -rf "$DIST" "$staging"
mkdir -p "$DIST" "$staging"

case "$(uname -s)" in
  Linux)
    name="$APP-$version-linux-$(uname -m)"
    cargo build --release --locked -p "$APP"
    install -Dm755 "target/release/$APP" "$staging/$name/$APP"
    install -m644 LICENSE "$staging/$name/LICENSE"
    archive="$DIST/$name.tar.gz"
    tar -C "$staging" --owner=0 --group=0 -czf "$archive" "$name"
    ;;
  Darwin)
    bundle="$staging/Docker Stack.app"
    ./scripts/build-app.sh --out "$staging"
    cp LICENSE "$bundle/Contents/Resources/LICENSE"
    codesign --force --sign - "$bundle"
    codesign --verify --strict "$bundle"
    archive="$DIST/$APP-$version-macos-$(uname -m).zip"
    ditto -c -k --keepParent "$bundle" "$archive"
    ;;
  *) die "unsupported OS: $(uname -s) (Linux and macOS only)" ;;
esac

printf '%s\n' "$archive"
