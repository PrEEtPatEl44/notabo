# Self-hosting notabo-server

Notabo's provider keys (Deepgram, OpenRouter) live only on notabo-server.
You **sign in with Google** from the app; the server checks your email against
its allowlist and gives the app a session token (kept in the Keychain). With
it, the app:

- gets a short-lived Deepgram token (10 minutes by default) for each live
  transcription connection, kept in memory only. This is only when Deepgram is
  chosen in Settings: by default, transcription runs on the Mac;
- sends AI requests (notes, chat) through the server, which adds the
  OpenRouter key and streams the answer back.

So no provider key is ever stored on, or recoverable from, a laptop.

The app asks Deepgram not to keep the audio (`mip_opt_out=true`) on every
connection. See [Your data at Deepgram](https://developers.deepgram.com/trust-security/your-data).

## Set up Sign in with Google

Once per server, in the [Google Cloud console](https://console.cloud.google.com/),
signed in with your own Google account:

1. Create a project (no organisation needed).
2. **Google Auth Platform › Branding**: app name and support email.
3. **Audience**: *External*, and leave it in **Testing**, with the people who
   should use the server as **test users**.
4. **Clients › Create client › Desktop app**. Copy the client ID and secret
   into `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` (the secret is shown only
   once).
5. Set `NOTABO_ALLOWED_EMAILS` to the same people, and
   `NOTABO_SESSION_SECRET` to `openssl rand -hex 32`.

Signing in only requests the `openid` and `email` scopes, so Google doesn't need to
verify the app. **`NOTABO_ALLOWED_EMAILS` is what keeps others out.** Google
does not enforce the test-user list for these basic scopes: in a test on
2026-12-18 another Google account got as far as the server, which refused it
("… isn't allowed to use this Notabo server") without issuing a session.

### Google Calendar (optional)

For **Settings › Calendar › Connect Google Calendar** in the app, in the same
Google Cloud project:

1. **APIs & Services › Library**: enable the **Google Calendar API**.
2. **Google Auth Platform › Data Access**: add the scope
   `https://www.googleapis.com/auth/calendar.readonly`.
3. **Audience**: while the app is in *Testing*, only test users can connect,
   and Google ends the connection after **7 days**, so the app asks to connect
   again every week. **Publish app** stops that. Google then shows an
   "unverified app" warning when you connect (Advanced › Go to …), which is
   expected for your own server.

The server only adds the client secret when the app trades Google's code or
refresh token. It stores no Google token and never sees an event: the refresh
token is in the Mac's Keychain, and the app reads the calendar from Google
directly.

## If names stop appearing in Google Meet

The app finds who's talking by three CSS class names in Meet's page. Google can
rename them; lines then say "Speaker 1" instead of a name. Set the new ones on
the server and restart it, with no new app build needed:

```sh
NOTABO_MEET_MARKERS={"tile":"…","own_tile":"…","talking":"…"}
```

On AWS it's the SSM parameter `/notabo/meet-markers`. Leave out what hasn't
changed. To find them, join a call from two accounts and run
`cargo run -p notabo-ax --example meet_watch -- <browser pid>`.

## Run with Docker Compose

```sh
cp server.env.example server.env      # add the provider keys and the Google settings
docker compose up -d --build
curl localhost:8080/healthz           # → ok
```

In the app, set the server URL in Settings › Server and click **Sign in with
Google**.

Put it behind HTTPS before using it beyond your own machine.

## Run on AWS

See [`infra/aws/README.md`](../infra/aws/README.md). The same image runs on
Lambda behind a function URL, with secrets in SSM Parameter Store.

## API

| Route | Auth | Purpose |
|---|---|---|
| `GET /healthz` | none | liveness |
| `GET /v1/auth/config` | none | `{ "google_client_id" }` so the app knows which Google client to use |
| `POST /v1/auth/google` | none | `{ code, code_verifier, redirect_uri }` from the app's PKCE flow → `{ token, email, expires_at }` |
| `POST /v1/stt/deepgram/token` | session or device token | `{ "token", "expires_in" }` for Deepgram's live API (`Authorization: Bearer <token>`) |
| `GET /v1/providers/check` | session or device token | `{ "deepgram": {ok, message}, "openrouter": {ok, message} }`: checks the server's keys at no cost (used by the app's Test button) |
| `GET /v1/meet/markers` | session or device token | `NOTABO_MEET_MARKERS`, or `{}` (see below) |
| `POST /v1/calendar/google/connect` | session or device token | `{ code, code_verifier, redirect_uri }` for the read-only calendar scope → `{ refresh_token, access_token, expires_in }` |
| `POST /v1/calendar/google/token` | session or device token | `{ refresh_token }` → `{ access_token, expires_in }`; a 409 `{ "code": "calendar_disconnected" }` means connect again |
| `POST /v1/llm/chat/completions` | session or device token | OpenAI-style chat request, forwarded to OpenRouter; streams if `"stream": true` |

Tokens are sent as `Authorization: Bearer …`. A 401 answers
`{ "code": "signed_out" }`: the app asks you to sign in again.

- **Session tokens** (`pss_…`) come from Sign in with Google and last 30 days.
  They are signed with `NOTABO_SESSION_SECRET`, so the server stores no
  sessions. To revoke one person, remove their email from
  `NOTABO_ALLOWED_EMAILS`; to sign everyone out, change the secret.
- **Device tokens** (`pdt_…`) are for tests and headless clients. Make one with
  `notabo-server new-device-token <name>`; the server stores only SHA-256
  hashes (`NOTABO_DEVICE_TOKENS=name:hash,...`). Remove an entry to revoke it.

Sign-in doesn't cap spending: anyone signed in can use the provider keys.
Give the OpenRouter key a credit limit, and set a budget alert on the host.
