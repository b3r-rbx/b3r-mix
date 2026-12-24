// Runs the finished app on a real Windows PC with real sound.
//
// Needs the app, the `probe` example, and a build machine that was set up with
// prepare-live-test.ps1. It plays tones as if they were a
// game, and listens to what b3r Mix sends out. Don't run it on your own PC, because
// it deletes the saved settings.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { copyFile, mkdir, readdir, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { after, before, beforeEach, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { promisify } from 'node:util';
import { chromium } from 'playwright-core';

const run = promisify(execFile);
// Where prepare-live-test.ps1 makes the app's window listen.
const PORT = 9333;
const target = join(process.cwd(), 'target/release');
const APP = join(target, 'b3r-mix.exe');
const PROBE = join(target, 'examples/probe.exe');
const temp = join(process.env.RUNNER_TEMP ?? process.env.TEMP, 'b3r-live');
const TONE = join(temp, 'fake-game.exe');
const SETTINGS = join(process.env.APPDATA, 'com.b3r.mix', 'settings.json');
const shots = process.env.SCREENSHOTS;

const VOLUMES = join(process.env.APPDATA, 'com.b3r.mix', 'volumes.json');
const INSTALLERS = join(target, 'bundle/nsis');

let app, browser, page, tone, headphones, usual;

const probe = async (...args) => JSON.parse((await run(PROBE, args.map(String))).stdout);
/** What OBS or Discord gets out of its cable. */
const hear = async (cable, ...hz) => {
  const { recording } = await probe('list');
  return probe('listen', 'recording', recording.find(({ name }) => name.startsWith(cable)).name, 4, ...hz);
};
const volume = async (exe) => (await probe('volume', exe)).volumes[0];
const defaults = async () => {
  const { recording, playback } = await probe('list');
  return [recording, playback].map((devices) => devices.find(({ isDefault }) => isDefault)?.name);
};
const about = (value, wanted) => assert.ok(Math.abs(value - wanted) < wanted * 0.05, `${value} is not about ${wanted}`);
const button = (name) => page.getByRole('button', { name, exact: true });
const choose = async (label, text) => {
  const select = page.getByLabel(label).and(page.locator('select'));
  const option = select.locator('option', { hasText: text }).first();
  await option.waitFor({ state: 'attached', timeout: 15_000 });
  await select.selectOption(await option.getAttribute('value'));
};
const shoot = async (name) => { if (shots) await page.screenshot({ path: join(shots, `${name}.png`) }); };

async function open() {
  app = spawn(APP, { stdio: 'inherit' });
  for (let tries = 0; ; tries++) {
    try {
      browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
      break;
    } catch (error) {
      if (tries > 60) throw error;
      await sleep(500);
    }
  }
  page = browser.contexts()[0].pages()[0] ?? await browser.contexts()[0].waitForEvent('page');
  await button('Sound setup').waitFor({ timeout: 30_000 });
}

async function close(...force) {
  await browser?.close().catch(() => {});
  // Asks the window to close, as its X button does.
  await run('taskkill', ['/im', 'b3r-mix.exe', ...force]).catch(() => {});
  for (let tries = 0; app && app.exitCode === null && tries < 40; tries++) await sleep(250);
  if (app) assert.notEqual(app.exitCode ?? app.signalCode, null, 'the app closes');
}

before(async () => {
  await rm(SETTINGS, { force: true });
  await mkdir(temp, { recursive: true });
  await copyFile(PROBE, TONE);
  // This machine has no real headphones, so another virtual cable plays that part.
  const { playback } = await probe('list');
  headphones = playback.find(({ name }) => /VB-Audio Virtual Cable/.test(name) && !/16/.test(name)).name;
  usual = await defaults();
  tone = spawn(TONE, ['tone', headphones, '700', '0.2', '900'], { stdio: 'inherit' });
  await sleep(1000);
  await open();
});
after(async () => {
  tone?.kill();
  await close();
});

// One failed test shouldn't break the others.
beforeEach(async () => {
  if (app.exitCode !== null || app.signalCode !== null) await open();
  await sleep(500);
  if (await page.locator('#setup').isVisible()) await button('Done').click();
  if (await button('Undo changes').isVisible()) await button('Undo changes').click();
  if (await button('Unmute Game everywhere').isVisible()) await button('Unmute Game everywhere').click();
  await button('Voicemod').click();
  await sleep(1000);
});

