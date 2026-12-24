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
  page = await browser.newPage({ viewport: { width: 1360, height: 1060 } });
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
const shoot = async (name) => { if (shots) await page.screenshot({ path: join(shots, `${name}.png`) }); };

async function connect() {
  await page.evaluate(() => {
    const device = (name, isDefault = false) => ({ id: name, name, isDefault });
    window.fake.devices = {
      recording: [device('Microphone (Voicemod Virtual Audio Device (WDM))', true), device('Microphone (USB mic)'), device('CABLE Output (VB-Audio Virtual Cable)')],
      playback: [device('Headphones (USB headset)', true), device('CABLE Input (VB-Audio Virtual Cable)'), device('Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)')],
      apps: [{ exe: 'Discord.exe', playsOn: ['Headphones (USB headset)'] }, { exe: 'Spotify.exe', playsOn: ['Hi-Fi Cable Input (VB-Audio Hi-Fi Cable)'] }],
    };
    const d = window.fake.view.settings.devices;
    const recording = (n) => { const { id, name } = window.fake.devices.recording[n]; return { kind: 'recording', id, name }; };
    d.inputs = [recording(0), recording(1), { kind: 'others' }, { kind: 'app', exe: 'Discord.exe' }, { kind: 'app', exe: 'Spotify.exe' }];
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
  await page.evaluate(() => { window.fake.levels.mixes[1] = 1.2; });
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
  await page.getByText('Now choose “b3r Mix Discord” as the input device in Discord').waitFor();
  await shoot('cables');
  assert.equal(await button('Add the cables').isVisible(), false);
  assert.deepEqual((await settings()).devices.outputs.slice(1).map((d) => d.name), ['b3r Mix Stream (b3r Mix Stream)', 'b3r Mix Discord (b3r Mix Discord)']);

  // The cables stay on offer after picking something else.
  await page.getByLabel(/^Stream mix/).selectOption({ label: 'Nothing' });
  await button('Use the b3r Mix cables').waitFor();
});

test('cables from an older version can be updated', async () => {
  await connect();
  await button('Sound setup').click();
  await button('Add the cables').click();
  await page.getByText('Now choose “b3r Mix Discord”').waitFor();
  await button('Done').click();
  await page.evaluate(() => { window.fake.cables.outdated = true; });
  await button('Sound setup').click();
  await page.getByText('Your cables need an update').waitFor();
  await button('Update the cables').click();
  await page.getByText('Now choose “b3r Mix Discord”').waitFor();
  assert.equal(await button('Update the cables').isVisible(), false);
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
