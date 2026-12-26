// Clicks through the screens in a browser, with a stand-in for the Rust side.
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

/** Opens b3r Mix. `setup` changes the stand-in before that. */
async function open(setup = () => {}) {
  await page?.close();
  page = await browser.newPage({ viewport: { width: 1360, height: 900 } });
  page.setDefaultTimeout(5000);
  page.on('pageerror', (error) => problems.push(String(error)));
  page.on('console', (message) => { if (message.type() === 'error') problems.push(message.text()); });
  await page.addInitScript(`window.fakeSetup = ${setup}`);
  await page.addInitScript({ path: join(here, 'fake-app.js') });
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.locator('h1:visible').waitFor();
}
beforeEach(async () => {
  problems = [];
  await open();
});
afterEach(() => assert.deepEqual(problems, []));

const button = (name) => page.getByRole('button', { name, exact: true });
const slider = (name) => page.getByRole('slider', { name, exact: true });
const text = (words) => page.getByText(words);
const pressed = (name) => button(name).getAttribute('aria-pressed');
const head = (channel) => page.getByRole('button', { name: new RegExp(`^${channel} uses `) });
const menu = () => page.locator('.menu');
const item = (name) => menu().getByRole('button', { name, exact: true });
const tab = (name) => page.locator('#rail').getByRole('button', { name }).click();
const names = (selector) => page.locator(`${selector}:visible`).allTextContents();
const channels = () => names('.strip .title');

const settings = () => page.evaluate(() => window.fake.settings);
/** Changes something outside of the window, and tells the window. */
const change = (f, arg) => page.evaluate(([f, arg]) => { new Function('fake', 'arg', `(${f})(fake, arg)`)(window.fake, arg); window.fake.show(); }, [String(f), arg]);
const called = (name) => page.evaluate((name) => window.fake.calls.filter(([n]) => n === name).map(([, args]) => args), name);
const shoot = async (name) => { if (shots) await page.screenshot({ path: join(shots, `${name}.png`) }); };
const overflow = () => page.evaluate(() => ({ tall: document.documentElement.scrollHeight - innerHeight, wide: document.documentElement.scrollWidth - innerWidth }));

// The mixer

test('a sound can go to each place, at its own volume', async () => {
  await shoot('mixer');
  assert.deepEqual(await channels(), ['Mic', 'Game', 'Chat', 'Music', 'Browser']);
  assert.equal(await pressed('Mic to your stream'), 'true');
  await button('Mic to your stream').click();
  assert.equal(await pressed('Mic to your stream'), 'false');
  await slider('Music volume in your headphones').fill('70');
  await button('Browser to voice chat').click();
  const { live } = await settings();
  assert.deepEqual([live[0][1], live[3][0], live[4][2]], [{ on: false, vol: 90 }, { on: true, vol: 70 }, { on: true, vol: 40 }]);

  await button('Mute Music everywhere').click();
  assert.equal(await pressed('Unmute Music everywhere'), 'true');
  assert.deepEqual((await settings()).muted, [3]);
  await button('Hear myself').click();
  assert.equal(await pressed('Mic to your headphones'), 'true');
});

test('quick changes add up', async () => {
  // One right after the other, before b3r Mix could answer the first one.
  await page.evaluate(() => {
    const [key, volume] = ['button[aria-label="Game to your stream"]', 'input[aria-label="Game volume in your stream"]'].map((which) => document.querySelector(which));
    volume.value = 10;
    volume.dispatchEvent(new Event('input'));
    key.click();
    volume.value = 20;
    volume.dispatchEvent(new Event('input'));
  });
  await page.waitForFunction(() => window.fake.settings.live[1][1].vol === 20);
  assert.deepEqual((await settings()).live[1][1], { on: false, vol: 20 });
});

test('an old answer never replaces a newer one', async () => {
  await page.evaluate(() => { window.before = window.fake.snapshot(); });
  await button('Mute Game everywhere').click();
  await page.evaluate(() => window.fake.show(window.before));
  assert.equal(await pressed('Unmute Game everywhere'), 'true');

  // The very first answer can be old already when it arrives.
  await open((fake) => { fake.whileLoading = () => { fake.settings.muted = [3]; fake.show(); }; });
  assert.equal(await pressed('Unmute Music everywhere'), 'true');
});

test('a fader can be dragged without jumping back', async () => {
  const fader = slider('Game volume in your headphones');
  const box = await fader.boundingBox();
  const move = (at) => page.mouse.move(box.x + box.width / 2, box.y + box.height * (1 - at));
  await move(0.8);
  await page.mouse.down();
  for (const at of [0.7, 0.5, 0.3]) await move(at);
  await page.mouse.up();
  const { vol } = (await settings()).live[1][0];
  assert.ok(vol > 25 && vol < 35, `ended at ${vol}`);
  assert.equal(await fader.inputValue(), String(vol));
});

test('everything fits', async () => {
  for (const [name, height] of [['Mixer', 900], ['Voice', 900], ['Apps', 900], ['Settings', 900], ['Mixer', 720]]) {
    await page.setViewportSize({ width: 1360, height });
    await tab(name);
    const { tall, wide } = await overflow();
    // These have more settings than there is room for.
    assert.ok((tall <= 0 || ['Voice', 'Settings'].includes(name)) && wide <= 0, `${name}: ${tall}px too tall, ${wide}px too wide`);
  }
  // Something always moves out of the way in a small window, but nothing sideways.
  await page.setViewportSize({ width: 420, height: 800 });
  for (const name of ['Mixer', 'Voice', 'Apps', 'Settings']) {
    await tab(name);
    await shoot(`small-${name.toLowerCase()}`);
    assert.ok((await overflow()).wide <= 0, `${name} is too wide`);
  }
});

test('the screens stay within reach while something scrolls', async () => {
  await page.setViewportSize({ width: 1024, height: 600 });
  await tab('Settings');
  await button('Save a problem report').scrollIntoViewIfNeeded();
  assert.ok(await page.evaluate(() => scrollY) > 100, 'it scrolled');
  const { y } = await page.locator('#rail button').first().boundingBox();
  assert.ok(y > 0, `the first one is at ${y}`);
});

test('presets keep what was saved', async () => {
  assert.equal(await button('Save to Streaming').isVisible(), false);
  await button('Hear myself').click();
  await button('Undo changes').click();
  assert.equal(await pressed('Hear myself'), 'false');
  await button('Game to your stream').click();
  await button('Save to Streaming').click();
  await button('Gaming').click();
  assert.equal(await pressed('Mic to voice chat'), 'true');
  await button('Streaming').click();
  assert.equal(await pressed('Game to your stream'), 'false');
});

