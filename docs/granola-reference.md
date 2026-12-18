# Granola reference notes

Findings from inspecting Granola for Mac **7.971.4** (`/Applications/Granola.app`) as a UX
reference. Extracted bundles and screenshots stay local in `reference/` (git-ignored).
Nothing from the bundle (code, fonts, icons, sounds, images) is copied into this repo.

## App structure

Electron + React (`@granola/desktop`). The main process spawns one helper process per
capability, which maps well onto Porridge's crates:

| Granola process | What it does | Porridge equivalent |
|---|---|---|
| `mic_monitor_v2_process`, `macos_mic_apps_with_devices_process` | Polls which processes are using an input device (per process ID) | `porridge-detect` |
| `third_party_meeting_automation_process` | "Chat paste": focuses the Zoom / Meet / Teams chat field through Accessibility, pastes the consent message from the pasteboard and sends it; retries each stage | `porridge-ax` consent message |
| `accessibility_process`, `speaker_name_match` | Accessibility (AX) snapshots of the meeting UI to read participant names | `porridge-ax` participants |
| `speaker_embedding_process` | Local voice-embedding model, used to match diarized speakers to names | speaker matching story |
| `local_asr_process` | On-device speech recognition | local STT provider |
| `screen_capture_process` | Snapshots of shared screens | later |
| `local_wake_word_process`, `dictation_utils_process` | Dictation features | out of scope |
| `sqlite_process` | Local database (`better-sqlite3-multiple-ciphers`, encrypted) | `porridge-store` |

Person recognition in Granola uses Accessibility plus voice embeddings, not a browser extension.

## Design system ("oats")

Palette (light theme uses the neutral and green scales):

| Token | Hex | Token | Hex |
|---|---|---|---|
| neutral-50 (background) | `#fcfcf8` | green-50 | `#f2f6e1` |
| neutral-100 (window, secondary bg) | `#f7f7f2` | green-100 | `#e5eacd` |
| neutral-150 | `#f2f2ec` | green-200 | `#d1e043` |
| neutral-200 | `#eaebe5` | green-300 | `#b2c248` |
| neutral-300 | `#d5d5d2` | green-400 | `#788c15` |
| neutral-400 | `#acada8` | green-500 (accent) | `#5b6f00` |
| neutral-500 | `#818179` | green-600 | `#434625` |
| neutral-600 (secondary text) | `#72726e` | grass-green-500 (live audio bars) | `#74bd00` |
| neutral-700 | `#4e4d4b` | red-300 (danger) | `#e95d3d` |
| neutral-800 | `#292929` | yellow-200 | `#febe29` |
| neutral-900 (primary text) | `#212121` | blue-300 | `#4691e2` |
| neutral-950 (dark bg) | `#1e1e1e` | off-black (borders, warm tint) | `#47432a` |

Borders are warm, low-alpha off-black: `#625a220f` (primary), `#56512e1f` (strong).
Dark theme swaps to the neutral-900/950 range with white-alpha borders.

Fonts: body `KMR Melange Grotesk` → fallback `Inter Variable`; display `Quadrant Notepad` →
fallback `IBM Plex Serif`; mono `JetBrains Mono`. Porridge uses the open fallbacks.
Body font weight "book" is 430.

## Features to match

The full feature inventory, with sources, is in the fn-flow notetaker PRD (vault:
`Projects/fn-flow/Plans/notetaker-prd.md`, section 3.1.1). The screen-by-screen layout and
component spec is in [`ui-spec.md`](ui-spec.md).
