// Two headless browsers in a voice channel: camera video and a screen share
// travel through the SFU, simulcast layers switch on request, LIVE badges show,
// two people can stream at once, and turning things off removes them. Then
// camera video in a DM call.
//
// Needs the API (with SFU_URL/SFU_SECRET) and the SFU running.
// Usage: MOSH_URL=http://localhost:8080 [SHOTS_DIR=/tmp/shots] node e2e/video-call.cjs
const { chromium } = require('playwright');
const BASE = process.env.MOSH_URL ?? 'http://localhost:8080';
const SHOTS = (process.env.SHOTS_DIR ?? require('os').tmpdir()) + '/';
const sfx = Date.now() % 100000;

async function api(method, path, token, body) {
  const r = await fetch(BASE + '/api' + path, {
    method,
    headers: { 'content-type': 'application/json', ...(token ? { authorization: 'Bearer ' + token } : {}), 'x-forwarded-for': `10.8.${sfx % 250}.${Math.floor(Math.random() * 250)}` },
    body: body ? JSON.stringify(body) : undefined,
  });
  const v = await r.json().catch(() => null);
  if (!r.ok) throw new Error(`${method} ${path}: ${r.status} ${JSON.stringify(v)}`);
  return v;
}

const capturePcs = () => {
  const Orig = window.RTCPeerConnection;
  window.__pcs = [];
  window.RTCPeerConnection = function (...a) {
    const pc = new Orig(...a);
    window.__pcs.push(pc);
    return pc;
  };
  window.RTCPeerConnection.prototype = Orig.prototype;
};

/** Inbound video on the newest live connection, by the user/source the SFU says it is. */
const inboundVideo = (p, userId, source) =>
  p.evaluate(async ([userId, source]) => {
    const pc = [...window.__pcs].reverse().find((x) => x.connectionState === 'connected');
    if (!pc) return null;
    const r = Object.values(__mosh.voice.remotes).find((r) => r.kind === 'video' && r.userId === userId && r.source === source);
    if (!r) return null;
    const stats = [...(await pc.getStats(r.track)).values()];
    const s = stats.find((x) => x.type === 'inbound-rtp');
    if (!s) return null;
    const codec = stats.find((x) => x.id === s.codecId)?.mimeType;
    return { frames: s.framesDecoded ?? 0, width: s.frameWidth ?? 0, height: s.frameHeight ?? 0, codec };
  }, [userId, source]);

/** Simulcast layers the sender is actually encoding, by rid. */
const outboundLayers = (p, source) =>
  p.evaluate(async (source) => {
    const pc = [...window.__pcs].reverse().find((x) => x.connectionState === 'connected');
    const sender = pc.getTransceivers().find((t) => t.mid === Object.entries(__mosh.voice['sources']()).find(([, v]) => v === source)?.[0])?.sender;
    if (!sender?.track) return null;
    const out = {};
    for (const s of (await pc.getStats(sender.track)).values()) if (s.type === 'outbound-rtp' && s.rid) out[s.rid] = { w: s.frameWidth ?? 0, frames: s.framesEncoded ?? 0 };
    return out;
  }, source);

async function waitFor(fn, what, ms = 25000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    last = await fn();
    if (last) return last;
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error('timed out waiting for ' + what + (last !== undefined ? ` (last: ${JSON.stringify(last)})` : ''));
}