test('presets can be added, renamed, copied and deleted', async () => {
  await slider('Mic volume in your stream').fill('12');
  await button('Make a new preset').click();
  // It starts with what is set now, and the name is ready to be changed.
  assert.equal(await page.evaluate(() => document.activeElement.value), 'Preset 4');
  await page.keyboard.type('Friday night with friends');
  await page.keyboard.press('Enter');
  assert.equal(await menu().isVisible(), false);
  assert.equal(await pressed('Friday night with '), 'true');
  let { presets, preset } = await settings();
  assert.deepEqual(presets.at(-1), { id: preset, name: 'Friday night with ', mix: { ...presets[1].mix, 0: [{ on: false, vol: 50 }, { on: true, vol: 12 }, { on: true, vol: 90 }] } });

  await button('Rename or delete the preset Friday night with ').click();
  await shoot('preset');
  await item('Make a copy').click();
  assert.equal((await settings()).presets.length, 5);
  for (let left = 4; left > 0; left -= 1) {
    if (!await menu().isVisible()) await page.getByRole('button', { name: /^Rename or delete/ }).click();
    await item('Delete this preset').click();
    assert.equal((await settings()).presets.length, left);
  }
  await page.getByRole('button', { name: /^Rename or delete/ }).click();
  await item('Make a copy').waitFor();
  assert.equal(await item('Delete this preset').isVisible(), false, 'one always stays');
});

test('channels can be added and removed', async () => {
  await button('Add a channel').click();
  // What has a channel by now isn't on offer, and neither are b3r Mix's own cables.
  assert.deepEqual(await names('.menu-list button'), ['VLC', 'Roblox', 'Microphone (Voicemod Virtual Audio Device (WDM))', 'Speakers (Realtek Audio)']);
  await shoot('add');
  await item('Roblox').click();
  assert.deepEqual(await channels(), ['Mic', 'Game', 'Chat', 'Music', 'Browser', 'Roblox']);
  assert.deepEqual([await pressed('Roblox to your headphones'), await pressed('Roblox to your stream'), await pressed('Roblox to voice chat')], ['true', 'false', 'false']);

  await head('Music').click();
  await menu().getByRole('button', { name: 'Remove the channel Music' }).click();
  await text('Music is removed. Its sound now comes in through Game.').waitFor();
  assert.deepEqual(await channels(), ['Mic', 'Game', 'Chat', 'Browser', 'Roblox']);
  assert.equal(await menu().isVisible(), false);
  await shoot('removed');
  await button('Bring it back').click();
  assert.deepEqual(await channels(), ['Mic', 'Game', 'Chat', 'Music', 'Browser', 'Roblox']);
  assert.equal(await text('Music is removed').isVisible(), false);

  await head('Game').click();
  await menu().getByRole('button', { name: 'Remove the channel Game' }).click();
  await text('Game is removed.').waitFor();
  await button('Close').click();
  assert.equal(await text('Game is removed.').isVisible(), false);
});

test('there is room for many channels, up to a limit', async () => {
  await change(({ settings }) => {
    for (let id = 5; id <= 15; id += 1) {
      settings.channels.push({ id, name: `App ${id}`, from: { kind: 'app', exe: `app${id}.exe`, name: `App ${id}` } });
      for (const mix of [settings.live, ...settings.presets.map((p) => p.mix)]) mix[id] = [80, 60, 40].map((vol) => ({ on: true, vol }));
    }
  });
  await head('App 15').scrollIntoViewIfNeeded();
  await shoot('many');
  assert.ok((await overflow()).wide <= 0);
  await button('Add a channel').click();
  await text('b3r Mix can take 15 channels. Remove one to add another.').waitFor();
  await change(({ settings }) => {
    for (let id = 4; id <= 15; id += 1) settings.presets.push({ id, name: `Another preset ${id}`, mix: settings.presets[0].mix });
  });
  assert.ok((await overflow()).wide <= 0);
  assert.equal(await button('Another preset 15').isVisible(), true);
  await shoot('many-presets');
});

test('a channel can get another name and another sound', async () => {
  await head('Music').click();
  await shoot('source');
  const name = menu().getByLabel('Name');
  await name.fill('My very long songs');
  assert.equal((await settings()).channels[2].name, 'My very long s');
  await name.fill('');
  await page.keyboard.press('Enter');
  assert.deepEqual(await channels(), ['Mic', 'Game', 'Chat', 'No name', 'Browser']);
  await button('Mute No name everywhere').waitFor();

  await head('No name').click();
  assert.equal(await item('Spotify').getAttribute('aria-pressed'), 'true');
  await item('VLC').click();
  assert.deepEqual((await settings()).channels[2].from, { kind: 'app', exe: 'vlc.exe', name: 'VLC' });
  await head('No name').click();
  await item('Speakers (Realtek Audio)').click();
  assert.deepEqual((await settings()).channels[2].from, { kind: 'playback', id: 'Speakers (Realtek Audio)', name: 'Speakers (Realtek Audio)' });
  await head('No name').click();
  await item('Nothing').click();
  assert.deepEqual((await settings()).channels[2].from, { kind: 'none' });
});

test('channels say what is going on', async () => {
  const note = (id) => page.locator('.strip .note').nth(id);
  await change((fake) => {
    fake.view.devices.apps[1].playsOn = ['Speakers (Realtek Audio)'];
    fake.settings.live[2][2].on = true;
  });
  await page.waitForFunction(() => document.querySelectorAll('.strip .note')[2].textContent === 'Echo for friends');
  assert.deepEqual([await note(0).textContent(), await note(1).textContent(), await note(3).textContent()], ['USB mic', 'All other apps', 'Plays on Realtek Audio']);
  await shoot('notes');
  await head('Music').click();
  await text('Spotify plays on “Speakers (Realtek Audio)”. Change its output there to hear it in your headphones.').waitFor();
  await page.keyboard.press('Escape');

  await change((fake) => {
    fake.settings.live[2][2].on = false;
    fake.view.devices.apps.length = 0;
    fake.status.input4 = { state: 'missing' };
    fake.levels.ducked = true;
  });
  await page.waitForFunction(() => document.querySelectorAll('.strip .note')[3].textContent === 'Spotify isn’t open');
  await change((fake) => { fake.status = {}; });
  await page.waitForFunction(() => document.querySelectorAll('.strip .note')[3].textContent === 'Lowered now');
  assert.equal(await note(2).textContent(), 'Discord');
});

test('any mic can be the main or the backup mic', async () => {
  await head('Mic').click();
  await shoot('mic');
  const voicemod = 'Microphone (Voicemod Virtual Audio Device (WDM))';
  const [main, backup] = [0, 1].map((n) => menu().locator('.menu-group').nth(n));
  await main.getByRole('button', { name: voicemod }).click();
  assert.equal((await settings()).mics.main.name, voicemod);
  await head('Mic').getByText('Voicemod').waitFor();

  await head('Mic').click();
  // The one in use for the other moves over.
  await main.getByRole('button', { name: 'Microphone (Headset mic)' }).click();
  const { mics } = await settings();
  assert.deepEqual([mics.main.name, mics.backup.name], ['Microphone (Headset mic)', voicemod]);
  await button('Backup mic').click();
  assert.equal((await settings()).source, 'backup');

  await head('Mic').click();
  await backup.getByRole('button', { name: 'No backup' }).click();
  assert.equal((await settings()).source, 'main');
  assert.equal(await button('Backup mic').isVisible(), false);
  await tab('Settings');
  assert.equal(await text('Switch between main and backup mic').isVisible(), false);
});

