// Makes the two files of a public release out of an installer that passed all tests:
//   node tools/sign.mjs <installer> <folder for the files>
// Without an installer it only tries the key, which comes from TAURI_SIGNING_PRIVATE_KEY.
import { execFileSync } from 'node:child_process';
import { createHash, createPublicKey, verify } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const [installer, folder] = process.argv.slice(2);
const [, version] = /^version = "(.+)"$/m.exec(readFileSync('Cargo.toml', 'utf8'));
if (!process.env.TAURI_SIGNING_PRIVATE_KEY) throw new Error('The key is missing. On GitHub it’s the secret SIGNING_KEY.');

if (!installer) {
  const place = mkdtempSync(join(tmpdir(), 'b3r-mix-key-'));
  const file = join(place, 'something');
  writeFileSync(file, 'something');
  sign(file);
  rmSync(place, { recursive: true });
  console.log('The key fits to app/update.pub.');
} else {
  if (!basename(installer).includes(`_${version}_`)) throw new Error(`${basename(installer)} isn’t version ${version}`);
  mkdirSync(folder, { recursive: true });
  const file = join(folder, 'b3r-mix-setup.exe');
  copyFileSync(installer, file);
  const signature = sign(file);
  writeFileSync(join(folder, 'latest.json'), `${JSON.stringify({ version, signature }, null, 2)}\n`);
  console.log(`b3r Mix ${version} is signed.`);
}

function sign(file) {
  const tauri = fileURLToPath(new URL('../node_modules/@tauri-apps/cli/tauri.js', import.meta.url));
  execFileSync(process.execPath, [tauri, 'signer', 'sign', '--password', '', '--app-version', version, file], { stdio: ['ignore', 'ignore', 'inherit'] });
  const signature = Buffer.from(readFileSync(`${file}.sig`, 'utf8'), 'base64').toString();
  rmSync(`${file}.sig`);
  // Every b3r Mix out there would refuse a wrong one, so it must never get that far.
  if (!fits(readFileSync(file), signature, readFileSync('app/update.pub', 'utf8'))) {
    throw new Error('This key doesn’t belong to app/update.pub, so no b3r Mix would accept the installer.');
  }
  return signature;
}

/** The same check that b3r Mix does. The format is https://jedisct1.github.io/minisign/ */
function fits(content, signature, pub) {
  const bytes = (line) => Buffer.from(line, 'base64');
  const publicKey = bytes(pub.trim().split('\n').at(-1));
  const [, first, comment, second] = signature.split('\n');
  const [kind, id, signed] = [bytes(first).subarray(0, 2), bytes(first).subarray(2, 10), bytes(first).subarray(10)];
  const words = comment.replace('trusted comment: ', '');
  const ed25519 = Buffer.from('302a300506032b6570032100', 'hex');
  const key = createPublicKey({ key: Buffer.concat([ed25519, publicKey.subarray(10)]), format: 'der', type: 'spki' });
  return kind.toString() === 'ED' && id.equals(publicKey.subarray(2, 10))
    && verify(null, createHash('blake2b512').update(content).digest(), key, signed)
    && verify(null, Buffer.concat([signed, Buffer.from(words)]), key, bytes(second))
    && words.split('\t').includes(`version:${version}`);
}
