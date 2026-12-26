// Runs the finished app on a real Windows PC with real sound.
//
// Needs the app, the `probe` example, and a build machine that was set up with
// prepare-live-test.ps1. It plays tones as if they were a game, and listens to what b3r Mix
// sends out. Don't run it on your own PC, because it deletes the saved settings.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { copyFile, mkdir, readdir, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { after, afterEach, before, beforeEach, test } from 'node:test';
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
const VOLUMES = join(process.env.APPDATA, 'com.b3r.mix', 'volumes.json');
const INSTALLERS = join(target, 'bundle/nsis');
const shots = process.env.SCREENSHOTS;

let app, browser, page, tone, headphones, mic, usual;

const probe = async (...args) => JSON.parse((await run(PROBE, args.map(String))).stdout);
/** The full name of what an app can record from. */
const recordable = async (start) => (await probe('list')).recording.find(({ name }) => name.startsWith(start)).name;
/** What OBS or Discord gets out of its cable. */
const hear = async (cable, ...hz) => probe('listen', 'recording', await recordable(cable), 4, ...hz);
const volume = async (exe) => (await probe('volume', exe)).volumes[0];
const meters = () => page.evaluate(() => window.__TAURI__.core.invoke('meters'));
/** Starts the probe under the name of another app. */
const pretend = async (name, ...args) => {
  const exe = join(temp, name);
  await copyFile(PROBE, exe);
  return spawn(exe, args.map(String), { stdio: ['ignore', 'ignore', 'inherit'] });
};
const defaults = async () => {
  const { recording, playback } = await probe('list');
  return [recording, playback].map((devices) => devices.find(({ isDefault }) => isDefault)?.name);
};
const about = (value, wanted) => assert.ok(Math.abs(value - wanted) < wanted * 0.05, `${value} is not about ${wanted}`);
const button = (name) => page.getByRole('button', { name, exact: true });
const slider = (name) => page.getByRole('slider', { name, exact: true });
const text = (words) => page.getByText(words);
const tab = (name) => page.locator('#rail').getByRole('button', { name }).click();
const head = (channel) => page.getByRole('button', { name: new RegExp(`^${channel} uses `) });
const item = (name) => page.locator('.menu').getByRole('button', { name, exact: true });
/** Chooses an app or a device from the list of a channel or an output. */
const choose = async (what, name) => {
  await head(what).click();
  await item(name).click();
};
const turn = async (name, on) => { if (await button(name).getAttribute('aria-pressed') !== String(on)) await button(name).click(); };
/** Changes something that the screen doesn't offer. */
const act = (action) => page.evaluate(async (action) => (await import('/state.js')).act(action), action);
/** What the window knows about it. Asking b3r Mix itself would take that from the window. */
const status = () => page.evaluate(async () => (await import('/state.js')).view.status);
/** Waits until something is the way it should be. */
const until = async (what, isRight, seconds = 15) => {
  for (let tries = 0; !await isRight(); tries++) {
    assert.ok(tries < seconds * 4, `${what} takes too long`);
    await sleep(250);
  }
};
const shoot = async (name) => { if (shots) await page.screenshot({ path: join(shots, `${name}.png`) }); };

async function open() {
  app = spawn(APP, { stdio: 'inherit' });
  await findWindow();
}

/** Opens the window of the one that runs without it. */
async function showWindow() {
  spawn(APP, { stdio: 'ignore' });
  await findWindow();
}

async function findWindow() {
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
  page.setDefaultTimeout(15_000);
  await page.locator('h1:visible').waitFor({ timeout: 30_000 });
}

async function close(...force) {
  if (force.length) await run('taskkill', ['/im', 'b3r-mix.exe', ...force]);
  // It's gone before it could answer.
  else await page?.evaluate(() => window.__TAURI__.core.invoke('answer_closing', { answer: 'quit' })).catch(() => {});
  await browser?.close().catch(() => {});
  for (let tries = 0; app && app.exitCode === null && tries < 40; tries++) await sleep(250);
  if (app) assert.notEqual(app.exitCode ?? app.signalCode, null, 'the app closes');
}

before(async () => {
  await rm(SETTINGS, { force: true });
  await mkdir(temp, { recursive: true });
  await copyFile(PROBE, TONE);
  // This machine has no real headphones and no mic, so another virtual cable plays both parts.
  const { playback } = await probe('list');
  headphones = playback.find(({ name }) => /VB-Audio Virtual Cable/.test(name) && !/16/.test(name)).name;
  mic = await recordable('CABLE Output');
  usual = await defaults();
  tone = spawn(TONE, ['tone', headphones, '700', '0.2', '900'], { stdio: 'inherit' });
  await sleep(1000);
  await open();
});
after(async () => {
  tone?.kill();
  try {
    await close();
  } finally {
    // The tests don't end before it does.
    app?.kill();
  }
});

// One failed test shouldn't break the others.
beforeEach(async () => {
  if (app.exitCode !== null || app.signalCode !== null) await open();
  else if (!browser.isConnected()) await showWindow();
  await sleep(500);
  if (await page.locator('#trial').isVisible()) await page.keyboard.press('Escape');
  if (await page.locator('.menu').count()) await page.keyboard.press('Escape');
  if (await page.locator('#setup').isVisible()) return;
  await tab('Mixer');
  await act({ type: 'setTalk', talk: { when: 'always', key: '', holdMs: 200 } });
  for (const name of ['Undo changes', 'Unmute Game everywhere', 'Main mic']) if (await button(name).isVisible()) await button(name).click();
  await sleep(1000);
});

