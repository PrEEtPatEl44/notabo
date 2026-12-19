# Porridge

A private, Granola-style AI meeting notepad for macOS. Rust core, Tauri v2 shell, React UI.

It records meetings without a bot (mic + system audio), transcribes them live, and turns
your rough notes into clean meeting notes. You can chat with your meetings, run saved
recipes, and expose everything to agents like Claude through MCP.

> Private personal project. Not affiliated with Granola. The UI follows Granola's layout
> and interaction model as a reference; it ships no Granola code, fonts, icons or sounds.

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
| Backend | Self-hostable `porridge-server` (Docker or AWS Lambda) holds the provider keys; see `docs/SELF-HOSTING.md` |
| Enterprise | SSO (OIDC, later SAML) on the server |

## Layout

```
crates/
  porridge-core    domain types
  porridge-store   SQLite + FTS5 store
  porridge-stt     speech-to-text provider trait + providers
src-tauri/         Tauri v2 app shell (Rust)
src/               React + TypeScript UI
docs/              architecture, testing, self-hosting, MCP, backlog
```

More crates (audio, detect, llm, mcp) are added by their stories. See
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/BACKLOG.md](docs/BACKLOG.md).

## Develop

```sh
pnpm install
cargo test --workspace --exclude porridge   # core crates, fast
pnpm tauri dev                              # full app; first build takes several minutes
```

## Credits

Audio capture and meeting detection draw on [anarlog](https://github.com/fastrepl/anarlog)
(MIT, Fastrepl, Inc.). Any code reused from it keeps its MIT notice.