test('outputs can go anywhere', async () => {
  const [you, stream] = [head('You'), head('Stream')];
  await stream.click();
  // Only its own cable, not those of the others.
  assert.deepEqual(await names('.menu-list button'), ['b3r Mix Stream', 'Headphones (USB headset)', 'Speakers (Realtek Audio)', 'Nothing']);
  await item('Headphones (USB headset)').click();
  await stream.getByText('Same as You').waitFor();
  await stream.click();
  await text('“You” goes here too, so the two blend together.').waitFor();
  await item('Nothing').click();
  await stream.getByText('Nothing').waitFor();
  assert.equal((await settings()).outputs[1], null);

  await change((fake) => {
    fake.view.devices.playback.shift();
    fake.status.output0 = { state: 'missing' };
    fake.view.loops[2] = true;
    fake.status.output3 = { state: 'failed', reason: 'Another app uses it alone.' };
  });
  await you.getByText('Not found').waitFor();
  await head('Friends').getByText('Would echo').waitFor();
  await head('Replay mic').getByText('Not working').waitFor();
  await shoot('outputs');
  await you.click();
  // A chosen device that was unplugged stays in the list.
  assert.equal(await item('Headphones (USB headset) (not connected)').getAttribute('aria-pressed'), 'true');
  await text('It connects by itself when you plug it in.').waitFor();
  await item('Speakers (Realtek Audio)').click();
  assert.equal((await settings()).outputs[0].name, 'Speakers (Realtek Audio)');
  await head('Replay mic').click();
  await text('Another app uses it alone.').waitFor();
});

test('a list goes when its button scrolls away', async () => {
  const strips = '#strips';
  await page.setViewportSize({ width: 1024, height: 689 });
  // Bringing the button into view for the click is no reason.
  await page.evaluate((strips) => { document.querySelector(strips).scrollLeft = 1000; }, strips);
  await head('Mic').click();
  await page.evaluate(() => new Promise((done) => { requestAnimationFrame(() => requestAnimationFrame(done)); }));
  await item('No backup').waitFor({ timeout: 500 });
  await page.evaluate((strips) => { document.querySelector(strips).scrollLeft = 100; }, strips);
  await menu().waitFor({ state: 'detached' });
});

test('lists work with the keyboard', async () => {
  await head('Music').focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Tab');
  assert.equal(await page.evaluate(() => document.activeElement.getAttribute('aria-label')), 'Name');
  await page.keyboard.press('Escape');
  assert.equal(await menu().isVisible(), false);
  assert.match(await page.evaluate(() => document.activeElement.getAttribute('aria-label')), /^Music uses/);
  assert.equal(await head('Music').getAttribute('aria-expanded'), 'false');

  // Only one is open, and a click elsewhere closes it.
  await head('Music').click();
  await head('Chat').click();
  assert.equal(await menu().count(), 1);
  assert.equal(await menu().getAttribute('aria-label'), 'Source for Chat');
  await page.locator('h1:visible').click();
  assert.equal(await menu().count(), 0);
});

test('too loud is shown', async () => {
  await page.evaluate(() => { window.fake.levels.outputs[1] = 1.2; });
  await page.locator('.loud', { hasText: 'Too loud' }).nth(1).getByText('Too loud').waitFor();
  await page.getByRole('img', { name: 'Level in your stream, too loud' }).waitFor();
});

// Voice

test('each mic has its own effects', async () => {
  await button('Voice effects, 0 on').click();
  await button('Gate').click();
  await slider('Opens at').fill('-30');
  await button('Backup mic').click();
  assert.equal(await pressed('Noise removal'), 'true');
  assert.equal(await pressed('Gate'), 'false');
  await slider('Volume boost').fill('9');
  const { main, backup } = (await settings()).effects;
  assert.deepEqual([main.gate, main.comp.boostDb], [{ on: true, thresholdDb: -30, attackMs: 2, holdMs: 120, releaseMs: 250 }, 4]);
  assert.deepEqual([backup.gate.on, backup.comp.boostDb], [false, 9]);
  await text('These settings are for Headset mic. Your other mic has its own.').waitFor();
  await tab('Mixer');
  await button('Voice effects, 1 on').waitFor();
});

test('the effects leave the soundboard of Voicemod alone', async () => {
  await tab('Voice');
  const skip = button('Skip Voicemod’s soundboard');
  assert.ok(!await skip.isVisible(), 'other mics have none');
  await change((fake) => { fake.settings.mics.main = { id: 'v', name: 'Microphone (Voicemod Virtual Audio Device (WDM))' }; });
  assert.equal(await skip.getAttribute('aria-pressed'), 'true');

  const [usual, paused] = ['These settings are for Voicemod.', 'Voicemod plays a sound, so the effects pause.'].map(text);
  // Here one of the texts needs more lines than the other.
  await page.setViewportSize({ width: 860, height: 900 });
  const top = async () => (await page.locator('#chain').boundingBox()).y;
  const before = await top();
  assert.ok(await usual.isVisible() && !await paused.isVisible());
  await page.evaluate(() => { window.fake.levels.paused = true; });
  await paused.waitFor();
  await shoot('voice-paused');
  assert.ok(!await usual.isVisible());
  assert.equal(await top(), before, 'nothing jumps');
  await page.evaluate(() => { window.fake.levels.paused = false; });
  await usual.waitFor();

  await skip.click();
  const { main, backup } = (await settings()).effects;
  assert.deepEqual([main.skipSounds, main.noise, backup.skipSounds], [false, { on: false, strength: 85, breaths: true }, true]);
});

test('effects say and show what they do', async () => {
  await tab('Voice');
  for (const name of ['Noise removal', 'Gate', 'EQ', 'Compressor', 'Automatic volume', 'De-esser', 'Pop filter']) await button(name).click();
  await shoot('voice');
  assert.equal(await pressed('Clear'), 'true');
  await slider('8000 Hz').fill('6');
  assert.equal(await slider('8000 Hz').getAttribute('aria-valuetext'), '+6 dB');
  assert.deepEqual(await names('.pitches .number'), ['−3', '−2', '−3', '−1', '0', '+2', '+4', '+6']);
  assert.equal(await pressed('Clear'), 'false');
  assert.equal(await pressed('Take out breaths'), 'true');
  await button('Take out breaths').click();
  assert.equal(await pressed('Take out breaths'), 'false');
  assert.deepEqual((await settings()).effects.main.noise, { on: true, strength: 85, breaths: false });
  await slider('Remove rumble below').fill('0');
  await page.getByText('Off', { exact: true }).waitFor();
  assert.equal(await slider('Remove rumble below').getAttribute('aria-valuetext'), 'Off');
  assert.deepEqual((await settings()).effects.main.eq, { on: true, lowCutHz: 0, bands: [-3, -2, -3, -1, 0, 2, 4, 6] });
  await button('Natural').click();
  assert.deepEqual((await settings()).effects.main.eq.bands, Array(8).fill(0));

  // Your own voice moves next to the yellow line of the gate.
  const voice = page.locator('.effect .now').nth(1);
  await page.waitForFunction(() => document.querySelectorAll('.effect .now')[1].classList.contains('open'));
  const loud = await voice.getAttribute('d');
  await page.evaluate(() => { window.fake.levels.inputs[0] = 0.001; });
  await page.waitForFunction(() => !document.querySelectorAll('.effect .now')[1].classList.contains('open'));
  assert.notEqual(await voice.getAttribute('d'), loud);
});