// Nobody else saw what went wrong.
afterEach(async (t) => {
  if (!t.passed) console.log(`The window showed: ${await page.locator('body').innerText().catch(String)}`);
});

test('the first start sets everything up', async () => {
  await text('What will you use b3r Mix for?').waitFor();
  // Until it's done, b3r Mix leaves all apps alone.
  await sleep(1500);
  assert.equal((await meters()).inputs[2], 0);
  assert.equal(await volume('fake-game.exe'), 1);
  const next = () => page.locator('#next').click();
  await next();
  await button(headphones).waitFor();
  await button(mic).waitFor();
  await next();
  await button('Add the cables').click();
  await text('The cables are ready.').waitFor({ timeout: 60_000 });
  await shoot('live-cables');
  await next();
  const channels = await page.locator('.tiles button[aria-pressed=true] .strong').allTextContents();
  assert.deepEqual(channels, ['Game', 'Browser'], 'no channels for apps that aren’t here');
  await shoot('live-channels');
  await next();
  await page.locator('.todo', { hasText: 'Windows' }).waitFor();
  await button('Open the mixer').click();
  await head('Game').waitFor();

  await sleep(2000);
  await shoot('live-mixer');
  about((await meters()).inputs[2], 0.2);
  about(await volume('fake-game.exe'), 0.64);
  assert.deepEqual((await status()).outputs.map(({ state }) => state), ['off', 'running', 'running', 'running']);
  assert.deepEqual(await defaults(), usual, 'the default devices stay the same');
  const { recording } = await probe('list');
  const added = recording.map(({ name }) => name).filter((name) => !name.includes('VB-Audio')).sort();
  assert.equal(added.length, 3, `only the three cables are new: ${added}`);
  for (const [n, name] of ['b3r Mix Replay', 'b3r Mix Stream', 'b3r Mix Voice'].entries()) {
    assert.match(added[n], new RegExp(`^${name} \\((\\d- )?${name}\\)$`));
  }
});

test('adding a cable leaves the ones that other apps use alone', async () => {
  const ids = () => probe('list').then((list) => list.recording.map(({ id }) => id).sort());
  const all = await ids();
  await run(APP, ['--add-cables']);
  assert.deepEqual(await ids(), all);

  // Version 0.3 had no cable for replays.
  await close();
  await run('pnputil', ['/remove-device', 'ROOT\\B3RMIXREPLAY\\0000']);
  await sleep(2000);
  const before = await ids();
  assert.equal(before.length, all.length - 1);
  const friend = await pretend('Discord.exe', 'listen', 'recording', await recordable('b3r Mix Voice'), 90, 700);
  await open();
  await text('“b3r Mix Replay” isn’t there yet').waitFor();
  await shoot('live-new-cable');
  await button('Add the cable').click();
  await page.locator('#guide-discord').getByText('Set up right').waitFor({ timeout: 60_000 });
  const after = await ids();
  assert.deepEqual(before.filter((id) => !after.includes(id)), [], 'the others are still the same devices');
  assert.equal(after.length, all.length);
  assert.deepEqual(await defaults(), usual);
  await until('the new cable', async () => (await status()).outputs[3].state === 'running');
  assert.equal(friend.exitCode, null, 'nobody was cut off');
  friend.kill();
});

test('OBS gets the game, without gaps', async () => {
  const heard = await hear('b3r Mix Stream', 700);
  // Volume 60 on the stream.
  about(heard[700], 0.2 * 0.36);
  assert.ok(heard.broken <= 1, `${heard.broken} breaks in 4 seconds`);
  console.log(`b3r Mix hiss: ${heard.hissDb} dB`);
  assert.ok(heard.hissDb < -70, `${heard.hissDb} dB`);
  const voice = await hear('b3r Mix Voice', 700);
  assert.ok(voice[700] < 0.001, 'the game is off for friends');
});

test('the fader for you sets how loud the game plays, and OBS hears no difference', async () => {
  about(await volume('fake-game.exe'), 0.64);
  const heard = hear('b3r Mix Stream', 700);
  await sleep(1500);
  await button('Game to your headphones').click();
  const change = await heard;
  console.log(`b3r Mix while turning the game off in the headphones: ${JSON.stringify(change)}`);
  about(change[700], 0.2 * 0.36);
  // Windows doesn't say when exactly it changes a volume, which can cost up to 3 dB.
  assert.ok(change.peak < 0.2 * 0.36 * 1.41, `peak ${change.peak}`);
  assert.ok(await volume('fake-game.exe') < 0.001);

  const quiet = await hear('b3r Mix Stream', 700);
  about(quiet[700], 0.2 * 0.36);
  console.log(`b3r Mix hiss with the game off in the headphones: ${quiet.hissDb} dB`);
  assert.ok(quiet.hissDb < -70, `${quiet.hissDb} dB`);
  await button('Undo changes').click();
  await sleep(1000);
  about(await volume('fake-game.exe'), 0.64);
});

