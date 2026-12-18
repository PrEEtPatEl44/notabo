# Architecture

## Shape

```
┌──────────────────────── Tauri v2 app (src-tauri) ────────────────────────┐
│ React UI (src/)  ⇄  Tauri commands / events                               │
│                                                                           │
│  porridge-audio ─► porridge-stt ─► transcript events ─► porridge-store    │
│  (mic + system)    (Deepgram /       (Me / Them,          (SQLite, FTS5)  │
│                     OpenRouter /      speakers)                 ▲         │
│                     local)                                      │         │
│  porridge-detect ─► "Meeting detected" ─► start capture         │         │
│  (mic-in-use per process, Meet tab, calendar)                   │         │
│  porridge-ax ─► consent message into Zoom/Meet chat,            │         │
│                 participant names for speaker matching          │         │
│  porridge-llm ─► enhanced notes, chat, recipes (OpenRouter) ────┘         │
└───────────────────────────────────────────────────────────────────────────┘
         porridge-mcp (stdio binary) ── reads the same SQLite file ──► Claude, other agents
         porridge-server (later)     ── sync, accounts, SSO, remote MCP
```

## Decisions

| Decision | Why |
|---|---|
| Tauri v2 + React/TS, Rust workspace | Rust where it matters (audio, transcription, detection, accessibility automation, MCP). Granola's UI is a React web UI, so a web UI is the only way to match it closely. |
| Local SQLite is the source of truth | Works offline; the MCP server and chat retrieval read the same file. A sync server is optional and comes with SSO. |
| STT behind `SttProvider` | Deepgram is the default (streaming, diarization). Deepgram gives a one-time $200 signup credit, then pay-as-you-go, so a local provider is the free and private fallback. OpenRouter also has a speech-to-text endpoint. |
| LLM through OpenRouter | One key, any model; the user picks the model for notes and chat. |
| Consent message and participant names via macOS Accessibility | This is how the reference app does it (see `granola-reference.md`). No meeting bot, and no browser extension needed for v1. |
| MCP: local stdio first | Works with Claude Desktop / Claude Code immediately, with no server. A remote MCP with OAuth comes with the sync server. |
| Open fonts only | Inter (sans), IBM Plex Serif (display), JetBrains Mono. These are the reference app's own fallbacks; its primary fonts are commercial. |

## Data location

`~/Library/Application Support/dev.porridge.app/porridge.db`. API keys live in the macOS
Keychain, never in the database.
