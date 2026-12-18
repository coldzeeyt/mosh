// Two headless browsers: sign up, create a server, invite, chat, react, DM.
// Usage: MOSH_URL=http://localhost:8080 node e2e/chat-flow.cjs
const { chromium } = require('playwright');
const BASE = process.env.MOSH_URL ?? 'http://localhost:8080';
const SHOTS = (process.env.SHOTS_DIR ?? require('os').tmpdir()) + '/';
const sfx = Date.now() % 100000;
const errors0 = [];
(async () => {
  const browser = await chromium.launch();
  global.errors = errors0;
  const errors = errors0;
  const watch = (p, who) => {
    p.on('console', m => { if (m.type() === 'error') errors.push(`${who}: ${m.text()}`); });
    p.on('pageerror', e => errors.push(`${who} pageerror: ${e.message}`));
  };
  const A = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage(); watch(A, 'A');
  const B = await (await browser.newContext({ viewport: { width: 375, height: 740 }, isMobile: true, hasTouch: true })).newPage(); watch(B, 'B');

  const register = async (p, u, dn) => {
    await p.goto(BASE + '/login');
    await p.getByRole('button', { name: 'Create an account' }).click();
    await p.fill('#un', u); await p.fill('#dn', dn); await p.fill('#pw', 'password123');
    await p.getByRole('button', { name: 'Create account' }).click();
    await p.waitForURL(/channels\/@me/);
  };
  await A.goto(BASE + '/login');
  await A.waitForSelector('#un');
  await A.screenshot({ path: SHOTS + 'login-desktop.png' });
  await register(A, 'alice' + sfx, 'Alice');
  await A.waitForSelector('text=Direct messages');
  await A.screenshot({ path: SHOTS + 'home-desktop.png' });

  await A.getByRole('button', { name: 'Add a server' }).click();
  await A.fill('#sname', 'Test Lounge');
  await A.getByRole('button', { name: 'Create server' }).click();
  await A.waitForSelector('text=Welcome to #general');
  await A.locator('.side .head').click();
  await A.getByRole('menuitem', { name: 'Invite people' }).click();
  await A.waitForFunction(() => document.querySelector('#ilink')?.value?.includes('/invite/'));
  const link = await A.inputValue('#ilink');
  await A.screenshot({ path: SHOTS + 'invite-desktop.png' });
  await A.keyboard.press('Escape');

  await B.goto(BASE + '/login');
  await B.waitForSelector('#un');
  await B.screenshot({ path: SHOTS + 'login-phone.png' });
  await register(B, 'bob' + sfx, 'Bob');
  await B.goto(link);
  await B.getByRole('button', { name: 'Join server' }).click();
  await B.waitForSelector('text=Welcome to #general');
  await B.screenshot({ path: SHOTS + 'chat-phone-empty.png' });

  // Bob mentions Alice via autocomplete.
  const box = B.getByRole('textbox', { name: 'Message #general' });
  await box.click();
  await box.pressSequentially('hey @ali');
  await B.waitForSelector('[role=listbox]');
  await B.keyboard.press('Enter');
  await box.pressSequentially('look: **bold** _it_ ||secret|| `code`');
  await B.keyboard.press('Enter');
  await A.waitForSelector('.msg.mention');
  await A.keyboard.press('Escape');

  // Alice: code block + reply + reaction.
  const abox = A.getByRole('textbox', { name: 'Message #general' });
  await abox.click();
  await abox.fill('```rust\nfn main() {\n    println!("hi");\n}\n```');
  await A.keyboard.press('Enter');
  await B.waitForSelector('pre.codeblock');
  const bobMsg = A.locator('.msg', { hasText: 'look:' });
  await bobMsg.hover();
  await bobMsg.getByRole('button', { name: 'Reply' }).click();
  await abox.fill('replying to you');
  await A.keyboard.press('Enter');
  await bobMsg.hover();
  await bobMsg.getByRole('button', { name: 'Add reaction' }).first().click();
  await A.fill('input[placeholder="Find an emoji"]', 'thumbs');
  await A.keyboard.press('Enter');
  await B.waitForSelector(".react:has-text(\"👍\")", {timeout: 5000});
  await A.waitForTimeout(300);
  await A.mouse.move(5, 400);
  await A.screenshot({ path: SHOTS + 'chat-desktop.png' });
  await B.screenshot({ path: SHOTS + 'chat-phone.png' });

  // Typing indicator
  await abox.pressSequentially('typing...');
  await B.waitForSelector('text=Alice is typing…');
  await abox.fill('');

  // Phone drawers
  await B.getByRole('button', { name: 'Open channels' }).click();
  await B.waitForTimeout(300);
  await B.screenshot({ path: SHOTS + 'drawer-left-phone.png' });
  await B.getByRole('button', { name: 'Close panel' }).click({ position: { x: 360, y: 400 } });
  await B.getByRole('button', { name: 'Members' }).click();
  await B.waitForTimeout(300);
  await B.screenshot({ path: SHOTS + 'drawer-right-phone.png' });
  await B.getByRole('button', { name: 'Close panel' }).click({ position: { x: 20, y: 400 } });

  // Themes + settings
  for (const t of ['cream', 'dark']) {
    await A.evaluate(t => { localStorage.setItem('mosh.theme', t); document.documentElement.dataset.theme = t; }, t);
    await A.screenshot({ path: SHOTS + `chat-desktop-${t}.png` });
    await B.evaluate(t => { localStorage.setItem('mosh.theme', t); document.documentElement.dataset.theme = t; }, t);
    await B.screenshot({ path: SHOTS + `chat-phone-${t}.png` });
  }
  await A.evaluate(() => { document.documentElement.dataset.theme = 'white'; });
  await A.locator('.side .head').click();
  await A.getByRole('menuitem', { name: 'Server settings' }).click();
  await A.getByRole('button', { name: 'Roles' }).click();
  await A.getByRole('button', { name: 'New role' }).click();
  await A.waitForTimeout(400);
  await A.screenshot({ path: SHOTS + 'server-settings-roles.png' });
  await A.getByRole('button', { name: 'Close settings' }).click();

  // DM from Bob to Alice via profile.
  await B.evaluate(() => { document.documentElement.dataset.theme = 'white'; });
  await B.getByRole('button', { name: 'Members' }).click();
  await B.locator('.members .m', { hasText: 'Alice' }).click();
  await B.getByRole('button', { name: 'Message', exact: true }).click();
  await B.waitForURL(/@me\//);
  const dmBox = B.getByRole('textbox', { name: 'Message Alice' });
  await dmBox.fill('private hello');
  await B.keyboard.press('Enter');
  await A.waitForFunction(() => document.querySelector('[aria-label="Direct messages"]')?.parentElement?.querySelector('.badge')?.textContent === '1');
  await A.screenshot({ path: SHOTS + 'dm-badge-desktop.png' });
  await B.screenshot({ path: SHOTS + 'dm-phone.png' });
  await B.setViewportSize({ width: 375, height: 667 });
  await B.goto(BASE + '/channels/@me');
  await B.waitForSelector('h2:has-text("Direct messages")');
  await B.screenshot({ path: SHOTS + 'home-phone.png' });

  // Overflow check at 375px: nothing wider than viewport.
  const overflow = await B.evaluate(() => [...document.querySelectorAll('body *')].filter(e => { const r = e.getBoundingClientRect(); return r.width > 0 && r.right > innerWidth + 1 && getComputedStyle(e).visibility !== 'hidden' && !e.closest('.left, .right'); }).map(e => e.className).slice(0, 10));
  console.log('overflow at 375:', JSON.stringify(overflow));
  console.log("errors:", JSON.stringify(errors, null, 1));
  if (errors.length || overflow.length) process.exitCode = 1;
  await browser.close();
})().catch(e => { console.error(e.message.split("\n").slice(0,3).join(" | "), (e.stack||"").split("\n").find(l=>l.includes("flow.js"))); console.error(JSON.stringify(errors0, null, 1)); process.exit(1); });