test('a second game is heard as soon as it opens', async () => {
  const second = await pretend('fake-second.exe', 'tone', headphones, 1100, 0.1, 30);
  await sleep(2000);
  const heard = await hear('b3r Mix Stream', 700, 1100);
  second.kill();
  about(heard[700], 0.2 * 0.36);
  about(heard[1100], 0.1 * 0.36);
  assert.ok(heard.peak < 0.3 * 0.36 * 1.5, `peak ${heard.peak}`);
});

test('the browser has its own channel', async () => {
  const video = await pretend('chrome.exe', 'tone', headphones, 900, 0.2, 30);
  await sleep(2500);
  const { inputs } = await meters();
  about(inputs[2], 0.2);
  about(inputs[5], 0.2);
  await slider('Browser volume in your stream').fill('30');
  const heard = await hear('b3r Mix Stream', 700, 900);
  about(heard[700], 0.2 * 0.36);
  about(heard[900], 0.2 * 0.09);
  video.kill();
});

test('any app can get a channel, and lose it again', async () => {
  const apps = [await pretend('Discord.exe', 'tone', headphones, 900, 0.2, 60), await pretend('Spotify.exe', 'tone', headphones, 1100, 0.1, 60)];
  for (const [name, channel] of [['Discord', 'Chat'], ['Spotify', 'Music']]) {
    await button('Add a channel').click();
    await item(name).click();
    await head(channel).waitFor();
  }
  await shoot('live-new-channels');
  // Only you hear a new one, until you want it.
  await button('Music to your stream').click();
  await slider('Music volume in your stream').fill('50');
  await sleep(2500);
  about(await volume('Discord.exe'), 0.64);
  const { inputs } = await meters();
  for (const [n, peak] of [[2, 0.2], [3, 0.2], [4, 0.1]]) about(inputs[n], peak);
  let heard = await hear('b3r Mix Stream', 700, 900, 1100);
  about(heard[700], 0.2 * 0.36);
  assert.ok(heard[900] < 0.001, `${heard[900]}`);
  about(heard[1100], 0.1 * 0.25);

  await head('Chat').click();
  await button('Remove the channel Chat').click();
  await text('Chat is removed. Its sound now comes in through Game.').waitFor();
  await sleep(1500);
  heard = await hear('b3r Mix Stream', 700, 900);
  about(heard[900], 0.2 * 0.36);
  await button('Bring it back').click();
  await sleep(1500);
  heard = await hear('b3r Mix Stream', 700, 900);
  about(heard[700], 0.2 * 0.36);
  assert.ok(heard[900] < 0.001, `${heard[900]}`);
  apps.forEach((one) => one.kill());
});

test('recorders keep their volume, so replays sound right', async () => {
  // NVIDIA's is known by its name, and others by what they do.
  const names = ['nvcontainer.exe', 'recorder.exe'];
  const recorders = [];
  for (const name of names) recorders.push(await pretend(name, 'listen', 'playback', headphones, 20, 700));
  await slider('Game volume in your headphones').fill('30');
  await sleep(6000);
  about(await volume('fake-game.exe'), 0.09);
  for (const name of names) assert.equal(await volume(name), 1, name);
  recorders.forEach((recorder) => recorder.kill());
});

test('an app that was muted in Windows for a while comes back', async () => {
  const third = await pretend('fake-third.exe', 'tone', headphones, 1100, 0.1, 40);
  await sleep(2500);
  await run(PROBE, ['mute', 'fake-third.exe', 'on']);
  await sleep(4000);
  await run(PROBE, ['mute', 'fake-third.exe', 'off']);
  await sleep(1000);
  about((await hear('b3r Mix Stream', 700, 1100))[1100], 0.1 * 0.36);
  about(await volume('fake-third.exe'), 0.64);
  third.kill();
});

test('the test button plays what viewers get', async () => {
  // Here a cable has to do, which b3r Mix wouldn't choose by itself.
  await choose('You', headphones);
  await until('playing to the headphones', async () => (await status()).outputs[0].state === 'running');
  await button('Test your stream').click();
  await text('This is what viewers hear.').waitFor();
  await shoot('live-test');
  await sleep(700);
  // The recording plays at the volume it has on the stream, and the game steps back.
  about(await volume('fake-game.exe'), 0.64 * 0.06);
  const heard = await probe('listen', 'recording', mic, 3, 700);
  assert.ok(Math.abs(heard[700] - 0.2 * 0.36) < 0.2 * 0.64 * 0.06 * 1.3, `${heard[700]}`);
  await text('That worked, and the volume is good.').waitFor();
  await sleep(1000);
  about(await volume('fake-game.exe'), 0.64);
  await page.keyboard.press('Escape');
  await choose('You', 'Nothing');
});

test('the guide sees which mic an app uses', async () => {
  const wrong = await pretend('Discord.exe', 'listen', 'recording', mic, 60, 700);
  await text(`Discord uses “${mic}” as your mic, so friends don’t hear your mix.`).waitFor();
  await button('Show me how').click();
  await button('All apps').click();
  const row = page.locator('#guide-discord');
  await row.getByText(`It uses “${mic}”.`).waitFor();
  await shoot('live-guide');
  wrong.kill();
  await row.getByText('Not open').waitFor();
  const right = await pretend('Discord.exe', 'listen', 'recording', await recordable('b3r Mix Voice'), 60, 700);
  await row.getByText('Set up right').waitFor();
  right.kill();
  await row.getByText('Not open').waitFor();
});

