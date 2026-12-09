#!/bin/sh
# Installs Orchestration Stage (CLAP or VST3) for the current user on macOS.
#
#   install.sh clap|vst3 [vX.Y.Z | path/to/OrchestrationStage-macos-<format>.zip]
#
# Without a second argument the latest release is downloaded.

set -eu

REPO=asatake/audio-orchestration-clap
NAME=OrchestrationStage

usage() {
    echo "usage: $0 clap|vst3 [vX.Y.Z | path/to/$NAME-macos-<format>.zip]" >&2
    exit 2
}

[ "$(uname -s)" = Darwin ] || { echo "This script is for macOS." >&2; exit 1; }

case "${1:-}" in
    clap) folder=CLAP ext=clap ;;
    vst3) folder=VST3 ext=vst3 ;;
    *) usage ;;
esac
source=${2:-latest}
asset="$NAME-macos-$ext.zip"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

if [ -f "$source" ]; then
    zip=$source
else
    case "$source" in
        latest) url="https://github.com/$REPO/releases/latest/download/$asset" ;;
        v*) url="https://github.com/$REPO/releases/download/$source/$asset" ;;
        *) usage ;;
    esac
    zip="$tmp/$asset"
    echo "Downloading $url"
    curl -fL --progress-bar -o "$zip" "$url"
fi

ditto -x -k "$zip" "$tmp/x"
bundle="$tmp/x/$NAME-macos-$ext/$NAME.$ext"
[ -d "$bundle" ] || { echo "$NAME.$ext not found in $zip" >&2; exit 1; }

dest_dir="$HOME/Library/Audio/Plug-Ins/$folder"
dest="$dest_dir/$NAME.$ext"
mkdir -p "$dest_dir"
# Remove first and move in rather than copying over: writing into the existing binary keeps its
# inode, the kernel then checks it against the old cached signature, and the host's plug-in
# scanner gets killed.
rm -rf "$dest"
mv "$bundle" "$dest"
# A browser download is quarantined, and Gatekeeper refuses to let a host load a quarantined
# plug-in that is not notarised.
xattr -dr com.apple.quarantine "$dest" 2>/dev/null || true
# Studio Pro rescans a plug-in only when the bundle directory's modification time changes, and
# extraction restores the time stored in the archive.
touch "$dest"

echo "Installed $dest"
echo "Restart your DAW to load it."
