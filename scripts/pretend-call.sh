#!/bin/bash
# Has Notabo's own code sit in on a pretend Google Meet or Zoom call: a separate
# window where three made-up people talk for half a minute (see pretend/).
# Nothing reaches Google or Zoom. It plays sound and uses the microphone.
#
#   scripts/pretend-call.sh meet|zoom [folder for what happened]
set -euo pipefail
cd "$(dirname "$0")/.."
kind="${1:-}"
case "$kind" in meet | zoom) ;; *) echo "usage: $0 meet|zoom [folder]" >&2; exit 2 ;; esac
out="${2:-$(mktemp -d)}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"

# Everyone's lines, spoken by the Mac's own voices.
node -e '
  const { readFileSync } = require("node:fs");
  const call = JSON.parse(readFileSync("pretend/call.json", "utf8"));
  for (const l of call.lines) console.log(call.people.find((p) => p.name === l.who).voice + "\t" + l.text);
' | {
  i=0
  while IFS=$'\t' read -r voice text; do
    file="$out/line-$i.wav"
    # A Mac without that voice uses its default one.
    say -v "$voice" -o "$file" --data-format=LEI16@24000 "$text" </dev/null 2>/dev/null ||
      say -o "$file" --data-format=LEI16@24000 "$text" </dev/null
    i=$((i + 1))
  done
}

if [ "$kind" = meet ]; then
  launch="node pretend/meet.mjs '$out'"
else
  app="$out/Pretend Zoom.app/Contents"
  mkdir -p "$app/MacOS"
  cat > "$app/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>us.zoom.notabo-test</string>
  <key>CFBundleName</key><string>Pretend Zoom</string>
  <key>CFBundleExecutable</key><string>Pretend Zoom</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSMicrophoneUsageDescription</key><string>Pretends to be in a call, to test Notabo.</string>
</dict></plist>
PLIST
  swiftc -swift-version 5 pretend/zoom.swift -o "$app/MacOS/Pretend Zoom"
  codesign --force --sign - "$out/Pretend Zoom.app"
  launch="'$app/MacOS/Pretend Zoom' '$PWD/pretend/call.json' '$out'"
fi

echo "What happened is written to $out"
NOTABO_PRETEND_KIND="$kind" NOTABO_PRETEND_DIR="$out" NOTABO_PRETEND_LAUNCH="cd '$PWD' && exec $launch" \
  cargo test -q -p notabo --lib pretend::sits_in -- --ignored --nocapture