test('friends hear the mic through the voice cable', async () => {
  await head('Mic').click();
  await page.locator('.menu-group', { hasText: 'Backup mic' }).getByRole('button', { name: mic }).click();
  await button('Backup mic').click();
  await tab('Voice');
  await turn('Noise removal', false);
  await sleep(3000);
  await shoot('live-voice');
  const heard = await hear('b3r Mix Voice', 700);
  // The game plays at 0.64 here, and the mic is at volume 90.
  about(heard[700], 0.2 * 0.64 * 0.81);
  assert.ok(heard.broken <= 1, `${heard.broken} breaks in 4 seconds`);
});

test('the effects leave the soundboard of Voicemod alone', async () => {
  // What plays in these headphones is in this mic too, and so it is with Voicemod's sounds.
  const { id } = (await probe('list')).recording.find(({ name }) => name === mic);
  await act({ type: 'setMic', mic: 'main', device: { id, name: 'Microphone (Voicemod Virtual Audio Device (WDM))' } });
  await tab('Voice');
  const skip = 'Skip Voicemod’s soundboard', effects = ['Noise removal', 'Gate', 'EQ'];
  await slider('Strength').fill('100');
  await slider('Opens at').fill('-10');
  await slider('1000 Hz').fill('-12');
  // Sounds of 50 ms, so far apart that each has to be noticed anew.
  const sounds = await pretend('VoicemodV3.exe', 'beep', headphones, 90, 0.8);
  const lengths = async () => probe('lengths', 'recording', await recordable('b3r Mix Voice'), 6, 1000, 0.2);
  for (const name of effects) await turn(name, true);
  await text('Voicemod plays a sound, so the effects pause.').waitFor();
  await shoot('live-soundboard');
  await sleep(1000);
  const skipped = await lengths();
  await turn(skip, false);
  await sleep(1000);
  const changed = await lengths();
  await turn(skip, true);
  sounds.kill();
  await sleep(1500);
  const after = await hear('b3r Mix Voice', 700);
  console.log(`b3r Mix with sounds from Voicemod: ${JSON.stringify({ skipped, changed, after })}`);
  await act({ type: 'setMic', mic: 'main', device: null });
  for (const name of effects) await turn(name, false);

  assert.ok(skipped.length > 4 && skipped.every((ms) => ms > 45), 'all of them come out whole');
  assert.ok(changed.every((ms) => ms < 10), 'the effects would have changed them');
  assert.ok(after[700] < 0.001, 'the gate is back afterwards');
});

/** Makes the cable that stands in for a mic look like a real one. */
const useRealMic = async (name = 'Microphone (USB mic)') => {
  const { id } = (await probe('list')).recording.find(({ name }) => name === mic);
  await act({ type: 'setMic', mic: 'main', device: { id, name } });
};
const view = () => page.evaluate(async () => (await import('/state.js')).view);

test('a key opens the mic in every app at once', async () => {
  await button('Backup mic').click();
  await tab('Voice');
  await turn('Noise removal', false);
  await button('Push to talk').click();
  await page.locator('#pick-key:focus', { hasText: 'Press a key' }).waitFor();
  await page.keyboard.press('F8');
  await text('Hold F8 to talk').waitFor();
  await text('Your mic is closed').waitFor();
  const closed = await hear('b3r Mix Voice', 700);
  // Held down from outside of the app, as in a game.
  const finger = hold(9, F8);
  await text('Your mic is open').waitFor();
  await shoot('live-push-to-talk');
  const held = await hear('b3r Mix Voice', 700);
  await text('Your mic is closed').waitFor();
  const after = await hear('b3r Mix Voice', 700);
  await finger;
  await button('Always').click();
  console.log(`b3r Mix with push to talk: ${JSON.stringify({ closed: closed[700], held: held[700], after: after[700] })}`);
  assert.ok(closed[700] < 0.001 && after[700] < 0.001);
  about(held[700], 0.2 * 0.64 * 0.81);
  assert.ok(held.broken <= 1, `${held.broken} breaks in 4 seconds`);
});

test('the level of the mic changes in Windows', async () => {
  await useRealMic();
  await tab('Voice');
  const level = slider('Level of your mic');
  await until('the level', async () => await level.inputValue() === '100');
  await sleep(1000);
  const before = (await meters()).inputs[0];
  await level.fill('50');
  await until('the change', async () => (await view()).micLevel === 50);
  await sleep(1500);
  await meters();
  await sleep(500);
  const half = (await meters()).inputs[0];
  await level.fill('100');
  console.log(`b3r Mix with the mic at 100 and at 50: ${before} and ${half}`);
  about(before, 0.2 * 0.64);
  assert.ok(half < before * 0.7 && half > 0.001);
  await act({ type: 'setMic', mic: 'main', device: null });
});

test('a mic that is too loud is noticed, and can be turned down', async () => {
  await useRealMic();
  await tab('Mixer');
  await sleep(6000);
  assert.ok(!await text('so your voice cracks').isVisible(), 'a normal one is fine');
  // Muting the game leaves Voicemod alone, so this is all there is to hear.
  const loud = await pretend('VoicemodV3.exe', 'tone', headphones, 300, 3, 60);
  await button('Mute Game everywhere').click();
  await text('Your mic is too loud, so your voice cracks.').waitFor();
  await shoot('live-too-loud');
  await button('Turn it down').click();
  await until('the change', async () => (await view()).micLevel < 95);
  const { micLevel } = await view();
  loud.kill();
  await tab('Voice');
  await slider('Level of your mic').fill('100');
  await tab('Mixer');
  await button('Unmute Game everywhere').click();
  await until('the end of the warning', async () => !await text('so your voice cracks').isVisible());
  console.log(`b3r Mix turned the mic down to ${micLevel}`);
  await act({ type: 'setMic', mic: 'main', device: null });
});

