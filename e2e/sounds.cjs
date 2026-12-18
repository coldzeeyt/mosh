// UI sounds in two real browsers: every file loads and decodes, and each event
// plays the right sound through Web Audio (messages, mentions, joins and
// leaves, mute/deafen, Go Live, push to talk, ringing in and out, call ended),
// while switched-off sounds and Do Not Disturb stay quiet.
//
// Which sound played is read from the page itself: the test tags each decoded
// buffer with the file it came from and records every buffer source started.
//
// Needs the API (with SFU_URL/SFU_SECRET) and the SFU running.
// Usage: MOSH_URL=http://localhost:8080 [SHOTS_DIR=/tmp/shots] node e2e/sounds.cjs
const { chromium } = require('playwright');
const BASE = process.env.MOSH_URL ?? 'http://localhost:8080';
const SHOTS = (process.env.SHOTS_DIR ?? require('os').tmpdir()) + '/';
const sfx = Date.now() % 100000;
const ALL = ['message', 'mention', 'join', 'leave', 'user_join', 'user_leave', 'mute', 'unmute', 'deafen', 'undeafen', 'ring_in', 'ring_out', 'call_end', 'stream_start', 'stream_end', 'ptt_on', 'ptt_off', 'disconnected'];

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

// Runs in the page before the app: name each decoded sound buffer, log each start/stop.
const tapSounds = () => {
  window.__sounds = [];
  window.__decoded = [];
  const urlOf = new WeakMap();
  const nameOf = new WeakMap();
  const f = window.fetch;
  window.fetch = async (...a) => {
    const r = await f(...a);
    const url = String(a[0]?.url ?? a[0]);
    if (url.includes('/sounds/')) {
      const ab = r.arrayBuffer.bind(r);
      r.arrayBuffer = async () => {
        const b = await ab();
        urlOf.set(b, url);
        return b;
      };
    }
    return r;
  };
  const dec = BaseAudioContext.prototype.decodeAudioData;
  BaseAudioContext.prototype.decodeAudioData = async function (b, ...rest) {
    const u = urlOf.get(b);
    const buf = await dec.call(this, b, ...rest);
    if (u) {
      const n = u.split('/').pop().split('.')[0];
      nameOf.set(buf, n);
      window.__decoded.push({ n, ext: u.split('.').pop(), seconds: buf.duration });
    }
    return buf;
  };
  const start = AudioBufferSourceNode.prototype.start;
  AudioBufferSourceNode.prototype.start = function (...a) {
    const n = this.buffer && nameOf.get(this.buffer);
    if (n) window.__sounds.push({ n, loop: this.loop, ctx: this.context.state });
    return start.apply(this, a);
  };
  const stop = AudioBufferSourceNode.prototype.stop;
  AudioBufferSourceNode.prototype.stop = function (...a) {
    const n = this.buffer && nameOf.get(this.buffer);
    if (n) window.__sounds.push({ n, stop: true });
    return stop.apply(this, a);
  };
};