test('the handles of the EQ are on its curve', async () => {
  await tab('Voice');
  await slider('Remove rumble below').fill('0');
  // Alone, a band reaches exactly what it is set to in its middle.
  await change((fake) => { fake.settings.effects.main.eq = { on: true, lowCutHz: 0, bands: [0, 0, 0, 12, 0, 0, -12, 0] }; });
  const [curve, dots] = await page.evaluate(() => {
    const svg = document.querySelector('.graph:has(.handle) svg'), box = svg.getBoundingClientRect();
    const points = svg.querySelector('.front').getAttribute('d').slice(1).split('L').map((point) => point.split(' ').map(Number));
    const handles = [...document.querySelectorAll('.handle')].map((node) => node.getBoundingClientRect());
    // A handle moves within its box, half of its own height away from both ends.
    const middle = (box, db) => box.bottom - 9 - (box.height - 18) * (db + 12) / 24;
    return [points.map(([x, y]) => [box.left + x / 240 * box.width, box.top + y / 140 * box.height]),
      handles.map((box, n) => [box.left + box.width / 2, middle(box, [0, 0, 0, 12, 0, 0, -12, 0][n])])];
  });
  for (const n of [3, 6]) {
    const [x, y] = dots[n];
    const nearest = curve.reduce((best, point) => (Math.abs(point[0] - x) < Math.abs(best[0] - x) ? point : best));
    assert.ok(Math.abs(nearest[1] - y) < 4, `band ${n} is at ${y}, and the curve at ${nearest[1]}`);
  }
});

test('more settings are there for those who want them', async () => {
  await tab('Voice');
  const fast = slider('Reacts within');
  assert.ok(!await fast.isVisible());
  await button('More settings').click();
  await fast.fill('20');
  await slider('Follows within').fill('6');
  await slider('Works above').fill('6500');
  await text('6.5 kHz').waitFor();
  const { comp, auto, ess } = (await settings()).effects.main;
  assert.deepEqual([comp.attackMs, auto.seconds, ess.fromHz], [20, 6, 6500]);
  await page.reload();
  await tab('Voice');
  await fast.waitFor();
  await button('Fewer settings').click();
  assert.ok(!await fast.isVisible());
});

test('voice profiles keep the effects under a name', async () => {
  await tab('Voice');
  await button('Voice profiles').click();
  await item('Save as a new profile').click();
  await page.getByRole('textbox', { name: 'Name' }).fill('Night');
  await page.keyboard.press('Enter');
  await button('Pop filter').click();
  await button('Night').click();
  await text('What you change now is saved in this profile.').waitFor();
  await item('Save as a new profile').click();
  await page.keyboard.press('Escape');
  await button('Pop filter').click();
  await button('De-esser').click();
  await button('Voice 2').click();
  await shoot('profiles');
  await item('Night').click();
  assert.deepEqual([await pressed('Pop filter'), await pressed('De-esser')], ['true', 'false']);

  await tab('Settings');
  await button('Add a hotkey').click();
  await button('Use the voice profile Voice 2').click();
  await page.keyboard.press('Control+Alt+KeyN');
  assert.deepEqual((await settings()).hotkeys.at(-1), { does: 'voice', id: 2, keys: 'Ctrl+Alt+KeyN' });
  await tab('Voice');
  await button('Night').click();
  await item('Delete this profile').click();
  await button('Voice profiles').waitFor();
  assert.deepEqual((await settings()).profiles.map(({ name }) => name), ['Voice 2']);
});

test('a key can open or close the mic', async () => {
  await tab('Voice');
  const key = page.locator('#pick-key');
  assert.ok(!await key.isVisible());
  await button('Push to talk').click();
  await text('Until then, others always hear you.').waitFor();
  await page.keyboard.press('Enter');
  await text('Pick another key, because this one can’t be used alone.').waitFor();
  await page.keyboard.press('v');
  await text('Hold V to talk, in every app at once.').waitFor();
  assert.deepEqual((await settings()).talk, { when: 'held', key: 'KeyV', holdMs: 200 });
  assert.deepEqual((await called('pause_hotkeys')).map(({ paused }) => paused), [true, false]);
  await text('Your mic is open').waitFor();
  await page.evaluate(() => { window.fake.levels.open = false; });
  await text('Your mic is closed').waitFor();
  await shoot('push-to-talk');
  await tab('Mixer');
  await page.locator('.strip').first().getByText('Hold V to talk').waitFor();

  // A button on the side of the mouse, which would go back a page otherwise.
  await tab('Voice');
  await key.click();
  await page.evaluate(() => document.body.dispatchEvent(new MouseEvent('mousedown', { button: 3, bubbles: true, cancelable: true })));
  await text('Hold Mouse button 4 to talk').waitFor();
  await button('Push to mute').click();
  await text('Hold Mouse button 4 to mute').waitFor();
  await button('Always').click();
  assert.ok(!await key.isVisible());
  // Escape keeps the old one.
  await button('Push to talk').click();
  await key.click();
  await page.keyboard.press('Escape');
  assert.equal((await settings()).talk.key, 'Mouse4');
});

test('the level of the mic is the one in Windows', async () => {
  await tab('Voice');
  const level = slider('Level of your mic');
  assert.equal(await level.inputValue(), '80');
  await text('Level of USB mic in Windows').waitFor();
  await level.fill('55');
  assert.deepEqual(await called('set_mic_level'), [{ level: 55 }]);
  await page.evaluate(() => { window.fake.refuse = 'Windows didn’t change it.'; });
  await level.fill('30');
  await text('Windows didn’t change it.').waitFor();
  await change((fake) => { fake.view.micLevel = null; });
  assert.ok(!await level.isVisible(), 'without a real mic there is none');
});

/** Shows what the recording of a test is up to. */
const trialIs = (state) => page.evaluate((state) => { window.fake.levels.trial = { effects: null, ...state }; }, state);