test('clear voice sets the effects, and the recording plays with and without them', async () => {
  // Like a voice changer, or its tones would count as noise.
  await useRealMic('Microphone (Clownfish)');
  await choose('You', headphones);
  await until('playing to the headphones', async () => (await status()).outputs[0].state === 'running');
  const effects = async () => (await view()).settings.effects.main;
  await tab('Voice');
  await turn('Noise removal', false);
  const before = await effects();
  const voice = await pretend('fake-voice.exe', 'beep', headphones, 60, 0.3);
  await button('Clear voice').click();
  await text('Done. This is how others hear you now.').waitFor();
  await until('the new effects', async () => {
    const { eq, comp, auto, ess } = await effects();
    return [eq, comp, auto, ess].every(({ on }) => on);
  });
  await shoot('live-clear-voice');
  const { comp, auto } = await effects();
  await button('Undo').click();
  await until('the old effects', async () => JSON.stringify(await effects()) === JSON.stringify(before));

  await button('Before and after').click();
  await text('This is you, over and over.').waitFor();
  voice.kill();
  await turn('EQ', true);
  await button('Natural').click();
  await slider('1000 Hz').fill('-12');
  await sleep(1500);
  const after = await probe('listen', 'recording', mic, 5, 1000);
  await button('Without').click();
  await sleep(1000);
  const plain = await probe('listen', 'recording', mic, 5, 1000);
  await shoot('live-before-and-after');
  await page.keyboard.press('Escape');
  console.log(`b3r Mix plays the recording: ${JSON.stringify({ after, plain })}, set by Clear voice: ${JSON.stringify({ comp, auto })}`);
  // 12 dB is four times.
  assert.ok(plain[1000] > 3 * after[1000], `${plain[1000]} and ${after[1000]}`);
  await act({ type: 'setEffects', mic: 'main', effects: before });
  await act({ type: 'setMic', mic: 'main', device: null });
  await tab('Mixer');
  await choose('You', 'Nothing');
});

test('noise removal leaves only the voice', async () => {
  await useRealMic();
  await tab('Voice');
  await slider('Strength').fill('0');
  await turn('Noise removal', true);
  await sleep(1000);
  // At 0% it does all of its work, and what comes out is still the tone.
  const tone = await hear('b3r Mix Voice', 700);
  const share = await work();

  // Words from Windows, in a room with noise.
  const words = join(temp, 'words.wav');
  await powershell(`Add-Type -AssemblyName System.Speech
    $format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000, 'Sixteen', 'Mono')
    $speech = New-Object System.Speech.Synthesis.SpeechSynthesizer
    $speech.SetOutputToWaveFile('${words}', $format)
    $speech.Speak('One, two, three.')
    $speech.Dispose()`);
  await tab('Mixer');
  await button('Mute Game everywhere').click();
  // Voicemod isn't muted along with the game.
  const talker = await pretend('VoicemodV3.exe', 'say', headphones, words, 0.02, 60);
  await sleep(4000);
  const before = await hear('b3r Mix Voice');
  await tab('Voice');
  await slider('Strength').fill('100');
  await sleep(4000);
  const after = await hear('b3r Mix Voice');
  await shoot('live-noise');
  talker.kill();
  await turn('Noise removal', false);
  await tab('Mixer');
  await button('Unmute Game everywhere').click();
  await act({ type: 'setMic', mic: 'main', device: null });
  console.log(`b3r Mix removes noise: ${JSON.stringify({ before, after, tone })}, with ${(share * 100).toFixed(1)}% of one core`);
  assert.ok(tone.broken <= 1, `${tone.broken} breaks in 4 seconds`);
  assert.ok(share < 0.5);
  assert.ok(after.hissDb < before.hissDb - 25, 'the noise is gone');
  assert.ok(after.peak > before.peak * 0.6, 'the words are not');
});

