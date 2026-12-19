# Porridge as an MCP server

`porridge-mcp` lets Claude (and any other MCP client) search and read your
Porridge meetings. It runs on your Mac over stdio and reads the app's local
database **read-only**. Nothing leaves your machine except what the agent you
connect it to sends to its own model.

## Install

```sh
cargo install --path crates/porridge-mcp   # puts porridge-mcp in ~/.cargo/bin
```

Reinstall it whenever you update the app: it reads the app's database
directly, so it has to understand the same database version.

## Connect

Claude Code:

```sh
claude mcp add porridge -- ~/.cargo/bin/porridge-mcp
```

Claude Desktop (`~/Library/Application Support/Claude/claude_desktop_config.json`):

```json
{ "mcpServers": { "porridge": { "command": "/Users/<you>/.cargo/bin/porridge-mcp" } } }
```

By default it reads `~/Library/Application Support/dev.porridge.app/porridge.db`
(the app's database). Use `--db <path>` or `PORRIDGE_DB` for another one.

## Tools

| Tool | What it returns |
|------|-----------------|
| `search_meetings` | Meetings matching words (titles, notes, transcripts), a date range and/or a participant, with highlighted snippets |
| `list_meetings` | Meetings newest first, optionally within a date range |
| `get_meetings` | Up to 10 meetings in full: time, attendees, my notes, enhanced notes |
| `get_meeting_transcript` | One meeting's transcript with timestamps and Me / Them |
| `list_people` | People from your meetings, with how many meetings each was in |

Every result carries the meeting ID and a `porridge://meeting/<id>` link.

## How it behaves

- Read-only: the database is opened with SQLite's read-only flag and
  `query_only`, and never migrated. If the app is newer or older than the
  server, the tools say so instead of guessing.
- Each call opens the database fresh, so it works while the app is closed,
  is safe while the app is recording (WAL), and always sees the latest notes.

## Try it without your own meetings

```sh
cargo run -p porridge-mcp --example seed -- /tmp/demo.db
claude mcp add porridge-demo -- "$PWD/target/debug/porridge-mcp" --db /tmp/demo.db
```