test('clear voice sets the effects, and can be undone', async () => {
  await tab('Voice');
  await button('Clear voice').click();
  await text('Talk now, the way you always do.').waitFor();
  assert.deepEqual(await called('try_out'), [{ mix: null, tune: true }]);
  const before = (await settings()).effects.main;
  const effects = { ...before, noise: { on: true, strength: 100, breaths: true }, comp: { ...before.comp, on: true, boostDb: 9 } };
  await trialIs({ state: 'playing', done: 0.2, verdict: 'good', effects: ['main', effects] });
  await text('Done. This is how others hear you now.').waitFor();
  assert.deepEqual((await settings()).effects.main, effects);
  await shoot('clear-voice');
  // What somebody changes while it plays is there to stay.
  await slider('Volume boost').fill('5');
  await page.waitForTimeout(150);
  assert.equal((await settings()).effects.main.comp.boostDb, 5);
  await button('Undo').click();
  assert.deepEqual((await settings()).effects.main, before);
  await page.locator('#trial').waitFor({ state: 'hidden' });
});

test('a mic that is too loud can be turned down', async () => {
  await tab('Voice');
  await button('Clear voice').click();
  await trialIs({ state: 'playing', done: 0.2, verdict: 'cracked' });
  await text('Your mic itself is too loud, so your voice cracks.').waitFor();
  await button('Turn my mic down').click();
  await text('Talk now, the way you always do.').waitFor();
  assert.deepEqual([(await called('turn_mic_down')).length, (await called('try_out')).length], [1, 2]);
  await button('Close').click();

  await change((fake) => { fake.warnings = [{ key: 'loud', kind: 'loud' }]; });
  await text('Turn it down here.').waitFor();
  await tab('Mixer');
  await page.locator('#notice').getByText('Your mic is too loud, so your voice cracks.').waitFor();
  await shoot('mic-too-loud');
  await button('Turn it down').click();
  await page.locator('#notice').waitFor({ state: 'hidden' });
});

test('your voice plays with and without the effects', async () => {
  await tab('Voice');
  await button('Before and after').click();
  assert.deepEqual(await called('try_out'), [{ mix: null, tune: false }]);
  await trialIs({ state: 'playing', done: 0.4, verdict: 'good' });
  await text('This is you, over and over.').waitFor();
  assert.equal(await pressed('With effects'), 'true');
  await button('Without').click();
  assert.equal(await pressed('Without'), 'true');
  assert.deepEqual(await called('play_plain'), [{ plain: true }]);
  await shoot('before-and-after');
  await button('Record again').click();
  await trialIs({ state: 'playing', done: 0.1, verdict: 'good' });
  await button('With effects').waitFor();
  assert.equal(await pressed('With effects'), 'true', 'it starts with them again');
  await page.keyboard.press('Escape');
  await page.locator('#trial').waitFor({ state: 'hidden' });
});

test('any sound can go down while you talk', async () => {
  await tab('Voice');
  const which = page.locator('#duck-channels');
  await button('Lower music when I talk').waitFor();
  await which.getByRole('button', { name: 'Music' }).click();
  await button('Lower other sound when I talk').waitFor();
  await which.getByRole('button', { name: 'Game' }).click();
  await button('Lower Game when I talk').waitFor();
  await which.getByRole('button', { name: 'Browser' }).click();
  await slider('Lower it to').fill('10');
  await button('Lower other sound when I talk').click();
  assert.deepEqual((await settings()).duck, { on: false, to: 10, channels: [1, 4] });
});

test('a mix can be tested before others hear it', async () => {
  const trial = (state) => page.evaluate((state) => { window.fake.levels.trial = { mix: 'stream', ...state }; }, state);
  await button('Test your stream').click();
  await text('This records 5 seconds of what viewers get.').waitFor();
  assert.deepEqual(await called('try_out'), [{ mix: 'stream', tune: false }]);
  await trial({ state: 'playing', done: 0.5 });
  await text('This is what viewers hear.').waitFor();
  await shoot('test');
  await trial({ state: 'finished', verdict: 'quiet' });
  await text('Turn up the faders for Stream.').waitFor();
  await button('Test again').click();
  await text('This records 5 seconds').waitFor();
  assert.equal((await called('try_out')).length, 2);
  await trial({ state: 'failed', reason: 'The cable is gone.' });
  await text('The cable is gone.').waitFor();
  await page.keyboard.press('Escape');
  await page.locator('#trial').waitFor({ state: 'hidden' });
  assert.equal((await called('stop_trial')).length, 1);

  // Without headphones, only the result can be told.
  await change((fake) => { fake.settings.outputs[0] = null; });
  await button('Test voice chat').click();
  await text('what your friends get').waitFor();
  await trial({ state: 'playing', done: 0.5 });
  await text('To hear it, choose your headphones under You in the mixer.').waitFor();
  assert.deepEqual((await called('try_out')).at(-1), { mix: 'voice', tune: false });
});

// What is wrong outside

test('a warning helps, and can be ignored', async () => {
  const notice = page.locator('#notice');
  assert.equal(await notice.isVisible(), false);
  await change((fake) => {
    fake.warnings = [{ key: 'echo nvidia 0 0', kind: 'echo', program: 'nvidia', channel: 0, output: 0, now: true }];
    fake.settings.live[0][0].on = true;
  });
  await text('Your voice is in your NVIDIA replays twice, because Hear myself is on.').waitFor();
  await page.getByRole('img', { name: 'Needs a change' }).waitFor();
  await shoot('warning');
  await button('Turn it off').click();
  assert.equal((await settings()).live[0][0].on, false);

  await change((fake) => { fake.warnings = [{ key: 'mic', kind: 'mic', device: 'b3r Mix Stream (2- b3r Mix Stream)', better: 'USB mic', useless: true }]; });
  await text('Windows gives apps “b3r Mix Stream” as the mic').waitFor();
  await change((fake) => { fake.refuse = 'Windows didn’t change it.'; });
  await button('Use your own mic').click();
  await text('Windows didn’t change it.').waitFor();
  await change((fake) => { fake.refuse = null; });
  await button('Use your own mic').click();
  await notice.waitFor({ state: 'hidden' });
  assert.deepEqual(await called('fix_default'), [{ playback: false }, { playback: false }]);

  await change((fake) => { fake.warnings = [{ key: 'app discord', kind: 'app', program: 'discord', uses: { state: 'wrong', device: 'USB mic' } }]; });
  await text('Discord uses “USB mic” as your mic, so friends don’t hear your mix.').waitFor();
  await button('Ignore').click();
  await notice.waitFor({ state: 'hidden' });
  assert.deepEqual((await settings()).ignored, ['app discord']);
});

