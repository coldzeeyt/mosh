# Mosh

Self-hosted chat with text, voice, video and screen sharing.

```
server/   Rust API + WebSocket gateway (axum, sqlx/Postgres)
web/      Web client (SvelteKit, static SPA)
e2e/      Browser tests (Playwright)
docs/     Design notes (schema, gateway events)
deploy/   Deploy configs
sfu/      Rust media server (str0m SFU)
desktop/  Tauri desktop app            (Phase 3+)
sounds/   Sound generator              (Phase 4)
```

Run it: `docker compose up --build`, then open http://localhost:8080.
Deploying: see [DEPLOY.md](DEPLOY.md). Schema and gateway events:
[docs/phase1-design.md](docs/phase1-design.md).

## Tests

```sh
# API + gateway integration tests (needs Postgres; database must exist)
TEST_DATABASE_URL=postgres://postgres@localhost/mosh_test cargo test -p mosh-server

# Two-browser chat flow against a running server
MOSH_URL=http://localhost:8080 node e2e/chat-flow.cjs

# Two-browser voice: join, audio both ways, mute, leave, DM call ring/accept.
# Needs the API and SFU running. Optional: FORCE_RELAY=1 (media only through TURN),
# SFU_RESTART_CMD="<command that restarts the SFU>" (checks automatic reconnect).
MOSH_URL=http://localhost:8080 node e2e/voice-call.cjs

# Two-browser video: camera arrives, simulcast layers switch, Go Live (VP9/AV1),
# two streams at once, LIVE badges, phone width, video in a DM call.
MOSH_URL=http://localhost:8080 node e2e/video-call.cjs
```
