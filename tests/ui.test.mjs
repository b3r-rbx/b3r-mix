// Clicks through the screen in a browser, with a stand-in for the Rust side.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join } from 'node:path';
import { after, afterEach, before, beforeEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

const here = fileURLToPath(new URL('.', import.meta.url));
const types = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.svg': 'image/svg+xml', '.woff2': 'font/woff2' };
const shots = process.env.SCREENSHOTS;

let server, browser, page, problems;

before(async () => {
  server = createServer(async (request, response) => {
    // Parsing the address also resolves any "..".
    const path = new URL(request.url, 'http://x').pathname;
    try {
      const body = await readFile(join(here, '../ui', path === '/' ? 'index.html' : path));
      response.writeHead(200, { 'content-type': types[extname(path)] ?? 'text/html' }).end(body);
    } catch {
      response.writeHead(404).end();
    }
  }).listen(0, '127.0.0.1');
  browser = await chromium.launch(process.env.BROWSER_PATH ? { executablePath: process.env.BROWSER_PATH } : { channel: 'msedge' });
});
after(async () => { await browser?.close(); server.close(); });

beforeEach(async () => {
  page = await browser.newPage({ viewport: { width: 1360, height: 990 } });
  problems = [];
  page.on('pageerror', (error) => problems.push(String(error)));
  page.on('console', (message) => { if (message.type() === 'error') problems.push(message.text()); });
  await page.addInitScript({ path: join(here, 'fake-app.js') });
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.getByRole('button', { name: 'Mic to Stream' }).waitFor();
});
afterEach(async () => {
  await page.close();
  assert.deepEqual(problems, []);
});

const button = (name) => page.getByRole('button', { name, exact: true });
const pressed = (name) => button(name).getAttribute('aria-pressed');
const settings = () => page.evaluate(() => window.fake.view.settings);
/** Changes something outside of the window, and tells the window. */
const change = (f, arg) => page.evaluate(([f, arg]) => { new Function('fake', 'arg', `(${f})(fake, arg)`)(window.fake, arg); window.fake.show(); }, [String(f), arg]);
const called = (name) => page.evaluate((name) => window.fake.calls.filter(([n]) => n === name).map(([, args]) => args), name);
const shoot = async (name) => { if (shots) await page.screenshot({ path: join(shots, `${name}.png`) }); };

async function connect() {
  await page.evaluate(() => {
    const device = (name, isDefault = false) => ({ id: name, name, isDefault });
    window.fake.devices = {
      recording: [device('Microphone (Voicemod Virtual Audio Device (WDM))', true), device('Microphone (USB mic)'), device('CABLE Output (VB-Audio Virtual Cable)')],
      playback: [device('Headphones (USB headset)', true), device('CABLE Input (VB-Audio Virtual Cable)'), device('Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)'), device('Line 1 (Virtual Audio Cable)')],
      apps: [{ exe: 'Discord.exe', playsOn: ['Headphones (USB headset)'], listensTo: [] }, { exe: 'Spotify.exe', playsOn: ['Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)'], listensTo: [] }],
    };
    const d = window.fake.view.settings.devices;
    const recording = (n) => { const { id, name } = window.fake.devices.recording[n]; return { kind: 'recording', id, name }; };
    d.inputs = [recording(0), recording(1), { kind: 'others' }, { kind: 'app', exe: 'Discord.exe' }, { kind: 'app', exe: 'Spotify.exe' }, { kind: 'browsers' }];
    d.outputs = window.fake.devices.playback.map(({ id, name }) => ({ id, name }));
    window.fake.show();
  });
}

test('blocks turn on and off, and volumes move', async () => {
  await connect();
  await shoot('mixer');
  assert.equal(await pressed('Mic to Stream'), 'true');
  await button('Mic to Stream').click();
  assert.equal(await pressed('Mic to Stream'), 'false');

  await page.getByRole('slider', { name: 'Music volume in Stream' }).fill('70');
  assert.equal((await settings()).live.mix[3][1].vol, 70);
  await button('Mute Music everywhere').click();
  assert.equal(await pressed('Unmute Music everywhere'), 'true');

  await button('Browser to Voice chat').click();
  assert.equal((await settings()).live.mix[4][2].on, true);
});

test('quick changes add up', async () => {
  // Faster than anyone's hands, so that no answer comes back in between.
  await page.evaluate(() => {
    const find = (name) => document.querySelector(`[aria-label="${name}"]`);
    const move = (name, value) => { find(name).value = value; find(name).dispatchEvent(new Event('input')); };
    find('Music to Voice chat').click();
    move('Music volume in Voice chat', 50);
    find('Lower music when I talk').click();
    move('Lower music to, percent of its normal volume', 60);
    for (let clicks = 0; clicks < 2; clicks++) find('Game to Stream').click();
  });
  await page.waitForFunction(() => window.fake.calls.length >= 7);
  const { live, duck } = await settings();
  assert.deepEqual(live.mix[3][2], { on: true, vol: 50 });
  assert.deepEqual(live.mix[1][1], { on: true, vol: 60 });
  assert.deepEqual(duck, { on: false, to: 60 });
});

test('everything fits on a 1080p screen', async () => {
  await connect();
  const { tall, wide } = await page.evaluate(() => ({ tall: document.documentElement.scrollHeight - innerHeight, wide: document.documentElement.scrollWidth - innerWidth }));
  assert.ok(tall <= 0 && wide <= 0, `${tall}px too tall, ${wide}px too wide`);
});

test('a volume can be dragged without jumping back', async () => {
  const slider = page.getByRole('slider', { name: 'Game volume in Your headphones' });
  const box = await slider.boundingBox();
  await page.mouse.move(box.x + box.width * 0.8, box.y + box.height / 2);
  await page.mouse.down();
  for (const at of [0.7, 0.5, 0.3]) await page.mouse.move(box.x + box.width * at, box.y + box.height / 2);
  await page.mouse.up();
  const { vol } = (await settings()).live.mix[1][0];
  assert.ok(vol > 25 && vol < 35, `ended at ${vol}`);
  assert.equal(await slider.inputValue(), String(vol));
});

test('presets switch, save and undo', async () => {
  assert.equal(await button('Save to Streaming').isVisible(), false);
  await button('Hear myself').click();
  await button('Undo changes').click();
  assert.equal(await pressed('Hear myself'), 'false');
  await button('Game to Stream').click();
  await button('Save to Streaming').click();
  await button('Gaming').click();
  await button('Streaming').click();
  assert.equal(await pressed('Game to Stream'), 'false');
});

test('right-click adjusts a cleaner, separately for each mic', async () => {
  await button('Gate').click({ button: 'right' });
  await page.getByRole('slider', { name: 'Opens at' }).fill('-30');
  await shoot('gate');
  assert.equal((await settings()).live.clean.voicemod.gate.thresholdDb, -30);
  assert.equal((await settings()).live.clean.voicemod.gate.on, false, 'right-click must not switch it on');
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('#tuner').isVisible(), false);

  await button('Backup mic').click();
  await button('Compressor').click({ button: 'right' });
  await page.getByRole('slider', { name: 'Volume boost' }).fill('9');
  const { clean } = (await settings()).live;
  assert.equal(clean.backup.comp.boostDb, 9);
  assert.equal(clean.voicemod.comp.boostDb, 4);
});