test('every kind of warning has its own words', async () => {
  const app = (program, state, device) => ({ key: `app ${program}`, kind: 'app', program, uses: { state, device } });
  const echo = (program, channel, now) => ({ key: `echo ${program} ${channel} 2`, kind: 'echo', program, channel, output: 2, now });
  for (const [warning, words] of [
    [echo('discord', 2, true), 'Your friends hear themselves, because Chat is on under Friends.'],
    [echo('roblox', 1, false), 'Other Roblox players would hear themselves, because Game is on under Friends.'],
    [{ key: 'speakers', kind: 'speakers', device: 'b3r Mix Voice (b3r Mix Voice)' }, 'Windows plays new apps on “b3r Mix Voice”, where you can’t hear them.'],
    [app('voicemod', 'wrong', 'b3r Mix Voice (b3r Mix Voice)'), 'Voicemod listens to “b3r Mix Voice”. Choose your real mic there.'],
    [app('obs', 'wrong', 'USB mic'), 'OBS records “USB mic” instead of “b3r Mix Stream”.'],
    [app('obs', 'both', 'USB headset'), 'OBS also records “USB headset”, so viewers hear everything twice.'],
    [app('nvidia', 'wrong', 'b3r Mix Voice (b3r Mix Voice)'), 'Sounds for your friends are in your NVIDIA replays twice. Choose “b3r Mix Replay” as the mic there.'],
    [app('nvidia', 'wrong', 'USB mic'), 'NVIDIA records “USB mic” instead of “b3r Mix Replay”.'],
    [app('roblox', 'wrong', 'USB mic'), 'Roblox uses “USB mic” as your mic, so players don’t hear your mix.'],
    [app('teamspeak', 'wrong', 'USB mic'), 'TeamSpeak uses “USB mic” as your mic, so friends don’t hear your mix.'],
  ]) {
    await change((fake, warning) => { fake.warnings = [warning]; }, warning);
    await page.getByText(words, { exact: true }).waitFor();
  }
  await button('Show me how').click();
  await page.locator('#guide-teamspeak').or(text('What to choose in each app.')).first().waitFor();
});

test('the guide shows what to choose and what is wrong', async () => {
  await change((fake) => {
    const uses = { discord: { state: 'wrong', device: 'USB mic' }, roblox: { state: 'closed' }, teamspeak: { state: 'right', device: 'b3r Mix Voice' }, obs: { state: 'both', device: 'USB headset' }, nvidia: { state: 'nothing' } };
    Object.assign(fake.view.guide, {
      speakers: { device: 'b3r Mix Voice (2- b3r Mix Voice)', better: 'USB headset', useless: true },
      mic: { device: 'USB mic', better: null, useless: false },
      apps: Object.entries(uses).map(([program, uses]) => ({ program, uses })),
      echoes: [{ program: 'nvidia', channel: 0, output: 0, now: false }],
    });
    fake.settings.live[0][0].on = true;
  });
  await tab('Apps');
  const row = (program) => page.locator(`#guide-${program}`);
  const says = async (program, words) => assert.match(await row(program).textContent(), words);
  await shoot('apps');
  await says('discord', /Input device.*b3r Mix Voice.*Output device.*Headphones \(USB headset\).*Needs a change.*It uses “USB mic”/);
  await says('roblox', /Not open/);
  await says('teamspeak', /Capture Device.*b3r Mix Voice.*Set up right/);
  await says('obs', /Needs a change.*viewers hear everything twice/);
  // It isn't recording, so this is only what would happen.
  await says('nvidia', /Microphone.*b3r Mix Replay.*Not recording now.*Your voice would be in your NVIDIA replays twice/);
  await row('nvidia').getByRole('button', { name: 'Turn it off' }).click();
  assert.equal((await settings()).live[0][0].on, false);
  await row('windows').getByRole('button', { name: 'Use your headphones' }).click();
  await row('windows').getByText('Set up right').waitFor();
  assert.deepEqual(await called('fix_default'), [{ playback: true }]);
});

test('the guide starts with the apps on this PC', async () => {
  await tab('Apps');
  const rows = () => names('#guide th');
  assert.deepEqual(await rows(), ['NVIDIA replays', 'Discord', 'Roblox', 'OBS', 'Windows']);
  await change((fake) => { fake.settings.mics.main = { id: 'v', name: 'Microphone (Voicemod Virtual Audio Device (WDM))' }; });
  assert.deepEqual(await rows(), ['NVIDIA replays', 'Discord', 'Roblox', 'OBS', 'Windows', 'Voicemod']);
  await button('All apps').click();
  assert.deepEqual((await rows()).slice(-3), ['Another voice chat or game', 'Another streaming app', 'Another clip recorder']);
  await shoot('all-apps');
  await change((fake) => { fake.settings.uses.stream = false; });
  assert.ok(!(await rows()).includes('OBS'));
});

test('a mic that stops shows a way out', async () => {
  const lost = page.locator('#lost');
  await change((fake) => { fake.view.micLost = true; });
  await lost.getByText('Your main mic stopped, so nobody can hear you.').waitFor();
  await head('Mic').getByText('Not running').waitFor();
  await shoot('mic-stopped');
  await button('Use backup mic').click();
  assert.equal((await settings()).source, 'backup');
  assert.equal(await lost.isVisible(), false);

  await tab('Settings');
  await change((fake) => { fake.view.micLost = true; fake.view.hasSpareMic = false; });
  await lost.getByText('Your backup mic stopped').waitFor();
  await button('Choose another mic').click();
  assert.equal(await menu().getAttribute('aria-label'), 'Source for Mic');
});

// Settings

test('hotkeys can be changed and removed', async () => {
  await tab('Settings');
  await shoot('settings');
  const mic = page.getByRole('button', { name: /^Change shortcut for Mute Mic/ });
  const keys = async () => (await settings()).hotkeys[0].keys;
  await mic.click();
  await page.keyboard.press('k');
  await text('Add Ctrl, Alt or Shift').waitFor();
  await page.keyboard.press('Control+Shift+K');
  assert.equal(await keys(), 'Ctrl+Shift+KeyK');
  assert.equal(await mic.textContent(), 'Ctrl + Shift + K');

  await mic.click();
  assert.equal(await mic.textContent(), 'Press keys');
  await page.keyboard.press('Escape');
  assert.equal(await keys(), 'Ctrl+Shift+KeyK');
  assert.deepEqual((await called('pause_hotkeys')).at(-1), { paused: false });
  // Clicking elsewhere is like Escape.
  await mic.click();
  await page.locator('h1:visible').click();
  assert.equal(await mic.textContent(), 'Ctrl + Shift + K');

  await button('Remove the hotkey Mute Chat').click();
  assert.deepEqual((await settings()).hotkeys.map(({ does }) => does), ['mute', 'mic']);
});

test('hotkeys can be added for channels and presets', async () => {
  await tab('Settings');
  await button('Add a hotkey').click();
  assert.deepEqual(await names('#job-list button'), ['Mute Game', 'Mute Music', 'Mute Browser', 'Switch to Gaming', 'Switch to Streaming', 'Switch to Be Right Back']);
  await shoot('add-hotkey');
  await button('Cancel').click();
  await button('Add a hotkey').click();
  await button('Switch to Gaming').click();
  await page.keyboard.press('Control+Alt+V');
  assert.deepEqual((await settings()).hotkeys.at(-1), { does: 'preset', id: 1, keys: 'Ctrl+Alt+KeyV' });
  // Both say so.
  await text('“Mute Mic” uses these keys too.').waitFor();
  await text('“Switch to Gaming” uses these keys too.').waitFor();

  await button('Add a hotkey').click();
  await button('Mute Game').click();
  await page.keyboard.press('Escape');
  assert.equal((await settings()).hotkeys.length, 4, 'nothing is added without keys');
  assert.equal(await text('Mute Game').isVisible(), false);
  await change((fake) => { fake.view.takenHotkeys = [{ does: 'mic' }]; });
  await text('Another app uses these keys. Pick different ones.').waitFor();
});

