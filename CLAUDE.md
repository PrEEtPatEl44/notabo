# Porridge — agent notes

Private Granola-style meeting notepad. Rust workspace + Tauri v2 + React/TS.

- Backlog lives in Linear (team PRE, project "Porridge — Granola-style notetaker"). Branch per
  story: `pre-<n>-<slug>`. Worktrees go in `~/codes/worktrees/porridge/<name>`.
- `main` gets changes through PRs only.
- Fast checks: `cargo test --workspace --exclude porridge`, `cargo clippy --workspace --exclude porridge -- -D warnings`, `pnpm build`.
- The full app build (`pnpm tauri dev` / `pnpm tauri build`) takes minutes the first time; the user runs it.
- UI follows Granola (see `docs/granola-reference.md`), but never copy code, fonts, icons, sounds or
  images from the Granola bundle. Screenshots stay in git-ignored `reference/`.
- Code reused from `~/codes/anarlog` (MIT) keeps its license notice.
- API keys go in the macOS Keychain, never in SQLite, files or logs.