test('the EQ says what it does', async () => {
  await button('EQ').click({ button: 'right' });
  await page.getByRole('slider', { name: 'Treble' }).fill('6');
  await page.getByText('+6 dB').waitFor();
  await page.getByText('−2 dB').waitFor();
  await page.getByRole('slider', { name: 'Remove rumble below' }).fill('0');
  await page.locator('#tuner').getByText('Off').waitFor();
  await shoot('eq');
  assert.deepEqual((await settings()).live.clean.voicemod.eq, { on: false, lowCutHz: 0, bassDb: -2, middleDb: 0, trebleDb: 6 });
});

test('a mix can be tested before others hear it', async () => {
  await connect();
  const trial = (state) => page.evaluate((state) => { window.fake.levels.trial = { mix: 'stream', done: 0.5, ...state }; }, state);
  await button('Test Stream').click();
  await page.getByText('This records 5 seconds of what viewers get.').waitFor();
  assert.deepEqual(await called('try_out'), [{ mix: 'stream' }]);
  await trial({ state: 'playing' });
  await page.getByText('This is what viewers hear.').waitFor();
  await shoot('test');
  await trial({ state: 'finished', verdict: 'quiet' });
  await page.getByText('Turn up the blocks under Stream.').waitFor();
  await button('Test again').click();
  await page.getByText('This records 5 seconds').waitFor();
  assert.equal((await called('try_out')).length, 2);
  await trial({ state: 'failed', reason: 'The cable is gone.' });
  await page.getByText('The cable is gone.').waitFor();
  await page.keyboard.press('Escape');
  await page.locator('#trial').waitFor({ state: 'hidden' });
  await page.waitForFunction(() => window.fake.calls.some(([name]) => name === 'stop_trial'));
});

