// Two headless browsers join the same voice channel and check that each one
// receives the other's audio through the SFU. Then: mute, a dropped media
// server (automatic reconnect), and a ringing DM call.
//
// Needs the API (with SFU_URL/SFU_SECRET) and the SFU running.
// Usage: MOSH_URL=http://localhost:8080 [SFU_RESTART_CMD="..."] node e2e/voice-call.cjs
const { chromium } = require('playwright');
const { execSync } = require('child_process');
const BASE = process.env.MOSH_URL ?? 'http://localhost:8080';
const SHOTS = (process.env.SHOTS_DIR ?? require('os').tmpdir()) + '/';
const sfx = Date.now() % 100000;

async function api(method, path, token, body) {
  const r = await fetch(BASE + '/api' + path, {
    method,
    headers: { 'content-type': 'application/json', ...(token ? { authorization: 'Bearer ' + token } : {}), 'x-forwarded-for': `10.9.${sfx % 250}.${Math.floor(Math.random() * 250)}` },
    body: body ? JSON.stringify(body) : undefined,
  });
  const v = await r.json().catch(() => null);
  if (!r.ok) throw new Error(`${method} ${path}: ${r.status} ${JSON.stringify(v)}`);
  return v;
}

// Collect every RTCPeerConnection the page makes, so the test can read its stats.
// With FORCE_RELAY=1 every connection must go through the TURN server.
const capturePcs = (relay) => {
  const Orig = window.RTCPeerConnection;
  window.__pcs = [];
  window.RTCPeerConnection = function (cfg, ...a) {
    if (relay) cfg = { ...cfg, iceTransportPolicy: 'relay' };
    const pc = new Orig(cfg, ...a);
    window.__pcs.push(pc);
    return pc;
  };
  window.RTCPeerConnection.prototype = Orig.prototype;
};

// Audio received from the SFU on the newest live connection: packets, decoded
// samples, and how many of those the decoder had to invent (loss concealment).
// `heard` is true once the page's own level meter has picked up the other
// person's voice, which proves the decoded audio is not silence.
const inbound = (p) =>
  p.evaluate(async () => {
    const pc = [...window.__pcs].reverse().find((x) => x.connectionState !== 'closed');
    const r = { packets: 0, samples: 0, concealed: 0, tracks: 0, heard: window.__heard === true };
    if (!pc) return r;
    (await pc.getStats()).forEach((s) => {
      if (s.type === 'inbound-rtp' && s.kind === 'audio') {
        r.tracks++;
        r.packets += s.packetsReceived ?? 0;
        r.samples += s.totalSamplesReceived ?? 0;
        r.concealed += s.concealedSamples ?? 0;
      }
    });
    return r;
  });
const good = (s) => s.packets > 50 && s.samples > 48000 && s.concealed < s.samples * 0.1 && s.heard;
// Remember if anyone else was ever detected speaking (the fake mic beeps on and off).
const watchHeard = (p) =>
  p.evaluate(() => {
    window.__heard = false;
    clearInterval(window.__hw);
    window.__hw = setInterval(() => {
      if (Object.keys(__mosh.voice.speaking).length) window.__heard = true;
    }, 20);
  });

async function waitFor(fn, what, ms = 20000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    last = await fn();
    if (last) return last;
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error('timed out waiting for ' + what + (last !== undefined ? ` (last: ${JSON.stringify(last)})` : ''));
}

