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
sounds/   Sound generator (output in web/static/sounds)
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

# Two-browser sounds: each event plays the right sound through Web Audio,
# switched-off sounds and Do Not Disturb stay quiet, rings loop and stop.
MOSH_URL=http://localhost:8080 node e2e/sounds.cjs
```

## Sounds

Every UI sound is synthesized by `sounds/generate.py` (numpy + ffmpeg); nothing
is sampled. Edit a sound's function there and run:

```sh
python3 sounds/generate.py              # all sounds
python3 sounds/generate.py --only mute  # one sound
python3 sounds/generate.py --wav /tmp/w # also keep WAVs to listen to
```

It writes `.ogg` and `.m4a` (for Safari versions without Ogg) to
`web/static/sounds/`, all matched to -20 LUFS, and their measured levels to
`sounds/levels.json`.
