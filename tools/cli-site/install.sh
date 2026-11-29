#!/bin/sh
# Installs the VoxelPort terminal app (Linux, x86-64 and ARM64):  curl -fsSL https://cli.voxelport.in/install.sh | sh
set -eu

BASE="${VOXELPORT_BASE:-https://cli.voxelport.in}"
NAME=voxelport-tui

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Everything is inside a function, so a download cut off halfway runs nothing.
main() {
    [ "$(uname -s)" = Linux ] || die "this installer is for Linux. On Windows use: irm $BASE/install.ps1 | iex"
    case "$(uname -m)" in
        x86_64 | amd64) file="$NAME-linux-x64" ;;
        aarch64 | arm64) file="$NAME-linux-arm64" ;;
        *) die "no build for this processor ($(uname -m)). x86-64 and ARM64 are supported." ;;
    esac
    command -v curl >/dev/null 2>&1 || die "curl is needed"
    command -v sha256sum >/dev/null 2>&1 || die "sha256sum is needed"

    if [ "$(id -u)" = 0 ]; then dir=/usr/local/bin; else dir="$HOME/.local/bin"; fi
    mkdir -p "$dir"

    tmp="$(mktemp -d)"
    trap 'rm -rf -- "$tmp"' EXIT INT TERM
    say "Downloading $file..."
    curl -fsSL "$BASE/$file" -o "$tmp/$file"
    curl -fsSL "$BASE/SHA256SUMS" -o "$tmp/SHA256SUMS"
    (cd "$tmp" && grep " $file\$" SHA256SUMS | sha256sum -c - >/dev/null) || die "the download does not match its checksum; nothing was installed"

    # Moved into place in one step, so updating works even while an old copy is running.
    chmod 755 "$tmp/$file"
    cp "$tmp/$file" "$dir/.$NAME.new"
    mv -f "$dir/.$NAME.new" "$dir/$NAME"

    say "Installed $("$dir/$NAME" --version) to $dir/$NAME"

    # The short name, unless something else is already called that.
    short=vp
    existing="$(command -v vp 2>/dev/null || true)"
    if [ -n "$existing" ] && [ "$existing" != "$dir/vp" ]; then
        short="$NAME"
        say "Not adding 'vp': you already have one at $existing"
    elif [ -e "$dir/vp" ] && [ "$(readlink "$dir/vp" 2>/dev/null)" != "$NAME" ]; then
        short="$NAME"
        say "Not adding 'vp': $dir/vp is something else"
    else
        ln -sfn "$NAME" "$dir/vp"
    fi

    case ":$PATH:" in
        *":$dir:"*) say "Start it with:  $short" ;;
        *) say "Start it with:  $short   (after logging out and in again, or now with:  export PATH=\"$dir:\$PATH\")" ;;
    esac
}

main "$@"