test('hears a game without any setup', async () => {
  await sleep(2000);
  const { inputs } = await page.evaluate(() => window.__TAURI__.core.invoke('meters'));
  about(inputs[2], 0.2);
});

test('one button adds the cables', async () => {
  await button('Sound setup').click();
  await button('Add the cables').click();
  await page.getByText('Now choose “b3r Mix Discord”').waitFor({ timeout: 60_000 });
  await sleep(2000);
  assert.match(await page.locator('.choice', { hasText: 'Stream mix' }).textContent(), /Connected/);
  assert.match(await page.locator('.choice', { hasText: 'Discord mix' }).textContent(), /Connected/);
  await shoot('live-setup');
  await button('Done').click();
  await shoot('live-mixer');
  assert.deepEqual(await defaults(), usual, 'the default devices stay the same');
  const { recording } = await probe('list');
  const added = recording.map(({ name }) => name).filter((name) => !name.includes('VB-Audio')).sort();
  assert.equal(added.length, 2, `only the two cables are new: ${added}`);
  assert.match(added[0], /^b3r Mix Discord \((\d- )?b3r Mix Discord\)$/);
  assert.match(added[1], /^b3r Mix Stream \((\d- )?b3r Mix Stream\)$/);

  // Pressing it again, as an update does, keeps the devices that OBS and Discord know.
  const ids = () => probe('list').then((list) => list.recording.map(({ id }) => id).sort());
  const before = await ids();
  await run(APP, ['--add-cables']);
  assert.deepEqual(await ids(), before);
  assert.deepEqual(await defaults(), usual);
});

test('OBS gets the game, without gaps', async () => {
  const heard = await hear('b3r Mix Stream', 700);
  // Volume 60 on the stream.
  about(heard[700], 0.2 * 0.36);
  assert.ok(heard.broken <= 1, `${heard.broken} breaks in 4 seconds`);
  console.log(`b3r Mix noise: ${heard.noiseDb} dB`);
  const discord = await hear('b3r Mix Discord', 700);
  assert.ok(discord[700] < 0.001, 'the game is off for Discord');
});

test('the headphones column sets how loud the game plays, and OBS hears no difference', async () => {
  about(await volume('fake-game.exe'), 0.64);
  const heard = hear('b3r Mix Stream', 700);
  await sleep(1500);
  await button('Game to Your headphones').click();
  const change = await heard;
  console.log(`b3r Mix while turning the game off in the headphones: ${JSON.stringify(change)}`);
  about(change[700], 0.2 * 0.36);
  // Windows doesn't say when exactly it changes a volume, which can cost up to 3 dB.
  assert.ok(change.peak < 0.2 * 0.36 * 1.41, `peak ${change.peak}`);
  assert.ok(await volume('fake-game.exe') < 0.001);

  const quiet = await hear('b3r Mix Stream', 700);
  about(quiet[700], 0.2 * 0.36);
  console.log(`b3r Mix noise with the game off in the headphones: ${quiet.noiseDb} dB`);
  assert.ok(quiet.noiseDb < -30, `${quiet.noiseDb} dB`);
  await button('Undo changes').click();
  await sleep(1000);
  about(await volume('fake-game.exe'), 0.64);
});

test('a second game is heard as soon as it opens', async () => {
  const other = join(temp, 'fake-second.exe');
  await copyFile(PROBE, other);
  const second = spawn(other, ['tone', headphones, '1100', '0.1', '30'], { stdio: 'inherit' });
  await sleep(2000);
  const heard = await hear('b3r Mix Stream', 700, 1100);
  second.kill();
  about(heard[700], 0.2 * 0.36);
  about(heard[1100], 0.1 * 0.36);
  assert.ok(heard.peak < 0.3 * 0.36 * 1.5, `peak ${heard.peak}`);
});

test('friends hear the mic through the Discord cable', async () => {
  // The recording end of the pretend headphones is the pretend mic.
  await button('Sound setup').click();
  await choose(/^Backup mic/, 'CABLE Output');
  await button('Done').click();
  await button('Backup mic').click();
  await button('Noise removal').click();
  await sleep(3000);
  const heard = await hear('b3r Mix Discord', 700);
  // The game plays at 0.64 here, and the mic is at volume 90.
  about(heard[700], 0.2 * 0.64 * 0.81);
  assert.ok(heard.broken <= 1, `${heard.broken} breaks in 4 seconds`);
  await button('Voicemod').click();
  await button('Undo changes').click();
});