(async () => {
  const errors = [];
  // Full Chromium (not the stripped headless shell): it also offers ICE-TCP, like real browsers.
  const browser = await chromium.launch({
    channel: 'chromium',
    args: ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream', '--autoplay-policy=no-user-gesture-required', '--no-proxy-server'],
  });
  const step = (s) => console.log('·', s);

  const a = await api('POST', '/auth/register', null, { username: 'va' + sfx, password: 'password123', display_name: 'Alice' });
  const b = await api('POST', '/auth/register', null, { username: 'vb' + sfx, password: 'password123', display_name: 'Bob' });
  const server = await api('POST', '/servers', a.token, { name: 'Voice Test' });
  const vc = await api('POST', `/servers/${server.id}/channels`, a.token, { name: 'Lounge', kind: 1, bitrate: 64000 });
  const inv = await api('POST', `/servers/${server.id}/invites`, a.token, {});
  await api('POST', `/invites/${inv.code}`, b.token, {});

  const page = async (who, token, viewport) => {
    const ctx = await browser.newContext({ viewport, permissions: ['microphone'] });
    await ctx.addInitScript(([t]) => localStorage.setItem('mosh.token', t), [token]);
    await ctx.addInitScript(capturePcs, !!process.env.FORCE_RELAY);
    const p = await ctx.newPage();
    p.on('console', (m) => { if (m.type() === 'error') errors.push(`${who}: ${m.text()}`); });
    p.on('pageerror', (e) => errors.push(`${who} pageerror: ${e.message}`));
    return p;
  };
  const A = await page('A', a.token, { width: 1280, height: 800 });
  const B = await page('B', b.token, { width: 375, height: 740 });

  if (process.env.VOICE_DEBUG) for (const [n, P] of [['A', A], ['B', B]])
    P.on('console', (m) => m.text().includes('MOSHTRACE') && console.log(`  ${n}>`, m.text().slice(0, 400).replace(/\n/g, ' | ')));
  step('both open the voice channel and join');
  await A.goto(`${BASE}/channels/${server.id}/${vc.id}`);
  await B.goto(`${BASE}/channels/${server.id}/${vc.id}`);
  for (const p of [A, B]) {
    await p.getByRole('button', { name: 'Join voice' }).click();
  }
  if (process.env.VOICE_DEBUG) {
    for (let i = 0; i < 12; i++) {
      await A.waitForTimeout(1000);
      console.log(i, await B.evaluate(async () => window.__pcs.map((pc) => pc.connectionState + '/' + pc.iceConnectionState + '/' + pc.iceGatheringState).join(' ')));
    }
    for (const P of [A, B]) console.log(await P.evaluate(async () => {
      const pc = window.__pcs[window.__pcs.length - 1];
      const st = [];
      (await pc.getStats()).forEach((s) => { if (s.type.includes('candidate')) st.push(JSON.stringify([s.type, s.candidateType, s.protocol, s.address, s.port, s.tcpType, s.state])); });
      return [pc.connectionState, pc.iceConnectionState, ...(pc.remoteDescription?.sdp.split('\n').filter((l) => l.includes('candidate') || l.startsWith('a=ice')) ?? []), ...st].join('\n');
    }));
  }
  await A.waitForSelector('text=RTC connected', { timeout: 20000 });
  await B.locator('.side').evaluate(() => 0).catch(() => {});
  await waitFor(() => B.evaluate(() => window.__pcs.some((pc) => pc.connectionState === 'connected')), 'B connected');

  if (process.env.VOICE_DEBUG) {
    await A.waitForTimeout(5000);
    for (const [n, p] of [['A', A], ['B', B]])
      console.log(n, await p.evaluate(async () => {
        const pc = [...window.__pcs].reverse().find((x) => x.connectionState !== 'closed');
        const st = [];
        (await pc.getStats()).forEach((s) => { if (s.type === 'inbound-rtp' || s.type === 'outbound-rtp') st.push([s.type, s.kind, s.mid, s.packetsReceived ?? s.packetsSent, s.totalAudioEnergy, s.audioLevel, s.concealedSamples, s.totalSamplesReceived, s.codecId]); });
        return JSON.stringify({ state: pc.connectionState, sig: pc.signalingState, tx: pc.getTransceivers().map((t) => [t.mid, t.direction, t.currentDirection, t.receiver.track.readyState]), st, remotes: Object.keys(__mosh.voice.remotes), level: __mosh.mic.level, speaking: __mosh.mic.speaking, muted: __mosh.mic.muted, self: __mosh.voice.selfMute, rs: JSON.stringify(__mosh.voice.speaking) });
      }));
  }
  step('audio arrives on both sides');
  await watchHeard(A);
  await watchHeard(B);
  const ra = await waitFor(async () => { const s = await inbound(A); return good(s) ? s : false; }, 'A to receive audio');
  const rb = await waitFor(async () => { const s = await inbound(B); return good(s) ? s : false; }, 'B to receive audio');
  console.log('  A received', ra, '\n  B received', rb);

  step('speaking ring shows for the other person');
  await A.waitForSelector('.tile.speaking', { timeout: 10000 });
  await A.screenshot({ path: SHOTS + 'voice-desktop.png' });
  await B.screenshot({ path: SHOTS + 'voice-phone.png' });
  const ping = await A.locator('.vp .ping').textContent({ timeout: 10000 });
  console.log('  ping shown:', ping);
  const route = await A.evaluate(async () => {
    const pc = [...window.__pcs].reverse().find((x) => x.connectionState === 'connected');
    const st = [...(await pc.getStats()).values()];
    const pair = st.find((s) => s.type === 'candidate-pair' && s.nominated && s.state === 'succeeded');
    const c = st.find((s) => s.id === pair?.localCandidateId);
    return c && `${c.candidateType}/${c.protocol}`;
  });
  console.log('  route:', route);
  if (process.env.FORCE_RELAY && !route?.startsWith('relay')) throw new Error('expected a TURN relay route, got ' + route);

  step('mute: B stops hearing A');
  await A.getByRole('button', { name: 'Mute', exact: true }).first().click();
  // Only A's tile: B's own (fake) microphone keeps beeping on its side.
  const aSpeaking = () => B.evaluate((id) => !!document.querySelector(`.tile.speaking[data-user="${id}"]`), a.user.id);
  await waitFor(async () => !(await aSpeaking()), 'A speaking ring to clear on B', 8000);
  await A.getByRole('button', { name: 'Unmute' }).first().click();
  await waitFor(aSpeaking, 'A speaking ring back on B', 8000);

  if (process.env.SFU_RESTART_CMD) {
    step('media server restarts: both reconnect by themselves');
    const n = errors.length;
    execSync(process.env.SFU_RESTART_CMD, { stdio: 'inherit' });
    await A.waitForSelector('text=Reconnecting', { timeout: 10000 }).catch(() => {});
    await A.waitForSelector('text=RTC connected', { timeout: 30000 });
    await watchHeard(A);
    await watchHeard(B);
    await waitFor(async () => good(await inbound(A)) && good(await inbound(B)), 'audio after reconnect', 30000);
    // Failed attempts while the server was down are expected.
    errors.splice(n, errors.length - n, ...errors.slice(n).filter((e) => !/WebSocket connection to .* failed/.test(e)));
  }

  step('leave');
  await B.getByRole('button', { name: 'Disconnect' }).first().click();
  await waitFor(() => A.evaluate(() => document.querySelectorAll('.tile').length === 1), 'B to leave on A');
  await A.getByRole('button', { name: 'Disconnect' }).first().click();

  step('DM call rings, B accepts, audio flows');
  const dm = await api('POST', '/dms', a.token, { recipient_ids: [b.user.id] });
  await A.goto(`${BASE}/channels/@me/${dm.id}`);
  await B.goto(`${BASE}/channels/@me`);
  await A.getByRole('button', { name: 'Start call' }).click();
  await B.waitForSelector('[role=alertdialog]', { timeout: 10000 });
  await B.screenshot({ path: SHOTS + 'incoming-call-phone.png' });
  await A.waitForSelector('text=Ringing…');
  await B.getByRole('button', { name: 'Accept' }).click();
  await watchHeard(A);
  await watchHeard(B);
  await waitFor(async () => good(await inbound(A)), 'A to hear B in the DM call');
  await waitFor(async () => good(await inbound(B)), 'B to hear A in the DM call');
  await A.screenshot({ path: SHOTS + 'dm-call-desktop.png' });
  await B.screenshot({ path: SHOTS + 'dm-call-phone.png' });
  await A.getByRole('button', { name: 'Hang up' }).click();
  await B.getByRole('button', { name: 'Hang up' }).click();

  step('375px: nothing overflows');
  await B.goto(`${BASE}/channels/${server.id}/${vc.id}`);
  await B.waitForSelector('text=Join voice');
  const overflow = await B.evaluate(() => document.documentElement.scrollWidth > innerWidth);
  if (overflow) errors.push('375px page scrolls sideways');

  console.log('errors:', errors);
  await browser.close();
  process.exit(errors.length ? 1 : 0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
