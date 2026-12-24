# Testing

## What runs on every PR (CI)

Only one job needs a Mac: GitHub is often short of them and fails a job it can't find one for.

| Check | Runs on | Covers |
|---|---|---|
| `cargo test` for the crates that don't need macOS | Linux | store, LLM prompts and citations, speech-to-text, `notabo-server`, MCP server over stdio |
| `cargo test --workspace` | Mac | all of the above, plus `notabo-audio`, `notabo-ax`, `notabo-detect` (classifying apps, the call tracker, the Meet AppleScript and URL check, the sleep clock), settings, the TS ↔ Rust command contract, auto-stop (`autostop.rs`), and the **detection timelines** in `brain.rs`: a call prompts, ends, counts down and stops, second by second |
| `pnpm test:ui --project=webkit` | Linux | the UI against a mock backend, including the Meeting detected and Stopping soon windows and recipes |

## What can't run in CI

Hosted macOS runners have no microphone, no Zoom, and can't grant macOS permissions. So real calls are checked on your Mac:

```sh
scripts/live-check.sh            # unit checks, the mic, then a solo Zoom and Meet call
scripts/live-check.sh --no-calls # just the parts that need no call
```

## Before merging detection, auto-stop or recipe changes

Run the app from the branch (`pnpm tauri dev`; quit any other Notabo first). Use calls with only yourself in them.

**Detection**
- [ ] Solo Zoom meeting, unmuted: "Meeting detected · Zoom" appears top right within ~6 s.
- [ ] Instant Google Meet in Chrome: "Meeting detected · Google Meet" appears (first time: macOS asks to let the app control Chrome).
- [ ] The card slides in at the side of the screen. Take notes shrinks it into the recording pill; Dismiss slides it out. Left alone for 20 seconds it gets small, and a click brings it back.
- [ ] Settings › Zoom off: no prompt for Zoom, but auto-stop still works on a note you started yourself.

**Auto-stop**
- [ ] End the call: "Call ended · Stopping in 15 s" appears ~10 s later; letting it run out stops the note and writes AI notes.
- [ ] Keep recording cancels it and the note keeps recording.
- [ ] Muted for 20 s mid-call: no countdown.
- [ ] Close the lid while recording, reopen: the note has stopped.
- [ ] Auto-stop switch off: nothing stops by itself.

