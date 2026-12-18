# Deploying Mosh

Mosh has two halves with different network needs:

| Part | Needs | Where |
|---|---|---|
| API + gateway + web client (one container), Postgres, file storage | HTTP/WebSocket (TCP) | Railway |
| SFU media server + TURN (coturn) | UDP ports | A small VPS, or Fly.io |

Railway only exposes HTTP and TCP, not UDP. WebRTC audio and video travel over
UDP, so the media pieces live elsewhere. Text chat (Phase 1) runs entirely on
Railway.

## Local: one command

```sh
docker compose up --build
```

Open http://localhost:8080. This runs Postgres, MinIO (S3-compatible file
storage, console on http://localhost:9001, login `mosh` / `moshmoshmosh`), the
Mosh container, the media server and coturn. Voice works from the same computer
straight away; for other devices on your network see the note at the top of
`docker-compose.yml`.

### Without Docker (for development)

```sh
# Postgres 16 running locally, then:
cp .env.example .env            # edit DATABASE_URL
cargo run -p mosh-server        # API on :8080 (runs migrations on start)
cd web && npm install && npm run dev   # UI on :5173, proxies /api and /gateway to :8080
```

## Railway (API, gateway, web, Postgres, files)

1. **New project → Deploy from GitHub repo** and pick this repository. Railway
   builds the root `Dockerfile` (the web client and the Rust server in one
   image). Under Settings set the healthcheck path to `/api/health`.
   (`deploy/railway.json` holds the same settings, if you prefer config as code.)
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

### Voice on Railway too (no other host needed)

Railway has no UDP, but it can expose one raw TCP port, and WebRTC can carry
media over TCP. The media server speaks that (ICE-TCP), so it can run as a
second Railway service. It works through strict firewalls too; the trade-off
is that on a lossy connection TCP adds a little delay compared with UDP. For
the lowest latency use the VPS setup below instead (or as well).

1. In the project: **New → GitHub Repo**, same repository and branch, and name
   the service `sfu`.
2. On `sfu` → **Settings**: Dockerfile path `sfu/Dockerfile`, healthcheck path
   `/health`, watch paths `sfu/**`, `Cargo.lock`, `Cargo.toml`.
3. On `sfu` → **Variables**:
   ```
   SFU_SECRET=<long random string>
   PORT=8081
   SFU_TCP_PORT=50001
   SFU_UDP_PORT=0
   ```
4. On `sfu` → **Settings → Networking**:
   - **Generate Domain** on port 8081 (signaling).
   - **TCP Proxy** on port 50001 (media). Railway fills in the public address
     for the server by itself.
5. On the **mosh** service → **Variables**:
   ```
   SFU_URL=wss://<the sfu domain from step 4>/ws
   SFU_SECRET=${{sfu.SFU_SECRET}}
   ```


## Voice: media server (SFU) and TURN

Railway can't carry WebRTC media (no UDP), so voice needs a second, small
machine with a public IP. The API on Railway hands browsers a short-lived
token for that machine; the media goes straight between the browser and it.

You need two long random secrets. Make them once and keep them:

```sh
openssl rand -hex 32   # SFU_SECRET
openssl rand -hex 32   # TURN_SECRET
```

### Option A (recommended): one VPS running the SFU, coturn and HTTPS

Any VPS with a public IPv4 on its network interface works: Hetzner CX22
(about €4/month) or a DigitalOcean $6 droplet. Ubuntu 24.04.

1. **Create the server** and note its IPv4, e.g. `203.0.113.10`.
2. **DNS:** add an `A` record such as `sfu.yourdomain.com → 203.0.113.10`.
   (No domain? A free name from duckdns.org works.)
3. **Firewall:** allow inbound
   - TCP 80, 443 (HTTPS for signaling; Caddy fetches the certificate)
   - UDP and TCP 50000 (media; TCP is the fallback for networks that block UDP)
   - UDP and TCP 3478 (TURN)
   - UDP 49160–49200 (TURN relay)

   On Hetzner/DO with no cloud firewall these are already open; with `ufw`:
   ```sh
   ufw allow 80,443/tcp && ufw allow 50000 && ufw allow 3478 && ufw allow 49160:49200/udp
   ```
4. **Install Docker and start it** (as root on the server):
   ```sh
   curl -fsSL https://get.docker.com | sh
   git clone -b claude/wonderful-knuth-n73fow https://github.com/coldzeeyt/mosh
   cd mosh
   cp deploy/vps/.env.example deploy/vps/.env
   nano deploy/vps/.env          # PUBLIC_IP, SFU_DOMAIN, SFU_SECRET, TURN_SECRET
   docker compose -f deploy/vps/docker-compose.yml --env-file deploy/vps/.env up -d --build
   ```
   The first build takes a few minutes. `curl https://sfu.yourdomain.com/health`
   should print `ok`.
5. **Point the API at it.** On Railway, open the **mosh** service → **Variables**
   and add:
   ```
   SFU_URL=wss://sfu.yourdomain.com/ws
   SFU_SECRET=<same as on the VPS>
   TURN_URLS=turn:203.0.113.10:3478?transport=udp,turn:203.0.113.10:3478?transport=tcp
   TURN_SECRET=<same as on the VPS>
   ```
   Railway redeploys; voice channels can now be joined.

To update later: `git pull` and run the same `docker compose ... up -d --build`.

### Option B: the SFU on Fly.io

Fly supports UDP, so the SFU alone runs there. (coturn needs a range of relay
ports, which is easier on a VPS. Without TURN most people still connect fine;
add Option A's coturn later if someone behind a strict firewall can't.)

```sh
fly auth login
fly launch --no-deploy --copy-config -c deploy/fly.sfu.toml --name <your-sfu-app>
fly ips allocate-v4 -c deploy/fly.sfu.toml        # dedicated IPv4, required for UDP
fly secrets set -c deploy/fly.sfu.toml SFU_SECRET=<secret> SFU_PUBLIC_IP=<that IPv4>
fly deploy -c deploy/fly.sfu.toml
```

Then on Railway set `SFU_URL=wss://<your-sfu-app>.fly.dev/ws` and `SFU_SECRET`.
Leave `TURN_URLS` empty unless you run coturn somewhere.

### Checking it

- In the app, join a voice channel. The panel above your name shows
  **Connecting**, then **RTC connected** and a ping in ms.
- Stuck on Connecting: the UDP port (50000) is blocked, or `SFU_PUBLIC_IP` /
  `PUBLIC_IP` isn't the machine's real public address.
- "Voice isn't set up on this Mosh server yet": `SFU_URL` or `SFU_SECRET` is missing
  on Railway.

### Settings reference

| Where | Variable | Meaning |
|---|---|---|
| API | `SFU_URL` | `wss://…/ws` address browsers use for the SFU |
| API | `SFU_ADMIN_URL` | Optional; where the API reaches the SFU (defaults from `SFU_URL`) |
| API, SFU | `SFU_SECRET` | Shared secret for join tokens and admin calls |
| API | `STUN_URLS`, `TURN_URLS` | Comma-separated ICE server URLs given to browsers |
| API, coturn | `TURN_SECRET` | coturn `static-auth-secret`; API mints 10-minute credentials |
| SFU | `SFU_PUBLIC_IP` | Address browsers send media to (auto-detected if unset) |
| SFU | `SFU_UDP_PORT` | Media port, default 50000 |
| SFU | `SFU_UDP_BIND` | Bind address; `fly-global-services` on Fly |
| SFU | `PORT` | Signaling HTTP port, default 8081 |
