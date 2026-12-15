#!/bin/sh
#   build.sh [--pdf]
#
# MDBOOK and CHROME override the mdbook and Chrome/Chromium binaries.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
out="$here/book"
mdbook=${MDBOOK:-mdbook}

pdf=0
for arg in "$@"; do
  case $arg in
    --pdf) pdf=1 ;;
    *) echo "usage: $0 [--pdf]" >&2; exit 2 ;;
  esac
done

chrome=
if [ "$pdf" -eq 1 ]; then
  mac_chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
  if [ -n "${CHROME:-}" ]; then
    chrome=$CHROME
  elif [ -x "$mac_chrome" ]; then
    chrome=$mac_chrome
  else
    for c in chromium chromium-browser google-chrome; do
      if command -v "$c" >/dev/null 2>&1; then
        chrome=$(command -v "$c")
        break
      fi
    done
  fi
  if [ -z "$chrome" ]; then
    echo "error: --pdf needs Chrome or Chromium; set \$CHROME to its path" >&2
    exit 1
  fi
fi

for lang in ja en; do
  "$mdbook" build "$here/$lang" -d "$out/$lang"
done
cp "$here/index.html" "$out/index.html"

if [ "$pdf" -eq 1 ]; then
  for lang in ja en; do
    "$chrome" --headless --disable-gpu --no-pdf-header-footer \
      --print-to-pdf="$out/OrchestrationStage-manual-$lang.pdf" \
      "file://$out/$lang/print.html"
  done
fi