test('replays have every sound exactly once, even with music for friends', async () => {
  const hz = { voice: 500, game: 700, friend: 900, music: 1100, video: 1300 };
  // Nobody listens to the stream now, so its cable can stand in for a voice changer's mic.
  await choose('Stream', 'Nothing');
  const { recording, playback } = await probe('list');
  const [changer, cable] = [recording, playback].map((all) => all.find(({ name }) => name.startsWith('b3r Mix Stream')));
  await act({ type: 'setMic', mic: 'main', device: { id: changer.id, name: changer.name } });
  const playing = [
    await pretend('VoicemodV3.exe', 'tone', cable.name, hz.voice, 0.1, 90),
    await pretend('Discord.exe', 'tone', headphones, hz.friend, 0.2, 90),
    await pretend('Spotify.exe', 'tone', headphones, hz.music, 0.2, 90),
    await pretend('chrome.exe', 'tone', headphones, hz.video, 0.2, 90),
  ];
  await button('Music to voice chat').click();
  await slider('Music volume in voice chat').fill('50');
  await tab('Voice');
  await turn('Compressor', true);

  // With this mic, NVIDIA would have the music twice.
  await tab('Mixer');
  const wrong = await pretend('nvcontainer.exe', 'listen', 'recording', await recordable('b3r Mix Voice'), 60, 700);
  await text('Sounds for your friends are in your NVIDIA replays twice.').waitFor();
  await shoot('live-replay-mic');
  await button('Show me how').click();
  await button('All apps').click();
  wrong.kill();
  const row = page.locator('#guide-nvidia');
  await row.getByText('Not open').waitFor();

  // It records everything you hear, and one mic.
  const nvidia = async (...from) => JSON.parse((await run(join(temp, 'nvcontainer.exe'), ['listen', ...from, '8', ...Object.values(hz).map(String)])).stdout);
  const both = Promise.all([nvidia('playback', headphones), nvidia('recording', await recordable('b3r Mix Replay'))]);
  await row.getByText('Set up right').waitFor({ timeout: 8000 });
  const [desktop, voice] = await both;
  const friends = await hear('b3r Mix Voice', ...Object.values(hz));
  playing.forEach((one) => one.kill());
  console.log(`b3r Mix: a replay has ${JSON.stringify({ desktop, voice })}, and friends hear ${JSON.stringify(friends)}`);
  const sounds = (heard) => Object.keys(hz).filter((name) => heard[hz[name]] > 0.004);
  assert.deepEqual(sounds(desktop), ['game', 'friend', 'music', 'video']);
  assert.deepEqual(sounds(voice), ['voice']);
  assert.deepEqual(sounds(friends), ['voice', 'music']);
  // The compressor changed it, for both.
  about(voice[hz.voice], friends[hz.voice]);
  assert.ok(Math.abs(voice[hz.voice] - 0.1 * 0.81) > 0.005, `${voice[hz.voice]}`);

  await act({ type: 'setMic', mic: 'main', device: null });
  await tab('Mixer');
  await choose('Stream', 'b3r Mix Stream');
});

test('adds little delay', async () => {
  const beeps = await pretend('fake-beeper.exe', 'beep', headphones, 60, 0.5);
  await choose('Music', 'Fake-beeper');
  // The steady tone would hide the beeps.
  await button('Mute Game everywhere').click();
  await button('Music to your stream').click();
  await slider('Music volume in your stream').fill('100');
  await slider('Music volume in your headphones').fill('100');
  await sleep(4000);
  // The mic is where your headphones end, so it has what you hear.
  const obs = await probe('delay', 'recording', mic, 'recording', await recordable('b3r Mix Stream'), 8);
  console.log(`b3r Mix: OBS hears it ${obs.ms} ms after you do (${obs.beeps} beeps)`);
  await button('Backup mic').click();
  await sleep(2500);
  const friends = await probe('delay', 'recording', mic, 'recording', await recordable('b3r Mix Voice'), 8);
  console.log(`b3r Mix: friends hear the mic ${friends.ms} ms later (${friends.beeps} beeps)`);
  beeps.kill();
  assert.ok(obs.ms < 90 && friends.ms < 90, `${obs.ms} and ${friends.ms} ms`);
});

test('a button switches the sound off', async () => {
  await button('Game to your stream').click();
  await sleep(500);
  assert.ok((await hear('b3r Mix Stream', 700))[700] < 0.001);
});

test('hotkeys work from outside the app', async () => {
  await press(CTRL, ALT, V);
  await button('Unmute Mic everywhere').waitFor();

  await tab('Settings');
  await button('Add a hotkey').click();
  await button('Switch to Gaming').click();
  await page.keyboard.press('Control+Alt+G');
  await page.getByRole('button', { name: 'Change shortcut for Switch to Gaming, now Ctrl + Alt + G' }).waitFor();
  await tab('Mixer');
  await press(CTRL, ALT, G);
  await page.locator('#presets button[aria-pressed=true]', { hasText: 'Gaming' }).waitFor();
  await button('Streaming').click();
});

test('closing gives apps their own volume back, and opening brings everything back', async () => {
  if (await button('Mute Mic everywhere').isVisible()) await button('Mute Mic everywhere').click();
  await sleep(1000);
  await close();
  about(await volume('fake-game.exe'), 1);
  await assert.rejects(readFile(VOLUMES), 'nothing is left to put back');
  const saved = JSON.parse(await readFile(SETTINGS, 'utf8'));
  assert.deepEqual(saved.muted, [0]);
  await open();
  await button('Unmute Mic everywhere').waitFor();
  await sleep(3000);
  about(await volume('fake-game.exe'), 0.64);
  about((await hear('b3r Mix Stream', 700))[700], 0.2 * 0.36);
});

const F8 = 0x77, CTRL = 0x11, ALT = 0x12, G = 0x47, V = 0x56;
/** Holds keys down that Windows gives to whoever claimed them, as in a game. */
const hold = (seconds, ...keys) => run(PROBE, ['hold', ...keys, seconds].map(String));
const press = (...keys) => hold(0.1, ...keys);
const powershell = async (script) => (await run('powershell', ['-NoProfile', '-Command', script])).stdout.trim();
/** The same as the X button. */
const closeWindow = async () => assert.equal(await powershell('(Get-Process b3r-mix).CloseMainWindow()'), 'True');
const RUN = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run';
/** What Windows runs when it starts, if b3r Mix is a part of that. */
const startsWith = () => run('reg', ['query', RUN, '/v', 'b3r Mix']).then(({ stdout }) => stdout, () => '');
const FIND_SIGN = `
  $w = Add-Type -Name Sign -Namespace Test -PassThru -MemberDefinition '
    [StructLayout(LayoutKind.Sequential)] public struct Box { public int L, T, R, B; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string type, string name);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out Box box);
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr w, int which);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr w);
    [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr w, IntPtr from);
    [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr to, int x, int y, int width, int height, IntPtr from, int left, int top, int how);'
  $w = $w | Where-Object Name -eq Sign
  $sign = $w::FindWindow('b3r Mix sign', 'b3r Mix sign')
  $box = New-Object Test.Sign+Box; [void]$w::GetWindowRect($sign, [ref]$box)`;