test('a warning helps, and can be ignored', async () => {
  await connect();
  const notice = page.locator('#notice');
  assert.equal(await notice.isVisible(), false);
  await change((fake) => {
    fake.warnings = [{ key: 'echo nvidia 0 0', kind: 'echo', program: 'nvidia', channel: 0, output: 0, now: true }];
    fake.view.settings.live.mix[0][0].on = true;
  });
  await page.getByText('Your voice is in your NVIDIA replays twice, because Hear myself is on.').waitFor();
  await shoot('warning');
  await button('Turn it off').click();
  assert.equal((await settings()).live.mix[0][0].on, false);

  await change((fake) => { fake.warnings = [{ key: 'mic', kind: 'mic', device: 'b3r Mix Stream (2- b3r Mix Stream)', better: 'USB mic', useless: true }]; });
  await page.getByText('Windows gives apps “b3r Mix Stream” as the mic').waitFor();
  await change((fake) => { fake.refuse = 'Windows didn’t change it.'; });
  await button('Use your own mic').click();
  await page.getByText('Windows didn’t change it.').waitFor();
  await change((fake) => { fake.refuse = null; });
  await button('Use your own mic').click();
  await notice.waitFor({ state: 'hidden' });
  assert.deepEqual(await called('fix_default'), [{ playback: false }, { playback: false }]);

  await change((fake) => { fake.warnings = [{ key: 'app discord', kind: 'app', program: 'discord', uses: { state: 'wrong', device: 'USB mic' } }]; });
  await page.getByText('Discord uses “USB mic” as your mic').waitFor();
  await button('Ignore').click();
  await notice.waitFor({ state: 'hidden' });
  assert.deepEqual((await settings()).ignored, ['app discord']);
});

test('the setup guide shows what to choose and what is wrong', async () => {
  await connect();
  await change((fake) => {
    const uses = { voicemod: { state: 'right', device: 'USB mic' }, discord: { state: 'wrong', device: 'USB mic' }, roblox: { state: 'closed' }, obs: { state: 'both', device: 'USB headset' }, nvidia: { state: 'nothing' } };
    fake.guide = {
      names: { mic: 'USB mic', headphones: 'USB headset', stream: 'b3r Mix Stream (b3r Mix Stream)', voice: 'b3r Mix Voice (2- b3r Mix Voice)', replay: 'b3r Mix Replay (b3r Mix Replay)' },
      speakers: { device: 'b3r Mix Voice (2- b3r Mix Voice)', better: 'USB headset', useless: true },
      mic: { device: 'USB mic', better: null, useless: false },
      apps: Object.entries(uses).map(([program, uses]) => ({ program, uses })),
      echoes: [{ program: 'nvidia', channel: 0, output: 0, now: false }],
    };
    fake.view.settings.live.mix[0][0].on = true;
    fake.warnings = [{ key: 'app discord', kind: 'app', program: 'discord', uses: uses.discord }];
  });
  await button('Show me how').click();
  const card = (program) => page.locator(`#guide-${program}`);
  await page.locator('#guide-discord.here').getByText('Uses “USB mic”').waitFor();
  assert.match(await card('discord').textContent(), /Input device.*b3r Mix Voice/);
  assert.match(await card('voicemod').textContent(), /Set up right/);
  assert.match(await card('roblox').textContent(), /Not open/);
  assert.match(await card('obs').textContent(), /viewers hear everything twice/);
  // It isn't recording, so this is only what would happen.
  assert.match(await card('nvidia').textContent(), /Microphone.*b3r Mix Replay.*Your voice would be in your NVIDIA replays twice/);
  await shoot('guide');
  await card('nvidia').getByRole('button', { name: 'Turn it off' }).click();
  assert.equal((await settings()).live.mix[0][0].on, false);
  await button('Use your headphones').click();
  await page.locator('.step', { hasText: 'Settings > System > Sound' }).getByText('Set up right').waitFor();
  assert.deepEqual(await called('fix_default'), [{ playback: true }]);
  await button('Done').click();
  assert.equal(await page.locator('#guide').isVisible(), false);
});