test('what isn’t used stays out of the way', async () => {
  await tab('Settings');
  await button('Streaming').click();
  await button('Saving clips and replays').click();
  await text('b3r Mix Voice', { exact: true }).waitFor();
  await tab('Mixer');
  await shoot('friends-only');
  assert.equal(await button('Mic to your stream').isVisible(), false);
  assert.equal(await head('Replay mic').isVisible(), false);
  assert.equal(await button('Mic to voice chat').isVisible(), true);
  await tab('Settings');
  await button('Talking with friends').click();
  await text('None, because you turned off all three uses above.').waitFor();
  assert.deepEqual((await settings()).uses, { stream: false, voice: false, replay: false });
});

test('b3r Mix asks once whether it goes on without its window', async () => {
  const close = () => page.evaluate(() => window.fake.tell('closing'));
  const dialog = (state = 'visible') => page.getByRole('dialog', { name: 'Keep b3r Mix running?' }).waitFor({ state });
  await close();
  await dialog();
  await shoot('closing');
  await page.keyboard.press('Escape');
  await dialog('hidden');
  assert.deepEqual((await settings()).background, { stay: null, start: false }, 'no answer yet');

  await close();
  await button('Keep it running').click();
  await page.waitForFunction(() => window.fake.calls.filter(([name]) => name === 'answer_closing').length === 2);
  assert.deepEqual((await settings()).background, { stay: true, start: true });

  await open();
  await close();
  await button('Also start it with Windows').click();
  await button('Keep it running').click();
  await dialog('hidden');
  assert.deepEqual((await settings()).background, { stay: true, start: false });
  await close();
  await button('Quit').click();
  await dialog('hidden');
  assert.deepEqual((await settings()).background, { stay: false, start: false });
  assert.deepEqual(await called('answer_closing'), [{ answer: 'stay' }, { answer: 'quit' }]);
});

test('the settings say what happens without the window', async () => {
  await tab('Settings');
  await shoot('settings');
  assert.equal(await pressed('Keep running when I close the window'), 'false');
  await button('Keep running when I close the window').click();
  await button('Start with Windows').click();
  assert.deepEqual((await settings()).background, { stay: true, start: true });
  await change((fake) => { fake.view.startBlocked = true; });
  await text('You turned this off in Windows.').waitFor();

  await button('Play a sound for the hotkey').click();
  await button('Top left').click();
  assert.deepEqual((await settings()).sign, { on: true, corner: 'topLeft', sound: false });
  await button('Show when I’m muted').click();
  assert.equal(await button('Top left').isVisible(), false);
});

test('updates wait until you say so', async () => {
  await change((fake) => { fake.view.update = { state: 'ready', version: '1.0.1' }; });
  await text('b3r Mix 1.0.1 is ready. Your sound stops for a few seconds while it installs.').waitFor();
  await shoot('update');
  await button('Later').click();
  assert.equal(await page.locator('#notice').isVisible(), false);
  // It stays within reach.
  await page.getByRole('img', { name: 'Update ready' }).waitFor();
  await tab('Settings');
  await text('Version 1.0.1 is ready.').waitFor();
  await page.evaluate(() => { window.fake.refuse = 'The update didn’t start.'; });
  await button('Update now').click();
  await text('The update didn’t start.').waitFor();

  await change((fake) => { fake.view.update = { state: 'failed', reason: 'There’s no internet.' }; });
  await text('You have version 1.0. There’s no internet.').waitFor();
  await button('Look now').click();
  await text('Version 1.0.1 is ready.').waitFor();
});

test('an update tells what is new, once', async () => {
  const updated = (fake) => {
    fake.updated = true;
    fake.view.version = '1.10.0';
    fake.news = '# 1.10.0\n\nBetter sound.\n\n- **Loud:** It’s louder.\n- Less noise\n\n# 1.9.0\r\n\r\n- Older news\r\n\r\n# 1.0.3\n\nThe first one.\n';
  };
  assert.equal(await page.locator('#news').isVisible(), false);
  await open(updated);
  const shown = page.locator('#news');
  await shown.waitFor();
  // Whoever skipped a version sees both.
  assert.deepEqual(await names('#news h3'), ['Version 1.10', 'Version 1.9']);
  assert.deepEqual(await names('#news li'), ['Loud: It’s louder.', 'Less noise', 'Older news']);
  assert.deepEqual(await names('#news strong'), ['Loud:']);
  await button('Got it').click();
  await shown.waitFor({ state: 'hidden' });
  await page.reload();
  await head('Mic').waitFor();
  assert.equal(await shown.isVisible(), false);

  await tab('Settings');
  await button('What’s new').click();
  assert.deepEqual(await names('#news h3'), ['Version 1.10', 'Version 1.9', 'Version 1.0.3']);
  await page.keyboard.press('Escape');
  await shown.waitFor({ state: 'hidden' });

  // The next one isn't here yet, but its page is.
  await change((fake) => { fake.view.update = { state: 'ready', version: '1.11.0' }; });
  await button('What’s new in 1.11').click();
  await tab('Mixer');
  await button('What’s new').click();
  assert.equal((await called('show_release')).length, 2);
});

test('the first start has no news', async () => {
  await open((fake) => { fake.updated = true; fake.settings.ready = false; });
  await text('What will you use b3r Mix for?').waitFor();
  assert.equal(await page.locator('#news').isVisible(), false);
  assert.equal(await page.evaluate(() => localStorage.getItem('news')), '1.0.0');
});

test('a problem report can be saved', async () => {
  await tab('Settings');
  await page.evaluate(() => { window.fake.refuse = 'There is no room on your desktop.'; });
  await button('Save a problem report').click();
  await text('There is no room on your desktop.').waitFor();
  await page.evaluate(() => { window.fake.refuse = null; });
  await button('Save a problem report').click();
  await text('Saved on your desktop as “b3r Mix report.txt”.').waitFor();
  await button('Ask your question on the page of b3r Mix').click();
  await button('Licences of its parts').click();
  assert.deepEqual([await called('get_help'), await called('show_licences')], [[null], [null]]);
  await tab('Mixer');
  await tab('Settings');
  await button('Save a problem report').waitFor();
});

// Cables and the first start

