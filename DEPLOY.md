# Deploying Mosh

Mosh has two halves with different network needs:

| Part | Needs | Where |
|---|---|---|
| API + gateway + web client (one container), Postgres, file storage | HTTP/WebSocket (TCP) | Railway |
| SFU media server + TURN (coturn) | UDP ports | Fly.io or a small VPS (Phase 2) |

Railway only exposes HTTP and TCP, not UDP. WebRTC audio and video travel over
UDP, so the media pieces live elsewhere. Text chat (Phase 1) runs entirely on
Railway.

## Local: one command

```sh
docker compose up --build
```

Open http://localhost:8080. This runs Postgres, MinIO (S3-compatible file
storage, console on http://localhost:9001, login `mosh` / `moshmoshmosh`) and
the Mosh container.

### Without Docker (for development)

```sh
# Postgres 16 running locally, then:
cp .env.example .env            # edit DATABASE_URL
cargo run -p mosh-server        # API on :8080 (runs migrations on start)
cd web && npm install && npm run dev   # UI on :5173, proxies /api and /gateway to :8080
```

## Railway (API, gateway, web, Postgres, files)

1. **New project → Deploy from GitHub repo** and pick this repository. Railway
   finds `railway.json` and builds the root `Dockerfile` (it builds the web
   client and the Rust server into one image).
2. **Add Postgres:** New → Database → PostgreSQL. On the Mosh service, add the
   variable `DATABASE_URL` = `${{Postgres.DATABASE_URL}}`.
3. **Add a bucket:** New → Bucket. Then on the Mosh service set:
   ```
   STORAGE=s3
   S3_BUCKET=${{Bucket.BUCKET}}
   S3_ENDPOINT=${{Bucket.ENDPOINT}}
   S3_REGION=${{Bucket.REGION}}
   S3_ACCESS_KEY_ID=${{Bucket.ACCESS_KEY_ID}}
   S3_SECRET_ACCESS_KEY=${{Bucket.SECRET_ACCESS_KEY}}
   ```
   (Replace `Bucket` with your bucket service's name.) If uploads fail with an
   addressing error, also set `S3_VIRTUAL_HOSTED=1`.
4. **Domain:** Settings → Networking → Generate Domain (or add your own). The
   app, API and gateway are all served from it, so no CORS setup is needed for
   the browser.
5. Optional variables:
   - `MAX_UPLOAD_MB` (default 25)
   - `CORS_ORIGINS` — set to your domain plus `tauri://localhost,http://tauri.localhost`
     once the desktop app exists (empty allows any origin).
   - `RUST_LOG=info`

Health check: `GET /api/health`. Migrations run automatically on boot.

## Media server and TURN (Phase 2)

The SFU and coturn deploy to Fly.io (UDP supported) or a VPS. Their configs
(`deploy/fly.sfu.toml`, `deploy/coturn/turnserver.conf`) and step-by-step setup
arrive with Phase 2 and will be added to this file.