/** The sign as Windows has it: whether it's there, where, and if it's on top and lets clicks through. */
const findSign = async () => JSON.parse(await powershell(`${FIND_SIGN}
  $look = $w::GetWindowLong($sign, -20)
  Add-Type -AssemblyName System.Windows.Forms; $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  @{ visible = $w::IsWindowVisible($sign); box = @($box.L, $box.T, $box.R, $box.B); screen = @($screen.Width, $screen.Height); above = [bool]($look -band 8); through = [bool]($look -band 32); front = ($sign -eq $w::GetForegroundWindow()) } | ConvertTo-Json -Compress`));
/** The colors of the sign on the real screen: how many points are mostly red, and mostly green. */
const colorsOfSign = async (name) => JSON.parse(await powershell(`${FIND_SIGN}
  Add-Type -AssemblyName System.Drawing
  $size = $box.R - $box.L; $picture = New-Object Drawing.Bitmap $size, $size, ([Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $paint = [Drawing.Graphics]::FromImage($picture); $to = $paint.GetHdc(); $from = $w::GetDC([IntPtr]::Zero)
  # SRCCOPY and CAPTUREBLT, which takes see-through windows along.
  [void]$w::BitBlt($to, 0, 0, $size, $size, $from, $box.L, $box.T, 0x40CC0020)
  [void]$w::ReleaseDC([IntPtr]::Zero, $from); $paint.ReleaseHdc($to)
  $red = 0; $green = 0
  foreach ($x in 0..($size - 1)) { foreach ($y in 0..($size - 1)) { $c = $picture.GetPixel($x, $y); if ($c.R -gt $c.G + 60) { $red++ }; if ($c.G -gt $c.R + 60) { $green++ } } }
  ${shots ? `$picture.Save('${shots}\\${name}.png')` : ''}
  @{ red = $red; green = $green } | ConvertTo-Json -Compress`));