test('missing and old cables show a way out', async () => {
  const notice = page.locator('#notice');
  await change((fake) => { fake.view.cables.replay = 'missing'; fake.settings.outputs[3] = null; });
  await notice.getByText('“b3r Mix Replay” isn’t there yet, so clip recorders can’t get your voice.').waitFor();
  await page.evaluate(() => { window.fake.refuse = 'Windows needs your permission for this. Nothing was changed.'; });
  await button('Add the cable').click();
  await notice.getByText('Nothing was changed').waitFor();
  await page.evaluate(() => { window.fake.refuse = null; });
  await button('Add the cable').click();
  // The app still has to choose it.
  await page.locator('#guide-nvidia').waitFor();
  assert.equal((await settings()).outputs[3].name, 'b3r Mix Replay (b3r Mix Replay)');

  await change((fake) => { fake.view.cables.voice = 'outdated'; });
  await tab('Settings');
  await text('Your cables need an update').waitFor();
  await button('Update the cables').click();
  await text('b3r Mix Voice, b3r Mix Stream and b3r Mix Replay').waitFor();

  // Nobody needs a cable that something else was chosen for.
  await change((fake) => { fake.view.cables.stream = 'missing'; fake.settings.outputs[1] = { id: 'x', name: 'Line 1 (Virtual Audio Cable)' }; });
  assert.equal(await page.locator('#fix-cables').isVisible(), false);
});

/** Nothing is set up, and there are no cables. */
const first = ({ settings, view }) => {
  settings.ready = false;
  settings.mics.backup = null;
  settings.hotkeys.pop();
  settings.outputs.splice(1, 3, null, null, null);
  view.hasSpareMic = false;
  view.cables = { steam: true, stream: 'missing', voice: 'missing', replay: 'missing' };
};

test('the first start asks for what it needs', async () => {
  await open(first);
  const next = () => page.locator('#next').click();
  await text('What will you use b3r Mix for?').waitFor();
  await shoot('setup-1');
  for (const use of ['Talking with friends', 'Streaming', 'Saving clips and replays']) await button(use).click();
  assert.equal(await button('Next').isDisabled(), true);
  await text('Choose at least one.').waitFor();
  for (const use of ['Talking with friends', 'Saving clips and replays']) await button(use).click();
  await next();

  await text('Choose your headphones and mic').waitFor();
  assert.deepEqual(await names('.picks button'), ['Headphones (USB headset)', 'Speakers (Realtek Audio)', 'Microphone (USB mic)', 'Microphone (Headset mic)', 'Microphone (Voicemod Virtual Audio Device (WDM))']);
  await shoot('setup-2');
  await button('Speakers (Realtek Audio)').click();
  await button('Microphone (Voicemod Virtual Audio Device (WDM))').click();
  await text('Good. In Voicemod itself, choose your real mic.').waitFor();
  await next();

  await text('Windows asks for permission once.').waitFor();
  assert.deepEqual(await names('.cable .strong'), ['b3r Mix Voice', 'b3r Mix Replay']);
  await shoot('setup-3');
  await button('Do this later').waitFor();
  await page.evaluate(() => { window.fake.refuse = 'Windows needs your permission for this. Nothing was changed.'; });
  await button('Add the cables').click();
  await text('Nothing was changed').waitFor();
  await page.evaluate(() => { window.fake.refuse = null; });
  await button('Add the cables').click();
  await text('The cables are ready.').waitFor();
  assert.equal(await button('Add the cables').isVisible(), false);
  await next();

  await text('Which sounds do you want to control?').waitFor();
  await shoot('setup-4');
  assert.deepEqual(await names('.tiles .strong'), ['Game', 'Chat', 'Music', 'Browser', 'VLC', 'Roblox']);
  assert.equal(await page.locator('.tiles button', { hasText: 'Game' }).isDisabled(), true, 'new apps need a channel');
  await page.locator('.tiles button', { hasText: 'VLC' }).click();
  await page.locator('.tiles button', { hasText: 'Browser' }).click();
  await next();

  await text('Choose the cables in your apps').waitFor();
  await shoot('setup-5');
  assert.deepEqual(await names('.todo .strong'), ['NVIDIA replays', 'Discord', 'Roblox', 'Windows', 'Voicemod']);
  await button('Open the mixer').click();
  assert.deepEqual(await channels(), ['Mic', 'Game', 'Chat', 'Music', 'VLC']);
  assert.equal(await page.locator('.notice:visible').count(), 0);
  const { ready, uses, outputs, mics } = await settings();
  assert.deepEqual([ready, uses.stream, outputs[0].name, outputs[1], mics.main.name], [true, false, 'Speakers (Realtek Audio)', null, 'Microphone (Voicemod Virtual Audio Device (WDM))']);
});

test('the first start can go back, be skipped and opened again', async () => {
  await open(first);
  assert.equal(await page.locator('#step-list button').nth(2).isDisabled(), true, 'one step after the other');
  await button('Next').click();
  await button('Back').click();
  await text('What will you use b3r Mix for?').waitFor();
  await button('Skip setup').click();
  assert.equal((await settings()).ready, true);
  // The cables are still missing.
  await text('Your cables aren’t there yet, so other apps can’t get your mixes.').waitFor();

  await tab('Settings');
  await button('Go through setup again').click();
  await button('Channels').click();
  await text('Which sounds do you want to control?').waitFor();
  await button('Close setup').click();
  assert.equal(await page.locator('#settings').isVisible(), true, 'back to where it was opened');
});

test('without Steam it says what is missing', async () => {
  await open(`(fake) => { (${first})(fake); fake.view.cables.steam = false; fake.settings.ready = true; }`);
  await button('Show me how').click();
  await text('The cables need Steam, and it isn’t on this PC.').waitFor();
  await shoot('no-steam');
  assert.equal(await button('Add the cables').isVisible(), false);
  await button('Get Steam').click();
  assert.equal((await called('get_steam')).length, 1);
  await page.evaluate(() => { window.fake.view.cables.steam = true; });
  await button('Look again').click();
  await button('Add the cables').waitFor();
});

test('names from devices and apps are never treated as page code', async () => {
  await open(({ settings, view, programs }) => {
    const name = '<img src=x onerror="window.hacked = true">';
    view.devices.recording = view.devices.playback = [{ id: name, name, isDefault: true }];
    view.devices.apps = [{ exe: `${name}.exe`, name, playsOn: [name], listensTo: [] }];
    view.guide.names = { mic: name, headphones: name, stream: name, voice: name, replay: name };
    view.guide.speakers = { device: name, better: name };
    settings.channels[0] = { id: 1, name, from: { kind: 'app', exe: `${name}.exe`, name } };
    settings.presets[0].name = name;
    settings.mics.main = settings.outputs[1] = { id: name, name };
    programs.push(name);
  });
  await page.getByRole('button', { name: /^<img/ }).first().click();
  for (const which of ['Mic', 'Stream']) await head(which).click();
  await button('Add a channel').click();
  for (const name of ['Voice', 'Apps', 'Settings']) await tab(name);
  await button('Go through setup again').click();
  for (let step = 0; step < 4; step += 1) await page.locator('#next').click();
  assert.equal(await page.locator('img[src=x]').count(), 0);
  assert.equal(await page.evaluate(() => window.hacked), undefined);
});