**Overlay** (while recording, when Notabo isn't in front)
- [ ] Start a note yourself: Notabo stays where it is. Go to another app: a small upright pill with sound bars appears at the right of the screen. Click it, the Dock icon or the menu-bar icon to bring Notabo back, and the pill goes away. Start one from "Meeting detected" instead: Notabo stays out of the way, and the call keeps the keyboard.
- [ ] Make the call full screen: the pill is still there. So is the "Meeting detected" popup, if a call starts while another app is full screen.
- [ ] Point at the pill while typing in another app: the live transcript opens beside it, new lines appear as people speak, and what you type still goes to the other app. It closes when you move away.
- [ ] Click right next to the pill and the cards: the click goes to the app behind.
- [ ] Drag it anywhere and let go: it slides to the nearer side of the screen, and opens inwards from there. The next recording starts on that side, at that height.
- [ ] Click the pill: Notabo comes to the front with the note. Stop in the transcript ends the recording, and the pill slides out.
- [ ] Settings › Transcription › "Show a small overlay while recording, when Notabo isn’t in front" turns it off, also during a recording.

**Saved audio** (Settings › Save meeting audio on this Mac)
- [ ] Off: record and stop; nothing appears in `~/Library/Application Support/dev.notabo.app/recordings/`.
- [ ] On: record a synthetic `say` script, pause for ~10 s in the middle, stop. Within a few seconds the note shows a player; `recordings/<note id>/take-0.m4a` exists, plays, and is about the transcript's length minus the pause (`afinfo` shows 2 ch, 16000 Hz, aac). Left is Me, right is Them.
- [ ] Seek in the player (WebKit needs range requests for this).
- [ ] Resume the note and stop again: a second part (`take-<offset>.m4a`) appears.
- [ ] Show in Finder selects the file.
- [ ] Move the note to the trash: the folder stays. Empty the trash: the folder is gone.
- [ ] Quit the app mid-recording, relaunch: the take is finished into an `.m4a` on launch.

**Live note**
- [ ] New note starts transcribing by itself. While live, only the bars and stop button are in the header.
- [ ] Transcript swaps with the notes, follows new lines, and stays put when scrolled up.
- [ ] Stop writes the notes; Resume adds to the same note.
- [ ] Not signed in to the server: New note stays open, says why it couldn't start, and can still be typed in.

**Consent message** (macOS asks to let Notabo use the call's app. From macOS 27.3 that's in System Settings › Privacy & Security › System & App Protection Override, app by app; before, under Accessibility. Started from a terminal, Notabo has the terminal's access: `cargo run -p notabo-ax --example access -- com.brave.Browser us.zoom.xos` shows it)
- [ ] Alone in a Zoom meeting: `cargo run -p notabo-ax --example zoom_post -- "test"` prints PASS. It refuses to send unless you're the only participant.
- [ ] Settings › Consent message is off on a fresh install; turn it on for the next checks.
- [ ] Take notes in a Zoom call: the chat gets the Settings message once, the panel goes back to how it was, and the note says "Posted in Zoom chat".
- [ ] Alone in a Google Meet call with the People panel open: `cargo run -p notabo-ax --example meet_post -- "Brave Browser" "test"` prints PASS (use your browser's app name). It refuses to send unless Meet says there's 1 person. Add `open` to check that an open chat stays open.
- [ ] Take notes on Meet's "Ready to join?" page, then join: the message is posted once you're in, and the note says "Posted in Google Meet chat".
- [ ] Take notes in a Meet call with another tab in front of it: after about 20 seconds the note says what it's waiting for. Go back to the Meet tab: the message is posted once, and the note says so.
- [ ] A browser call that isn't Meet: no message and no notice.
- [ ] Without that permission, macOS asks once, the note says what to allow, and Copy message works. Allow it during the call: the message is posted.
- [ ] How it went is saved with the note: `select posted, reason from consent_posts`.

**Recipes**
- [ ] In a note's chat, `/action-items` answers with a checklist and citations.
- [ ] Copy and Add to notes work on the answer.
- [ ] A custom recipe can be created, used and deleted.

**MCP** (on a build that has `notabo-mcp`)
- [ ] `claude -p "…" --strict-mcp-config --mcp-config <file>` pointed at `notabo-mcp --db <copy>` answers from a made-up meeting with transcript timestamps. Use a copy of the database holding only made-up meetings.

**Google Calendar** (set up as in `docs/SELF-HOSTING.md`; the server must have the calendar routes)
- [ ] Settings › Calendar › Connect opens Google; after allowing, the account shows and Home shows today and tomorrow.
- [ ] Leaving the calendar box unticked on Google's page says so, and connects nothing.
- [ ] New note within 15 minutes of a meeting's start: the note takes the meeting's name.
- [ ] A meeting on Home that's about to start opens its note and transcribes; a later one only opens its note.
- [ ] A minute before a meeting with someone else in it, a card at the side of the screen counts down to it. "Join and take notes" opens the call and starts the note, and the card turns into the pill.
- [ ] The arrow next to it: "Join without notes" only opens the call, and "Meeting detected" doesn't ask again. "Remind me in 2 minutes" brings the card back.
- [ ] Joining the call yourself instead: "Meeting detected" replaces the reminder.
- [ ] While another note is recording, joining stops that one first and its notes are written.
- [ ] Disconnect empties Home's list, and Notabo is gone from myaccount.google.com/connections or only has sign-in.

### Last live run: 2026-12-19, macOS 27, Zoom and Meet in Brave

Passed: Zoom and Meet detection and prompts; made-up calls transcribed (played with `say`); mute keeps the mic open (no countdown); countdown then automatic stop with AI notes after leaving Meet; `/action-items`, Copy, Add to notes, custom recipe create and delete; MCP answering from the merged #17 build.
Not run: Keep recording, Zoom setting off, auto-stop switch off, lid close.
Found and fixed: a Keychain prompt froze the whole app, including the popups, because Keychain reads ran on the main thread.
Known gaps: the popups' buttons aren't reachable through accessibility, so a person has to click Take notes; checklist answers in chat show `- [ ]` as plain text.

**Pretend calls** (PRE-90)
`scripts/pretend-call.sh meet` and `scripts/pretend-call.sh zoom` each open a pretend call for half a minute: three made-up people talk, interrupt each other and leave. No accounts, and nothing reaches Google or Zoom. Notabo's own code sits in on it, and each check prints PASS or FAIL: noticing the call, the consent message, hearing everyone, their names (Meet only; Notabo doesn't read them in Zoom), the call's end and auto-stop.
- It plays sound, opens a window and uses the microphone, so not during a call.
- With another Chrome open, it skips asking Chrome whether the tab is a Meet call.
- Not covered: clicking the pop-ups, transcription, AI notes, and Google or Zoom changing their apps. The labels in `pretend/` are copied by hand from real calls; update them when the real ones change.

**Shortcuts for trying things without a call (dev builds only)**
- `NOTABO_FAKE_CALL=zoom`: pretends Zoom is on a call for the first minute.
- `NOTABO_SILENCE_SECS=30`: the silence stop after 30 s instead of 15 min.
