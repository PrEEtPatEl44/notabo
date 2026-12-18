# Self-hosting porridge-server

Porridge's provider keys (Deepgram, OpenRouter) live only on porridge-server.
The desktop app holds a revocable **device token**, and with it:

- gets a short-lived Deepgram token (10 minutes by default) for each live
  transcription connection, kept in memory only;
- sends AI requests (notes, chat) through the server, which adds the
  OpenRouter key and streams the answer back.

So no provider key is ever stored on, or recoverable from, a laptop.

## Run with Docker Compose

```sh
cp server.env.example server.env      # add DEEPGRAM_API_KEY and OPENROUTER_API_KEY
docker compose run --rm porridge-server new-device-token laptop
# put the printed name:hash entry in PORRIDGE_DEVICE_TOKENS in server.env
docker compose up -d --build
curl localhost:8080/healthz           # → ok
```

Put it behind HTTPS before using it beyond your own machine.

## Run on AWS

See [`infra/aws/README.md`](../infra/aws/README.md). The same image runs on
Lambda behind a function URL, with secrets in SSM Parameter Store.

## API

| Route | Auth | Purpose |
|---|---|---|
| `GET /healthz` | none | liveness |
| `POST /v1/stt/deepgram/token` | device token | `{ "token", "expires_in" }` for Deepgram's live API (`Authorization: Bearer <token>`) |
| `GET /v1/providers/check` | device token | `{ "deepgram": {ok, message}, "openrouter": {ok, message} }`: checks the server's keys at no cost (used by the app's Test button) |
| `POST /v1/llm/chat/completions` | device token | OpenAI-style chat request, forwarded to OpenRouter; streams if `"stream": true` |

Device tokens are sent as `Authorization: Bearer pdt_…`. The server stores
only their SHA-256 hashes (`PORRIDGE_DEVICE_TOKENS=name:hash,...`). Remove an
entry to revoke that device.