test('it keeps running without its window, if you want that', async () => {
  // Whoever closes it from outside doesn't get the sign instead.
  if (await button('Mute Mic everywhere').isVisible()) await button('Mute Mic everywhere').click();
  await until('the sign', async () => (await findSign()).visible);
  await closeWindow();
  await text('Keep b3r Mix running?').waitFor();
  await shoot('live-closing');
  await page.keyboard.press('Escape');
  await text('Keep b3r Mix running?').waitFor({ state: 'hidden' });
  await closeWindow();
  await text('Keep b3r Mix running?').waitFor();
  const before = await memory();
  const gone = new Promise((resolve) => { browser.on('disconnected', resolve); });
  await button('Keep it running').click();
  await gone;
  await sleep(3000);
  assert.equal(app.exitCode, null, 'it still runs');
  assert.match(await startsWith(), /b3r-mix\.exe" --background/);
  about((await hear('b3r Mix Stream', 700))[700], 0.2 * 0.36);
  about(await volume('fake-game.exe'), 0.64);
  assert.ok((await findSign()).visible, 'the sign stays');
  console.log(`b3r Mix takes ${before} MB with its window, and ${await memory()} MB without it`);
  console.log(`b3r Mix used ${(await work() * 100).toFixed(1)}% of one core without its window`);

  // Opening it again shows the one that runs.
  const second = spawn(APP, { stdio: 'ignore' });
  await findWindow();
  await head('Game').waitFor();
  await until('the second one', () => second.exitCode === 0);
  assert.equal(app.exitCode, null);
  // Now that it knows the answer, it doesn't ask again.
  const closed = new Promise((resolve) => { browser.on('disconnected', resolve); });
  await closeWindow();
  await closed;
  await showWindow();
});
/** What b3r Mix and the browser inside of its window take up. */
const memory = async () => Math.round(Number(await powershell(`
  $all = Get-CimInstance Win32_Process; $ids = @((Get-Process b3r-mix).Id)
  do { $before = $ids.Count; $ids = @($all | Where-Object { $ids -contains $_.ProcessId -or $ids -contains $_.ParentProcessId } | ForEach-Object ProcessId) } while ($ids.Count -gt $before)
  (Get-Process -Id $ids | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB`)));

test('Windows can start it without its window', async () => {
  await close();
  app = spawn(APP, ['--background'], { stdio: 'inherit' });
  await sleep(5000);
  await assert.rejects(fetch(`http://127.0.0.1:${PORT}/json`), 'there is no window');
  about((await hear('b3r Mix Stream', 700))[700], 0.2 * 0.36);
  // Another start of Windows' kind shows nothing either.
  await run(APP, ['--background']);
  await sleep(2000);
  await assert.rejects(fetch(`http://127.0.0.1:${PORT}/json`));

  await showWindow();
  await tab('Settings');
  await shoot('live-background');
  await button('Start with Windows').click();
  await until('Windows', async () => !await startsWith());
});

test('a sign and a sound say whether others hear you', async () => {
  await choose('You', headphones);
  await until('playing to the headphones', async () => (await status()).outputs[0].state === 'running');
  // The steady tone would hide the sound.
  await button('Game to your headphones').click();
  if (await button('Unmute Mic everywhere').isVisible()) await button('Unmute Mic everywhere').click();
  await sleep(2500);
  assert.equal((await findSign()).visible, false);

  // Listening to what a device plays starts with more than a second of silence.
  const down = probe('listen', 'playback', headphones, 5, 440, 660);
  await sleep(2500);
  await press(CTRL, ALT, V);
  const heard = await down;
  const sign = await findSign();
  const closed = await colorsOfSign('live-sign-muted');
  console.log(`b3r Mix when muted: ${JSON.stringify({ heard, sign, closed })}`);
  assert.ok(sign.visible && sign.above && sign.through && !sign.front, 'on top, and never in the way');
  const [left, top, right, bottom] = sign.box, [width, height] = sign.screen;
  assert.ok(left > width / 2 && right <= width && top > height / 2 && bottom <= height, 'lower right');
  assert.ok(closed.red > 60 && closed.green === 0, 'a red mic');
  assert.ok(heard[440] > 0.0005 && heard[660] > 0.0005, 'two notes');
  await act({ type: 'setSign', sign: { on: true, corner: 'topLeft', sound: false } });
  await sleep(1000);
  const moved = (await findSign()).box;
  assert.ok(moved[0] < width / 2 && moved[1] < height / 2, `upper left: ${moved}`);

  // Without the sound, and never for others.
  const quiet = Promise.all([probe('listen', 'playback', headphones, 5, 440, 660), hear('b3r Mix Voice', 440, 660)]);
  await sleep(2500);
  await press(CTRL, ALT, V);
  for (const heard of await quiet) assert.ok(heard[440] < 0.0002 && heard[660] < 0.0002, JSON.stringify(heard));
  await sleep(1500);
  assert.equal((await findSign()).visible, false, 'an open mic is nothing special');
  await act({ type: 'setSign', sign: { on: true, corner: 'bottomRight', sound: true } });
  await choose('You', 'Nothing');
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

/** How much of one core it needs. */
const work = async () => {
  const seconds = async () => Number(await powershell('(Get-Process b3r-mix).CPU'));
  const start = await seconds();
  await sleep(5000);
  return (await seconds() - start) / 5;
};
test('uses little of the processor', async () => {
  const share = await work();
  console.log(`b3r Mix used ${(share * 100).toFixed(1)}% of one core`);
  assert.ok(share > 0 && share < 0.25);
});

test('looks for updates, and saves a report', async () => {
  await tab('Settings');
  // What GitHub says depends on whether there was a release already.
  await page.locator('#update-text').getByText(/newest version|is ready|can’t be found right now/).waitFor({ timeout: 60_000 });
  await button('What’s new').click();
  await page.locator('#news h3').first().waitFor();
  await shoot('live-news');
  await button('Got it').click();
  await button('Save a problem report').click();
  await text('Saved on your desktop as “b3r Mix report.txt”.').waitFor();
  await shoot('live-settings');
  const report = await readFile(join(process.env.USERPROFILE, 'Desktop/b3r Mix report.txt'), 'utf8');
  for (const part of ['Version ', headphones, 'fake-game.exe plays on', 'b3r Mix Voice (', '"presets"']) assert.ok(report.includes(part), `${part} is missing in ${report}`);
});

test('installs, updates, and uninstalling leaves nothing behind', async () => {
  await act({ type: 'setBackground', background: { stay: true, start: true } });
  await close();
  app = null;
  const installer = join(INSTALLERS, (await readdir(INSTALLERS))[0]);
  const folder = join(process.env.LOCALAPPDATA, 'b3r Mix');
  const cables = async () => (await probe('list')).recording.filter(({ name }) => /b3r Mix|Steam/.test(name)).map(({ id }) => id).sort();
  const own = await cables();
  assert.equal(own.length, 3);
  await run(installer, ['/S']);
  assert.match(await readFile(join(folder, 'licences.txt'), 'utf8'), /IBM Plex/);
  // Without its window there is nothing that the installer could close.
  const first = spawn(join(folder, 'b3r-mix.exe'), ['--background'], { stdio: 'ignore' });
  await sleep(6000);
  assert.ok((await startsWith()).includes(folder));
  about(await volume('fake-game.exe'), 0.64);

  // Opened by hand, the installer updates right away and opens b3r Mix again.
  await run(installer);
  assert.equal(first.exitCode, 0, 'the old one had the time to tidy up');
  await sleep(6000);
  about(await volume('fake-game.exe'), 0.64);
  assert.deepEqual(await cables(), own);

  await run(join(folder, 'uninstall.exe'), ['/S']);
  // It goes on by itself after the first program ends.
  for (let tries = 0; tries < 60 && ((await cables()).length || existsSync(join(folder, 'b3r-mix.exe'))); tries++) await sleep(1000);
  assert.deepEqual(await cables(), []);
  assert.ok(!existsSync(join(folder, 'b3r-mix.exe')));
  assert.equal(await startsWith(), '');
  about(await volume('fake-game.exe'), 1);
});
