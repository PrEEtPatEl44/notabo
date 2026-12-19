#!/bin/sh
# Live check for call detection (PRE-95). macOS only; needs the mic and,
# for the call steps, Zoom and/or Chrome. CI can't run this (no mic, no
# Zoom, no permission prompts); run it before merging detection changes.
#
#   scripts/live-check.sh            # everything
#   scripts/live-check.sh --no-calls # only the checks that need no call
#
# Uses only made-up content: start calls with nobody else in them.
set -u
cd "$(dirname "$0")/.."
pass=0; fail=0
ok()   { pass=$((pass + 1)); printf '  \033[32mPASS\033[0m %s\n' "$1"; }
bad()  { fail=$((fail + 1)); printf '  \033[31mFAIL\033[0m %s\n' "$1"; }
step() { printf '\n%s\n' "$1"; }
ask()  { printf '\n>>> %s (press Return when done) ' "$1"; read -r _; }

watch() { cargo run -q -p porridge-detect --example mic_watch -- "$@"; }

step "1. Detector unit and macOS tests (AppleScript never launches a browser, Meet URL shape, sleep clock)"
if cargo test -q -p porridge-detect >/dev/null 2>&1; then ok "porridge-detect tests"; else bad "porridge-detect tests (run: cargo test -p porridge-detect)"; fi

step "2. Sees a process using the mic, and ignores its own"
if watch 2>&1 | grep -q "this process"; then ok "mic_watch saw its own process"; else bad "mic_watch (does the terminal have microphone permission?)"; fi

if [ "${1:-}" = "--no-calls" ]; then
  step "Skipped the call steps (--no-calls)."
else
  step "3. Zoom"
  ask "Start a Zoom meeting with only yourself, audio on and unmuted"
  if watch --wait zoom; then ok "Zoom on the mic is classified as Zoom"; else bad "no Zoom seen on the mic within 120 s"; fi
  ask "End the Zoom meeting for everyone"
  if watch --wait zoom --gone; then ok "Zoom released the mic"; else bad "Zoom still on the mic after 120 s"; fi

  step "4. Google Meet in Chrome"
  ask "In Chrome, open meet.google.com, start an instant meeting, mic on"
  if watch --wait browser; then ok "the browser on the mic is classified as a browser"; else bad "no browser seen on the mic within 120 s"; fi
  ask "Leave the Meet call"
  if watch --wait browser --gone; then ok "the browser released the mic"; else bad "browser still on the mic after 120 s"; fi
fi

step "In the app (see docs/TESTING.md): the Meeting detected prompt, Take notes, the Stopping soon countdown."
printf '\n%s passed, %s failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