async function waitFor(fn, what, ms = 20000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    last = await fn();
    if (last) return last;
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error('timed out waiting for ' + what + (last !== undefined ? ` (last: ${JSON.stringify(last)})` : ''));
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  const errors = [];
  const browser = await chromium.launch({
    channel: 'chromium',
    // No autoplay override: sounds must work under the browser's normal rules.
    args: ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream', '--auto-select-desktop-capture-source=Entire screen', '--no-proxy-server'],
  });
  const step = (s) => console.log('·', s);

  const a = await api('POST', '/auth/register', null, { username: 'sa' + sfx, password: 'password123', display_name: 'Alice' });
  const b = await api('POST', '/auth/register', null, { username: 'sb' + sfx, password: 'password123', display_name: 'Bob' });
  const server = await api('POST', '/servers', a.token, { name: 'Sound Test' });
  const vc = await api('POST', `/servers/${server.id}/channels`, a.token, { name: 'Lounge', kind: 1 });
  const text = server.channels.find((c) => c.kind === 0);
  const other = await api('POST', `/servers/${server.id}/channels`, a.token, { name: 'other', kind: 0 });
  const inv = await api('POST', `/servers/${server.id}/invites`, a.token, {});
  await api('POST', `/invites/${inv.code}`, b.token, {});
  const dm = await api('POST', '/dms', b.token, { recipient_ids: [a.user.id] });

  const page = async (who, token) => {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, permissions: ['microphone', 'camera'] });
    await ctx.addInitScript(([t]) => localStorage.setItem('mosh.token', t), [token]);
    await ctx.addInitScript(tapSounds);
    const p = await ctx.newPage();
    p.on('console', (m) => { if (m.type() === 'error') errors.push(`${who}: ${m.text()}`); });
    p.on('pageerror', (e) => errors.push(`${who} pageerror: ${e.message}`));
    return p;
  };
  const A = await page('A', a.token);
  const B = await page('B', b.token);

  // Sounds since the last mark, per page.
  const marks = new Map();
  const mark = async (p) => marks.set(p, await p.evaluate(() => window.__sounds.length));
  const since = async (p) => p.evaluate((i) => window.__sounds.slice(i), marks.get(p) ?? 0);
  const expect = async (p, who, name, opts = {}) => {
    const got = await waitFor(async () => {
      const s = await since(p);
      return s.find((x) => x.n === name && !x.stop) ? s : false;
    }, `${who} to play "${name}"`, opts.ms ?? 10000).catch(async (e) => {
      throw new Error(e.message + ` — played: ${JSON.stringify((await since(p)).map((x) => x.n + (x.stop ? ':stop' : '')))}`);
    });
    const extra = got.filter((x) => !x.stop && x.n !== name && !(opts.allow ?? []).includes(x.n));
    if (extra.length) errors.push(`${who}: expected only "${name}", also got ${extra.map((x) => x.n).join(', ')}`);
    console.log(`  ${who} ♪ ${name}`);
    await mark(p);
  };
  const expectQuiet = async (p, who, what, ms = 1500) => {
    await sleep(ms);
    const s = (await since(p)).filter((x) => !x.stop);
    if (s.length) errors.push(`${who} should be quiet (${what}) but played ${s.map((x) => x.n).join(', ')}`);
    else console.log(`  ${who} quiet: ${what}`);
    await mark(p);
  };

  step('every sound file loads and decodes');
  await A.goto(`${BASE}/channels/${server.id}/${text.id}`);
  await B.goto(`${BASE}/channels/${server.id}/${text.id}`);
  for (const [p, who] of [[A, 'A'], [B, 'B']]) {
    const dec = await waitFor(async () => {
      const d = await p.evaluate(() => window.__decoded);
      return new Set(d.map((x) => x.n)).size === ALL.length ? d : false;
    }, `${who} to decode all sounds`);
    const bad = dec.filter((x) => !(x.seconds > 0.1 && x.seconds < 4));
    if (bad.length) errors.push(`${who}: odd durations ${JSON.stringify(bad)}`);
    console.log(`  ${who}: ${dec.length} decoded (${dec[0].ext})`);
  }
  // Browsers keep audio off until the page is used; a click turns it on.
  for (const p of [A, B]) await p.locator('main, body').first().click({ position: { x: 5, y: 5 } });
  await waitFor(() => A.evaluate(() => __mosh.voice && true), 'app');
  for (const p of [A, B]) await mark(p);

  step('messages: DM rings a message sound, a mention the mention sound, plain chat is quiet');
  await api('POST', `/channels/${dm.id}/messages`, b.token, { content: 'hey' });
  await expect(A, 'A', 'message');
  await api('POST', `/channels/${other.id}/messages`, b.token, { content: `look <@${a.user.id}>` });
  await expect(A, 'A', 'mention');
  await api('POST', `/channels/${other.id}/messages`, b.token, { content: 'just chatting' });
  await expectQuiet(A, 'A', 'plain server message');
  await api('POST', `/channels/${dm.id}/messages`, a.token, { content: 'my own message' });
  await expectQuiet(A, 'A', 'own message');

  step('joining voice; someone else joining');
  await A.goto(`${BASE}/channels/${server.id}/${vc.id}`);
  await A.getByRole('button', { name: 'Join voice' }).click();
  await mark(A);
  await expect(A, 'A', 'join', { ms: 20000 });
  await B.goto(`${BASE}/channels/${server.id}/${vc.id}`);
  await mark(B);
  await B.getByRole('button', { name: 'Join voice' }).click();
  await expect(B, 'B', 'join', { ms: 20000 });
  await expect(A, 'A', 'user_join');

  step('mute, unmute, deafen, undeafen');
  await A.getByRole('button', { name: 'Mute', exact: true }).first().click();
  await expect(A, 'A', 'mute');
  await A.getByRole('button', { name: 'Unmute' }).first().click();
  await expect(A, 'A', 'unmute');
  await A.getByRole('button', { name: 'Deafen', exact: true }).first().click();
  await expect(A, 'A', 'deafen');
  await A.getByRole('button', { name: 'Undeafen' }).first().click();
  await expect(A, 'A', 'undeafen');
  await expectQuiet(B, 'B', "A's mute and deafen are A's own business", 200);

  step('B goes live and stops: both hear it');
  await B.getByRole('button', { name: 'Share your screen' }).click();
  await B.getByRole('menuitem', { name: '720p 30 fps' }).click();
  await expect(B, 'B', 'stream_start');
  await expect(A, 'A', 'stream_start');
  await B.getByRole('button', { name: 'Stop streaming' }).click();
  await expect(B, 'B', 'stream_end');
  await expect(A, 'A', 'stream_end');

  step('a switched-off sound stays quiet, and the master volume is saved');
  await A.getByRole('button', { name: 'User settings' }).click();
  await A.getByRole('button', { name: 'Sounds', exact: true }).click();
  await A.getByRole('checkbox', { name: 'Mute', exact: true }).uncheck();
  await A.locator('#svol').fill('40');
  await A.screenshot({ path: SHOTS + 'sound-settings.png' });
  await A.setViewportSize({ width: 375, height: 760 });
  await A.screenshot({ path: SHOTS + 'sound-settings-phone.png' });
  const overflow = await A.evaluate(() => document.documentElement.scrollWidth > innerWidth);
  if (overflow) errors.push('sound settings scroll sideways at 375px');
  await A.setViewportSize({ width: 1280, height: 800 });
  // Preview plays even when switched off.
  await mark(A);
  await A.getByRole('button', { name: 'Play mute' }).click();
  await expect(A, 'A', 'mute');
  await A.keyboard.press('Escape');
  await A.getByRole('button', { name: 'Mute', exact: true }).first().click();
  await expectQuiet(A, 'A', 'mute sound switched off', 800);
  await A.getByRole('button', { name: 'Unmute' }).first().click();
  await expect(A, 'A', 'unmute');
  const saved = await A.evaluate(() => JSON.parse(localStorage.getItem('mosh.sounds')));
  if (saved.volume !== 40 || !saved.off.mute) errors.push('sound settings not saved: ' + JSON.stringify(saved));

  step('push to talk clicks');
  // Switch the mode through the settings page, like a person would.
  await A.getByRole('button', { name: 'User settings' }).click();
  await A.getByRole('button', { name: 'Voice & video' }).click();
  await A.getByRole('radio', { name: 'Push to talk' }).check();
  await A.keyboard.press('Escape');
  await mark(A);
  await A.keyboard.down('Backquote');
  await expect(A, 'A', 'ptt_on');
  await A.keyboard.up('Backquote');
  await expect(A, 'A', 'ptt_off');
  await A.getByRole('button', { name: 'User settings' }).click();
  await A.getByRole('button', { name: 'Voice & video' }).click();
  await A.getByRole('radio', { name: 'Voice activity' }).check();
  await A.keyboard.press('Escape');

  step('B leaves: A hears it; A leaves');
  await mark(A);
  await B.getByRole('button', { name: 'Disconnect' }).first().click();
  await expect(B, 'B', 'leave');
  await expect(A, 'A', 'user_leave');
  await A.getByRole('button', { name: 'Disconnect' }).first().click();
  await expect(A, 'A', 'leave');

  step('Do Not Disturb silences messages');
  await A.goto(`${BASE}/channels/${server.id}/${text.id}`);
  await A.locator('main, body').first().click({ position: { x: 5, y: 5 } });
  await A.getByRole('button', { name: 'Set status' }).click();
  await A.getByRole('menuitem', { name: /Do not disturb/i }).click();
  await mark(A);
  await api('POST', `/channels/${dm.id}/messages`, b.token, { content: 'are you there?' });
  await expectQuiet(A, 'A', 'DM during Do Not Disturb');
  await A.getByRole('button', { name: 'Set status' }).click();
  await A.getByRole('menuitem', { name: /Online/i }).click();

  step('DM call: outgoing ring, incoming ring, both stop on accept; call ended on hang up');
  await A.goto(`${BASE}/channels/@me/${dm.id}`);
  await B.goto(`${BASE}/channels/@me`);
  for (const p of [A, B]) await p.locator('main, body').first().click({ position: { x: 5, y: 5 } });
  for (const p of [A, B]) await mark(p);
  await A.getByRole('button', { name: 'Start call' }).click();
  await expect(B, 'B', 'ring_in');
  await expect(A, 'A', 'ring_out', { allow: ['join'] });
  const loops = await B.evaluate(() => window.__sounds.filter((x) => x.n === 'ring_in' && !x.stop).map((x) => x.loop));
  if (!loops.every(Boolean)) errors.push('incoming ring does not loop');
  await B.getByRole('button', { name: 'Accept' }).click();
  await waitFor(async () => (await since(B)).some((x) => x.n === 'ring_in' && x.stop), 'incoming ring to stop on B');
  await waitFor(async () => (await since(A)).some((x) => x.n === 'ring_out' && x.stop), 'outgoing ring to stop on A');
  console.log('  both rings stopped');
  // The caller's own join sound arrives once their media connects, which can be after B accepts.
  await waitFor(() => A.evaluate(() => window.__sounds.some((x) => x.n === 'join' && !x.stop) && __mosh.voice.status === 'connected'), 'A connected to the call');
  await mark(A);
  await A.getByRole('button', { name: 'Hang up' }).click();
  await expect(A, 'A', 'call_end');
  await B.getByRole('button', { name: 'Hang up' }).click();

  step('declined call: the caller stops ringing');
  await mark(A);
  await A.getByRole('button', { name: 'Start call' }).click();
  await B.waitForSelector('[role=alertdialog]', { timeout: 10000 });
  await B.getByRole('button', { name: 'Decline' }).click();
  await waitFor(async () => (await since(A)).some((x) => x.n === 'ring_out' && x.stop), 'ring out to stop after decline');
  console.log('  ring out stopped after decline');
  await A.getByRole('button', { name: 'Hang up' }).click();

  if (process.env.SFU_RESTART_CMD) {
    step('media server restarts: disconnected sound');
    await A.goto(`${BASE}/channels/${server.id}/${vc.id}`);
    await A.getByRole('button', { name: 'Join voice' }).click();
    await A.waitForSelector('text=RTC connected', { timeout: 20000 });
    await mark(A);
    const before = errors.length;
    require('child_process').execSync(process.env.SFU_RESTART_CMD, { stdio: 'inherit' });
    await expect(A, 'A', 'disconnected', { ms: 20000 });
    await A.waitForSelector('text=RTC connected', { timeout: 30000 });
    // The browser logs the refused reconnects while the server is down; that's the point of this step.
    errors.splice(before, errors.length - before, ...errors.slice(before).filter((e) => !e.includes('ERR_CONNECTION_REFUSED')));
    await A.getByRole('button', { name: 'Disconnect' }).first().click();
  }

  console.log('errors:', errors);
  await browser.close();
  process.exit(errors.length ? 1 : 0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
