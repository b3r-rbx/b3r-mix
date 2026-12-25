// Makes the files of a public release, with keys that are only for this test.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';

const repository = fileURLToPath(new URL('..', import.meta.url));
const folder = mkdtempSync(join(tmpdir(), 'b3r-mix-sign-'));
after(() => rmSync(folder, { recursive: true }));

const run = (args, env = {}) => execFileSync(process.execPath, args, { cwd: folder, env: { ...process.env, ...env }, stdio: 'pipe' });
function makeKey(name) {
  run([join(repository, 'node_modules/@tauri-apps/cli/tauri.js'), 'signer', 'generate', '--ci', '--password', '', '--write-keys', join(folder, name)]);
  return { secret: readFileSync(join(folder, name), 'utf8'), pub: Buffer.from(readFileSync(join(folder, `${name}.pub`), 'utf8'), 'base64').toString() };
}
const sign = (key, ...what) => run([join(repository, 'tools/sign.mjs'), ...what], { TAURI_SIGNING_PRIVATE_KEY: key.secret });

test('only the right key and the right installer make a release', () => {
  const [right, wrong] = [makeKey('right.key'), makeKey('wrong.key')];
  mkdirSync(join(folder, 'app'));
  writeFileSync(join(folder, 'app/update.pub'), right.pub);
  writeFileSync(join(folder, 'Cargo.toml'), '[workspace.package]\nversion = "1.2.3"\n');
  for (const version of ['1.2.3', '1.2.2']) writeFileSync(join(folder, `b3r Mix_${version}_x64-setup.exe`), 'the installer');

  sign(right, 'b3r Mix_1.2.3_x64-setup.exe', 'release');
  assert.equal(readFileSync(join(folder, 'release/b3r-mix-setup.exe'), 'utf8'), 'the installer');
  const { version, signature } = JSON.parse(readFileSync(join(folder, 'release/latest.json'), 'utf8'));
  assert.equal(version, '1.2.3');
  assert.match(signature, /^untrusted comment: .+\n.+\ntrusted comment: .+version:1\.2\.3.*\n.+/);

  rmSync(join(folder, 'release'), { recursive: true });
  assert.throws(() => sign(wrong, 'b3r Mix_1.2.3_x64-setup.exe', 'release'), /doesn’t belong to app\/update.pub/);
  assert.throws(() => sign(right, 'b3r Mix_1.2.2_x64-setup.exe', 'release'), /isn’t version 1.2.3/);
  assert.equal(existsSync(join(folder, 'release/latest.json')), false);

  // Trying the key before anything is built.
  assert.match(String(sign(right)), /fits/);
  assert.throws(() => sign(wrong), /doesn’t belong to app\/update.pub/);
  assert.throws(() => sign({ secret: '' }), /SIGNING_KEY/);
});

const read = (file) => readFileSync(join(repository, file), 'utf8');

test('the news are about this version', () => {
  const [, version] = /^version = "(.+)"$/m.exec(read('Cargo.toml'));
  const [title, empty, first] = read('release/news.md').split(/\r?\n/);
  assert.equal(title, `# ${version}`);
  assert.equal(empty, '');
  assert.ok(first);
});

test('the page leads to the newest version', () => {
  const [, home] = /^repository = "(.+)"$/m.exec(read('Cargo.toml'));
  const links = read('README.md').match(/https:[^)\s]+b3r-mix-setup\.exe/g);
  assert.deepEqual([...new Set(links)], [`${home}/releases/latest/download/b3r-mix-setup.exe`]);
  // This is where b3r Mix sends people who need help.
  assert.match(read('README.md'), /^## Something isn't right\?\r?$/m);
});