(async () => {
  const errors = [];
  const browser = await chromium.launch({
    channel: 'chromium',
    args: [
      '--use-fake-device-for-media-stream',
      '--use-fake-ui-for-media-stream',
      '--auto-select-desktop-capture-source=Entire screen',
      '--autoplay-policy=no-user-gesture-required',
      '--no-proxy-server',
    ],
  });
  const step = (s) => console.log('·', s);

  const a = await api('POST', '/auth/register', null, { username: 'xa' + sfx, password: 'password123', display_name: 'Alice' });
  const b = await api('POST', '/auth/register', null, { username: 'xb' + sfx, password: 'password123', display_name: 'Bob' });
  const server = await api('POST', '/servers', a.token, { name: 'Video Test' });
  const vc = await api('POST', `/servers/${server.id}/channels`, a.token, { name: 'Studio', kind: 1 });
  const text = server.channels.find((c) => c.kind === 0);
  const inv = await api('POST', `/servers/${server.id}/invites`, a.token, {});
  await api('POST', `/invites/${inv.code}`, b.token, {});

  const page = async (who, token, viewport) => {
    const ctx = await browser.newContext({ viewport, permissions: ['microphone', 'camera'] });
    await ctx.addInitScript(([t]) => localStorage.setItem('mosh.token', t), [token]);
    await ctx.addInitScript(capturePcs);
    const p = await ctx.newPage();
    p.on('console', (m) => { if (m.type() === 'error') errors.push(`${who}: ${m.text()}`); });
    p.on('pageerror', (e) => errors.push(`${who} pageerror: ${e.message}`));
    return p;
  };
  const A = await page('A', a.token, { width: 1280, height: 800 });
  const B = await page('B', b.token, { width: 1280, height: 800 });

  step('both join the voice channel');
  await A.goto(`${BASE}/channels/${server.id}/${vc.id}`);
  await B.goto(`${BASE}/channels/${server.id}/${vc.id}`);
  for (const p of [A, B]) await p.getByRole('button', { name: 'Join voice' }).click();
  for (const p of [A, B]) await p.waitForSelector('text=RTC connected', { timeout: 20000 });

  step("A turns on the camera; B sees A's video");
  await A.getByRole('button', { name: 'Turn on camera' }).click();
  await A.waitForSelector(`.tile[data-user="${a.user.id}"][data-source="camera"] video`);
  const cam = await waitFor(async () => {
    const s = await inboundVideo(B, a.user.id, 'camera');
    return s && s.frames > 20 && s.width > 0 ? s : false;
  }, "A's camera on B");
  const drawn = await B.locator(`.tile[data-user="${a.user.id}"][data-source="camera"] video`).evaluate((v) => v.videoWidth);
  console.log('  B decodes', cam, 'drawn at', drawn, 'px wide');
  if (!drawn) throw new Error('camera video not drawn on B');

  step('A sends three simulcast layers');
  const layers = await waitFor(async () => {
    const l = await outboundLayers(A, 'camera');
    return l && ['l', 'm', 'h'].every((r) => l[r]?.frames > 0) ? l : false;
  }, 'three camera layers', 30000);
  console.log('  layers', JSON.stringify(layers));

  step('B switches layers: smallest, then largest');
  await B.evaluate((id) => __mosh.voice.requestLayer(id, 'camera', 'l'), a.user.id);
  const low = await waitFor(async () => {
    const s = await inboundVideo(B, a.user.id, 'camera');
    return s && s.width > 0 && s.width <= layers.l.w ? s : false;
  }, 'low layer on B');
  await B.evaluate((id) => __mosh.voice.requestLayer(id, 'camera', 'h'), a.user.id);
  const high = await waitFor(async () => {
    const s = await inboundVideo(B, a.user.id, 'camera');
    return s && s.width >= layers.h.w ? s : false;
  }, 'high layer on B', 30000);
  console.log(`  low ${low.width}x${low.height}, high ${high.width}x${high.height}`);
  if (!(low.width < high.width)) throw new Error('layer switch did not change resolution');

  step('click a tile to focus it');
  await B.locator(`.tile[data-user="${a.user.id}"][data-source="camera"]`).click();
  await B.waitForSelector(`.tile.focused[data-user="${a.user.id}"]`);
  await B.locator(`.tile[data-user="${b.user.id}"].small`).waitFor();
  await B.screenshot({ path: SHOTS + 'video-focus.png' });
  await B.locator(`.tile.focused[data-user="${a.user.id}"]`).click();
  await B.waitForSelector('.tile.focused', { state: 'detached' });

  step('A goes live (1080p 30 fps); B sees the stream and LIVE badges');
  await A.getByRole('button', { name: 'Share your screen' }).click();
  await A.screenshot({ path: SHOTS + 'golive-menu.png' });
  await A.getByRole('menuitem', { name: '1080p 30 fps' }).click();
  const scr = await waitFor(async () => {
    const s = await inboundVideo(B, a.user.id, 'screen');
    return s && s.frames > 10 && s.width > 0 ? s : false;
  }, "A's screen on B");
  console.log('  B decodes the screen', scr);
  if (!/vp9|av1/i.test(scr.codec ?? '')) throw new Error('screen share should use VP9 or AV1, got ' + scr.codec);
  await B.waitForSelector(`.tile[data-user="${a.user.id}"][data-source="screen"] video`);
  await B.locator('.vu .live-badge').first().waitFor();
  await B.screenshot({ path: SHOTS + 'video-desktop.png' });
  // Move around inside the app (a page load would leave the call).
  await B.getByRole('button', { name: text.name, exact: true }).click();
  await B.locator('.members .live-badge').first().waitFor();
  console.log('  LIVE shows in the channel list and the member list');
  await B.getByRole('button', { name: 'Studio', exact: true }).click();
  await B.waitForSelector(`.tile[data-user="${a.user.id}"][data-source="screen"] video`);
  const toolsShown = await B.locator(`.tile[data-source="screen"] .tool`).count();
  if (toolsShown < 1) throw new Error('pop out / full screen buttons missing');

  step('B goes live too: two streams at once');
  await B.getByRole('button', { name: 'Share your screen' }).click();
  await B.getByRole('menuitem', { name: '720p 30 fps' }).click();
  const scrB = await waitFor(async () => {
    const s = await inboundVideo(A, b.user.id, 'screen');
    return s && s.frames > 10 ? s : false;
  }, "B's screen on A");
  const stillA = await waitFor(async () => {
    const s = await inboundVideo(B, a.user.id, 'screen');
    return s && s.frames > scr.frames ? s : false;
  }, "A's screen still on B");
  if ((await A.locator('.tile[data-source="screen"] video').count()) !== 2) throw new Error('A should show both screens');
  console.log('  A decodes B\'s screen', scrB.codec, '- B still decodes A\'s', stillA.codec);
  await B.getByRole('button', { name: 'Stop streaming' }).click();
  await A.waitForSelector(`.tile[data-user="${b.user.id}"][data-source="screen"]`, { state: 'detached', timeout: 10000 });

  step('A stops streaming and turns the camera off');
  await A.getByRole('button', { name: 'Stop streaming' }).click();
  await B.waitForSelector(`.tile[data-source="screen"]`, { state: 'detached', timeout: 10000 });
  await A.getByRole('button', { name: 'Turn off camera' }).click();
  await B.waitForSelector(`.tile[data-user="${a.user.id}"][data-source="camera"] video`, { state: 'detached', timeout: 10000 });

  step('phone width: video grid fits');
  await A.getByRole('button', { name: 'Turn on camera' }).click();
  await B.setViewportSize({ width: 375, height: 740 });
  await B.waitForSelector(`.tile[data-user="${a.user.id}"][data-source="camera"] video`);
  await waitFor(() => B.locator(`.tile[data-user="${a.user.id}"][data-source="camera"] video`).evaluate((v) => v.videoWidth > 0 && v.currentTime > 0), 'first frame at 375px');
  const overflow = await B.evaluate(() => [...document.querySelectorAll('.tile, .controls, .cc')].filter((e) => { const r = e.getBoundingClientRect(); return r.right > innerWidth + 1 || r.left < -1; }).length);
  await B.screenshot({ path: SHOTS + 'video-phone.png' });
  if (overflow) throw new Error(`${overflow} elements overflow at 375px`);
  await B.setViewportSize({ width: 1280, height: 800 });

  step('leave; DM call with camera');
  for (const p of [A, B]) await p.getByRole('button', { name: 'Disconnect' }).first().click();
  const dm = await api('POST', '/dms', a.token, { recipient_ids: [b.user.id] });
  await A.goto(`${BASE}/channels/@me/${dm.id}`);
  await B.goto(`${BASE}/channels/@me/${dm.id}`);
  await A.getByRole('button', { name: 'Start call' }).click();
  await B.getByRole('button', { name: 'Accept' }).click();
  for (const p of [A, B]) await p.waitForSelector('text=RTC connected', { timeout: 20000 });
  await B.getByRole('button', { name: 'Turn on camera' }).click();
  const dmCam = await waitFor(async () => {
    const s = await inboundVideo(A, b.user.id, 'camera');
    return s && s.frames > 10 ? s : false;
  }, "B's camera in the DM call");
  await A.waitForSelector(`.callbar .tile[data-user="${b.user.id}"] video`);
  console.log('  A decodes', dmCam);
  await A.screenshot({ path: SHOTS + 'video-dm.png' });
  for (const p of [A, B]) await p.getByRole('button', { name: 'Hang up' }).first().click();

  console.log('errors:', errors);
  await browser.close();
  if (errors.length) process.exit(1);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
