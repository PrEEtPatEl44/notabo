# Notabo — agent notes

Private Granola-style meeting notepad. Rust workspace + Tauri v2 + React/TS.

Called Porridge until December 2026. These keep the old name because saved data, permissions
or the live server depend on them; don't rename them: the app identifier `dev.porridge.app`
(data folder, Keychain, macOS permissions), `porridge.db`, `PORRIDGE_*` variables, the
"Porridge Dev" signing certificate, and the AWS names (`porridge-server`, `/porridge/*`).

- Backlog lives in Linear (team PRE, project "Notabo — Granola-style notetaker"). Branch per
  story: `pre-<n>-<slug>`. Worktrees go in `~/codes/worktrees/porridge/<name>`.
- `main` gets changes through PRs only.
- Fast checks: `cargo test --workspace --exclude notabo`, `cargo clippy --workspace --exclude notabo -- -D warnings`, `pnpm build`.
- The full app build (`pnpm tauri dev` / `pnpm tauri build`) takes minutes the first time; the user runs it.
- UI looks and works like Linear (dark first, near-neutral greys, one indigo accent, Inter with Gantari for titles and headings only,
  sidebar plus an inset panel); colours and sizes live in `src/styles/tokens.css`. Look at it with
  `pnpm dev:mock` and `/?demo`. It must not look like Granola. Never copy code, fonts, icons,
  logos, sounds or images from Linear or Granola. `docs/granola-reference.md` and `docs/ui-spec.md`
  describe the old look; they are local only and git-ignored, never commit them. Screenshots stay
  in git-ignored `reference/`.
- Code reused from `~/codes/anarlog` (MIT) keeps its license notice.
- Provider API keys (Deepgram, OpenRouter) live only on `notabo-server`, never on the laptop
  (see `docs/SELF-HOSTING.md`), and so does the Google OAuth client secret. The app signs in
  with Google and holds only the server's session token (or a dev device token), in the macOS
  Keychain; never put it in SQLite, files or logs. `.env` is for local dev and tests only.
- `notabo-server` must stay self-hostable: one Docker image for `docker compose` and AWS
  Lambda (`infra/aws`, profile `personal`). Never deploy with the `work*` AWS profiles.
- Don't run `terraform apply` or long Docker builds; give the user the command.