test('adds little delay', async () => {
  const beeper = join(temp, 'fake-beeper.exe');
  await copyFile(PROBE, beeper);
  const beeps = spawn(beeper, ['beep', headphones, '40'], { stdio: 'inherit' });
  await sleep(1500);
  await button('Sound setup').click();
  await choose(/^Music/, 'Fake-beeper');
  await button('Done').click();
  // The steady tone would hide the beeps.
  await button('Mute Game everywhere').click();
  await page.getByRole('slider', { name: 'Music volume in Stream' }).fill('100');
  await page.getByRole('slider', { name: 'Music volume in Your headphones' }).fill('100');
  await sleep(4000);
  // What you hear, and what OBS hears.
  const { recording } = await probe('list');
  const [you, obs] = ['CABLE Output', 'b3r Mix Stream'].map((start) => recording.find(({ name }) => name.startsWith(start)).name);
  const { ms, beeps: count } = await probe('delay', 'recording', you, 'recording', obs, 8);
  console.log(`b3r Mix: OBS hears it ${ms} ms after you do (${count} beeps)`);
  beeps.kill();
  await button('Unmute Game everywhere').click();
  await button('Undo changes').click();
  assert.ok(ms < 90);
});

test('a block switches the sound off', async () => {
  await button('Game to Stream').click();
  await sleep(500);
  assert.ok((await hear('b3r Mix Stream', 700))[700] < 0.001);
  await button('Undo changes').click();
});

test('a global hotkey works from outside the app', async () => {
  await run('powershell', ['-NoProfile', '-Command', "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('^%m')"]);
  await button('Unmute Mic everywhere').waitFor({ timeout: 5000 });
});

test('closing gives apps their own volume back, and opening brings everything back', async () => {
  await sleep(1000);
  await close();
  about(await volume('fake-game.exe'), 1);
  await assert.rejects(readFile(VOLUMES), 'nothing is left to put back');
  const saved = JSON.parse(await readFile(SETTINGS, 'utf8'));
  assert.equal(saved.muted[0], true);
  await open();
  await button('Unmute Mic everywhere').waitFor();
  await sleep(3000);
  about(await volume('fake-game.exe'), 0.64);
  about((await hear('b3r Mix Stream', 700))[700], 0.2 * 0.36);
});

test('even a crash loses no volume', async () => {
  await close('/f');
  about(await volume('fake-game.exe'), 0.64);
  await open();
  await sleep(2000);
  await close();
  about(await volume('fake-game.exe'), 1);
  await open();
  await sleep(2000);
});

test('uses little of the processor', async () => {
  const seconds = async () => Number((await run('powershell', ['-NoProfile', '-Command', '(Get-Process b3r-mix).CPU'])).stdout);
  const start = await seconds();
  await sleep(5000);
  const share = (await seconds() - start) / 5;
  console.log(`b3r Mix used ${(share * 100).toFixed(1)}% of one core`);
  assert.ok(share > 0 && share < 0.25);
});

test('installs, and uninstalling leaves nothing behind', async () => {
  await close();
  const [installer] = await readdir(INSTALLERS);
  await run(join(INSTALLERS, installer), ['/S']);
  const folder = join(process.env.LOCALAPPDATA, 'b3r Mix');
  // The installed copy is open while it gets removed.
  const installed = spawn(join(folder, 'b3r-mix.exe'), { stdio: 'ignore' });
  await sleep(6000);
  about(await volume('fake-game.exe'), 0.64);

  await run(join(folder, 'uninstall.exe'), ['/S']);
  // It goes on by itself after the first program ends.
  const cables = async () => (await probe('list')).recording.filter(({ name }) => /b3r Mix|Steam/.test(name));
  for (let tries = 0; tries < 60 && ((await cables()).length || existsSync(join(folder, 'b3r-mix.exe'))); tries++) await sleep(1000);
  assert.deepEqual(await cables(), []);
  assert.ok(!existsSync(join(folder, 'b3r-mix.exe')));
  assert.notEqual(installed.exitCode, null);
  about(await volume('fake-game.exe'), 1);
  app = null;
});
