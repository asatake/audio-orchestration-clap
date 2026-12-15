#!/bin/sh
# macOS only: regenerates the manual's screenshots with the editor's CPU-rasterizer preview harness.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cd "$root"
STAGE_PREVIEW_DIR="$tmp" cargo test -p orchestration_stage --locked --release preview_screenshots -- --ignored

mkdir -p "$here/img"
for f in "$tmp"/*.png; do
  # The harness writes uncompressed PNGs (~6.5 MB each); re-encoding with sips brings them to ~0.5 MB.
  sips -s format png "$f" --out "$here/img/$(basename "$f")" >/dev/null
done
