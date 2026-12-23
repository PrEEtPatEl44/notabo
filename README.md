# Notabo

A private, Granola-style AI meeting notepad for macOS. Rust core, Tauri v2 shell, React UI.

It records meetings without a bot (mic + system audio), transcribes them live, and turns
your rough notes into clean meeting notes. You can chat with your meetings, run saved
recipes, and expose everything to agents like Claude through MCP.

> Private personal project. Not affiliated with Granola. It ships no Granola code,
> fonts, icons or sounds.

## Features (planned)

| Area | What it does |
|---|---|
| Capture | Mic ("Me") + system audio ("Them"), no meeting bot; in-person mode (mic only) |
| Transcription | Deepgram streaming (default), OpenRouter speech-to-text, or a local on-device model |
| Notes | Your notes in black, AI additions in grey, per-line source links; templates; `/` picker |
| Detection | Detects Zoom and Google Meet calls, prompts to take notes, auto-stops |
| Consent | Posts "this meeting is being transcribed" into the Zoom / Meet chat |
| Chat | Chat with one meeting or all of them, with citations; model of your choice via OpenRouter |
| Recipes | Saved prompts run with `/` in chat, single- or multi-meeting |
| People | Participant names from Zoom / Meet, matched to speakers; people and company pages |
| Customer calls | Auto-detects external sales / customer calls and applies the sales template |
| MCP | Local MCP server so Claude and other agents can read your meetings |
| Backend | Self-hostable `notabo-server` (Docker or AWS Lambda) holds the provider keys; see `docs/SELF-HOSTING.md` |
| Enterprise | SSO (OIDC, later SAML) on the server |

## Local transcription accuracy

Notabo is getting an on-device option that keeps the audio on your Mac, using
[Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra) (still being built).
We measured it on public recordings, played at real call speed through Notabo's own live
transcription code, and compared the result with the published human transcripts.
Lower is better.

| Speech | Words | Wrong words |
|---|---|---|
| English, European Parliament speeches | 17,784 | 2.9% |
| English, company earnings calls | 15,418 | 7.3% |
| English, read sentences | 3,550 | 4.3% |
| Italian, read sentences | 8,328 | 2.9% |
| French, read sentences | 4,095 | 4.9% |
| German, read sentences | 1,199 | 4.4% |
| Changing between English, Italian, French and German at every turn | 11,358 | 4.2% |

- **No language to choose.** The model works out the language by itself. Setting it to
  English changed 1 of 634 English recordings, and only a currency sign in it.
- **Changing language costs next to nothing.** The same sentences played one language at a
  time gave 4.1%.
- **Italian European Parliament speeches gave 15.1%** (8,699 words). Many of those published
  transcripts are edited or don't line up with the audio, so this overstates the mistakes.
- **Not measured:** people talking over each other, noisy rooms, and mixing languages within
  one sentence. The model may have seen some of these public recordings in training.

"Wrong" counts changed, missing and added words, ignoring capitals and punctuation. Numbers
are compared in one written form, and very quiet read sentences were turned up first.
Measured in December 2026 on an Apple silicon Mac. Recordings:
[VoxPopuli](https://huggingface.co/datasets/facebook/voxpopuli) and
[FLEURS](https://huggingface.co/datasets/google/fleurs), plus the cleaned English
[VoxPopuli](https://huggingface.co/datasets/ArtificialAnalysis/VoxPopuli-Cleaned-AA) and
[Earnings-22](https://huggingface.co/datasets/ArtificialAnalysis/Earnings22-Cleaned-AA) sets.

## Layout

```
crates/
  notabo-core    domain types
  notabo-store   SQLite + FTS5 store
  notabo-stt     speech-to-text provider trait + providers
src-tauri/         Tauri v2 app shell (Rust)
src/               React + TypeScript UI
docs/              architecture, testing, self-hosting, MCP, backlog
```

More crates (audio, detect, llm, mcp) are added by their stories. See
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/BACKLOG.md](docs/BACKLOG.md).

## Develop

```sh
pnpm install
cargo test --workspace --exclude notabo   # core crates, fast
pnpm tauri dev                              # full app; first build takes several minutes
```

## Credits

Audio capture and meeting detection draw on [anarlog](https://github.com/fastrepl/anarlog)
(MIT, Fastrepl, Inc.). Any code reused from it keeps its MIT notice.
