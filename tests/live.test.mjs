// Runs the finished app on a real Windows PC with real sound.
//
// Needs the app, the `probe` example, and a build machine that was set up with
// prepare-live-test.ps1. It plays tones as if they were a
// game, and listens to what b3r Mix sends out. Don't run it on your own PC, because
// it deletes the saved settings.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { copyFile, mkdir, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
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

let app, browser, page, tone, cable;

const probe = async (...args) => JSON.parse((await run(PROBE, args.map(String))).stdout);
/** Only what b3r Mix itself plays, without the tone that plays beside it. */
const hear = (hz) => probe('listen', 'app', 'b3r-mix.exe', 4, hz);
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

async function close() {
  await browser?.close().catch(() => {});
  // Asks the window to close, as its X button does.
  await run('taskkill', ['/im', 'b3r-mix.exe']).catch(() => {});
  for (let tries = 0; app && app.exitCode === null && tries < 40; tries++) await sleep(250);
  assert.notEqual(app?.exitCode, null, 'the app closes');
}

before(async () => {
  await rm(SETTINGS, { force: true });
  await mkdir(temp, { recursive: true });
  await copyFile(PROBE, TONE);
  const { playback } = await probe('list');
  cable = playback.find(({ name }) => /VB-Audio Virtual Cable/.test(name) && !/16/.test(name)).name;
  tone = spawn(TONE, ['tone', cable, '700', '0.2', '600'], { stdio: 'inherit' });
  await open();
});
after(async () => {
  tone?.kill();
  await close();
});

test('hears a recording device', async () => {
  await button('Sound setup').click();
  await choose(/^Game/, 'CABLE Output');
  await sleep(3000);
  assert.match(await page.locator('.choice', { hasText: 'The game' }).textContent(), /Connected/);
  const { inputs } = await page.evaluate(() => window.__TAURI__.core.invoke('meters'));
  about(inputs[2], 0.2);
});

test('hears one app and sends it to the stream, without gaps', async () => {
  await choose(/^Game/, 'Fake-game');
  await choose(/^Stream mix/, cable);
  await sleep(3000);
  assert.match(await page.locator('.choice', { hasText: 'Stream mix' }).textContent(), /Connected/);
  await shoot('live-setup');
  await button('Done').click();
  await shoot('live-mixer');
  const heard = await hear(700);
  // Volume 60 on the stream.
  about(heard[700], 0.2 * 0.36);
  assert.ok(heard.broken <= 1, `${heard.broken} breaks in 4 seconds`);
});

test('adds little delay', async () => {
  const beeper = join(temp, 'fake-beeper.exe');
  await copyFile(PROBE, beeper);
  const beeps = spawn(beeper, ['beep', cable, '30'], { stdio: 'inherit' });
  await sleep(1500);
  await button('Sound setup').click();
  await choose(/^Music/, 'Fake-beeper');
  await button('Done').click();
  // The steady tone would hide the beeps.
  await button('Mute Game everywhere').click();
  await page.getByRole('slider', { name: 'Music volume in Stream' }).fill('100');
  await sleep(4000);
  const { ms } = await probe('delay', 'app', 'fake-beeper.exe', 'app', 'b3r-mix.exe', 8);
  console.log(`b3r Mix adds ${ms} ms`);
  beeps.kill();
  await button('Unmute Game everywhere').click();
  await button('Undo changes').click();
  assert.ok(ms < 90);
});

test('a block switches the sound off', async () => {
  await button('Game to Stream').click();
  await sleep(300);
  assert.ok((await hear(700))[700] < 0.001);
  await button('Undo changes').click();
});

test('a global hotkey works from outside the app', async () => {
  await run('powershell', ['-NoProfile', '-Command', "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('^%m')"]);
  await button('Unmute Mic everywhere').waitFor({ timeout: 5000 });
});

test('everything is still there after a restart', async () => {
  await sleep(1000);
  await close();
  const saved = JSON.parse(await readFile(SETTINGS, 'utf8'));
  assert.equal(saved.muted[0], true);
  await open();
  await button('Unmute Mic everywhere').waitFor();
  await sleep(3000);
  about((await hear(700))[700], 0.2 * 0.36);
});

test('uses little of the processor', async () => {
  const seconds = async () => Number((await run('powershell', ['-NoProfile', '-Command', '(Get-Process b3r-mix).CPU'])).stdout);
  const start = await seconds();
  await sleep(5000);
  const share = (await seconds() - start) / 5;
  console.log(`b3r Mix used ${(share * 100).toFixed(1)}% of one core`);
  assert.ok(share < 0.25);
});