test('a key from GitHub brings updates', async () => {
  await change((fake) => { fake.view.update = { state: 'noKey' }; });
  await page.getByText('It needs a key from your GitHub once.').waitFor();
  await button('Show me how').click();
  await button('Open GitHub').click();
  assert.equal((await called('open_key_page')).length, 1);
  await shoot('update-key');
  const key = page.getByLabel('Paste the key here.');
  await key.fill('github_pat_wrong');
  await button('Use this key').click();
  await page.getByText('GitHub doesn’t know this key.').waitFor();
  await key.fill('github_pat_right');
  await page.keyboard.press('Enter');
  await page.getByText('You have the newest version, 0.3.0.').waitFor();
  assert.equal(await key.inputValue(), '', 'the key is not left on the screen');
  assert.equal(await page.locator('#notice').isVisible(), false);

  await button('Look now').click();
  await page.getByText('Version 0.3.1 is ready.').waitFor();
  await shoot('update-ready');
  await button('Done').click();
  await button('Later').click();
  assert.equal(await page.locator('#notice').isVisible(), false);
  // It stays within reach.
  await button('Update to 0.3.1').click();
  await page.evaluate(() => { window.fake.refuse = 'The update didn’t start.'; });
  await button('Update now').click();
  await page.getByText('The update didn’t start.').waitFor();
  await button('Remove the key').click();
  await button('Open GitHub').waitFor();
});

test('Voicemod stopping shows a way out', async () => {
  await connect();
  await page.evaluate(() => { window.fake.view.voicemodLost = true; window.fake.show(); });
  await page.getByText('Voicemod stopped, so nobody can hear you.').waitFor();
  await shoot('voicemod-stopped');
  await button('Use backup mic').click();
  assert.equal((await settings()).source, 'backup');
  assert.equal(await page.getByText('Voicemod stopped').isVisible(), false);
});

test('hotkeys can be changed, cleared and kept', async () => {
  const mic = page.getByRole('button', { name: /shortcut for Mute mic/ });
  await mic.click();
  await page.keyboard.press('k');
  await page.getByText('Add Ctrl, Alt or Shift').waitFor();
  await page.keyboard.press('Control+Shift+K');
  assert.equal((await settings()).hotkeys.mic, 'Ctrl+Shift+KeyK');
  assert.equal(await mic.textContent(), 'Ctrl + Shift + K');

  await mic.click();
  await page.keyboard.press('Escape');
  assert.equal((await settings()).hotkeys.mic, 'Ctrl+Shift+KeyK');
  assert.deepEqual((await page.evaluate(() => window.fake.calls)).at(-1), ['pause_hotkeys', { paused: false }]);

  await mic.click();
  await page.keyboard.press('Backspace');
  assert.equal(await mic.textContent(), 'None');
});

test('too loud is shown', async () => {
  await connect();
  await page.evaluate(() => { window.fake.levels.outputs[1] = 1.2; });
  await page.getByText('Too loud').waitFor();
});

test('sound setup picks devices and explains problems', async () => {
  await page.getByText('Not set up yet: Voicemod').waitFor();
  await connect();
  await page.getByText('All your sound devices are connected').waitFor();
  await page.evaluate(() => {
    window.fake.status.output1 = { state: 'missing' };
    window.fake.view.loops[2] = true;
    window.fake.show();
  });
  await page.getByText('Not connected: Stream mix').waitFor();
  await button('Sound setup').click();
  await page.getByText('Spotify plays on another device than your headphones').waitFor();
  await page.getByText('it would echo').waitFor();
  await shoot('setup');

  const game = page.getByLabel(/^Game/).and(page.locator('select'));
  assert.equal(await game.locator('option:checked').textContent(), 'All other apps');
  await game.selectOption({ label: 'Spotify' });
  assert.deepEqual((await settings()).devices.inputs[2], { kind: 'app', exe: 'Spotify.exe' });
  await page.getByLabel(/^Music/).and(page.locator('select')).selectOption({ label: 'CABLE Input (VB-Audio Virtual Cable)' });
  assert.deepEqual((await settings()).devices.inputs[4], { kind: 'playback', id: 'CABLE Input (VB-Audio Virtual Cable)', name: 'CABLE Input (VB-Audio Virtual Cable)' });
  await page.getByLabel(/^Stream mix/).selectOption({ label: 'Nothing' });
  assert.equal((await settings()).devices.outputs[1], null);

  // A chosen device that was unplugged stays in the list.
  await page.evaluate(() => { window.fake.devices.recording.splice(1, 1); });
  await page.getByLabel(/^Backup mic/).locator('option', { hasText: 'Microphone (USB mic) (not connected)' }).waitFor({ state: 'attached', timeout: 5000 });
  await button('Done').click();
  assert.equal(await page.locator('#setup').isVisible(), false);
});

