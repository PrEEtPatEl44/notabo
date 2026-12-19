# Porridge — agent notes

Private Granola-style meeting notepad. Rust workspace + Tauri v2 + React/TS.

- Backlog lives in Linear (team PRE, project "Porridge — Granola-style notetaker"). Branch per
  story: `pre-<n>-<slug>`. Worktrees go in `~/codes/worktrees/porridge/<name>`.
- `main` gets changes through PRs only.
- Fast checks: `cargo test --workspace --exclude porridge`, `cargo clippy --workspace --exclude porridge -- -D warnings`, `pnpm build`.
- The full app build (`pnpm tauri dev` / `pnpm tauri build`) takes minutes the first time; the user runs it.
- UI follows Granola (notes in `docs/granola-reference.md` and `docs/ui-spec.md`, local only and
  git-ignored: never commit them), but never copy code, fonts, icons, sounds or
  images from the Granola bundle. Screenshots stay in git-ignored `reference/`.
- Code reused from `~/codes/anarlog` (MIT) keeps its license notice.
- Provider API keys (Deepgram, OpenRouter) live only on `porridge-server`, never on the laptop
  (see `docs/SELF-HOSTING.md`), and so does the Google OAuth client secret. The app signs in
  with Google and holds only the server's session token (or a dev device token), in the macOS
  Keychain; never put it in SQLite, files or logs. `.env` is for local dev and tests only.
- `porridge-server` must stay self-hostable: one Docker image for `docker compose` and AWS
  Lambda (`infra/aws`, profile `personal`). Never deploy with the `work*` AWS profiles.
- Don't run `terraform apply` or long Docker builds; give the user the command.