test('one button adds the cables and starts using them', async () => {
  await connect();
  await button('Sound setup').click();
  await page.evaluate(() => { window.fake.refuse = 'Windows needs your permission for this. Nothing was changed.'; });
  await button('Add the cables').click();
  await page.getByText('Nothing was changed').waitFor();
  await page.evaluate(() => { window.fake.refuse = null; });
  await button('Add the cables').click();
  await page.getByText('Choose “b3r Mix Voice” as the mic in Discord and Roblox').waitFor();
  await shoot('cables');
  assert.equal(await button('Add the cables').isVisible(), false);
  assert.deepEqual((await settings()).devices.outputs.slice(1).map((d) => d.name), ['b3r Mix Stream (b3r Mix Stream)', 'b3r Mix Voice (b3r Mix Voice)', 'b3r Mix Replay (b3r Mix Replay)']);

  // The cables stay on offer after picking something else.
  await page.getByLabel(/^Voice for replays/).selectOption({ label: 'Nothing' });
  await button('Use the b3r Mix cables').waitFor();
});

test('cables from an older version can be updated', async () => {
  await connect();
  await button('Sound setup').click();
  await button('Add the cables').click();
  await page.getByText('Your cables are ready').waitFor();
  await button('Done').click();
  const [setup, notice] = [page.locator('#setup'), page.locator('#notice')];
  for (const [state, what, program] of [['noReplay', 'There’s a new cable for NVIDIA.', 'nvidia'], ['outdated', 'Your cables need an update', 'discord']]) {
    await page.evaluate((state) => { window.fake.cables.state = state; if (state === 'noReplay') window.fake.view.settings.devices.outputs[3] = null; }, state);
    await button('Sound setup').click();
    await setup.getByText('Your cables need an update').waitFor();
    await button('Done').click();
    // The main window says so too, and shows what to do in the other app after.
    await notice.getByText(what).waitFor();
    await shoot(`update-${state}`);
    await button('Update the cables').click();
    await page.locator(`#guide-${program}.here`).waitFor();
    await button('Done').click();
    assert.equal(await notice.isVisible(), false);
    await button('Sound setup').click();
    await setup.getByText('Your cables are ready').waitFor();
    await button('Done').click();
  }
  assert.equal((await settings()).devices.outputs[3].name, 'b3r Mix Replay (b3r Mix Replay)');
});

test('without Steam it says what is missing', async () => {
  await page.evaluate(() => { window.fake.cables.steam = false; });
  await button('Sound setup').click();
  await page.getByText('install Steam and open it once').waitFor();
  assert.equal(await button('Add the cables').isVisible(), false);
});

test('names from devices are never treated as page code', async () => {
  await page.evaluate(() => {
    const name = '<img src=x onerror="window.hacked = true">';
    window.fake.devices.recording = [{ id: name, name, isDefault: false }];
    window.fake.view.settings.devices.inputs[1] = { kind: 'recording', id: name, name };
    window.fake.show();
  });
  await button('Sound setup').click();
  await page.locator('option', { hasText: '<img' }).first().waitFor({ state: 'attached' });
  assert.equal(await page.evaluate(() => window.hacked), undefined);
});

test('fits a small window', async () => {
  await connect();
  await page.setViewportSize({ width: 430, height: 800 });
  const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  assert.ok(wide <= 0, `${wide}px too wide`);
  await shoot('small');
});
