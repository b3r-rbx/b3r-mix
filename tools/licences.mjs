// Writes app/licences.txt: the licences of everything that ends up in b3r Mix.
// Run it again after changing what Cargo.toml or Cargo.lock ask for.
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const about = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc'], { maxBuffer: 2 ** 28 }));
const packages = new Map(about.packages.map((one) => [one.id, one]));
const links = new Map(about.resolve.nodes.map(({ id, deps }) => [id, deps]));

/** What is linked into the app. Macros only run while it's being built. */
function linked(id, found = new Set()) {
  if (found.has(id) || packages.get(id).targets.some(({ kind }) => kind.includes('proc-macro'))) return found;
  found.add(id);
  for (const { pkg, dep_kinds: kinds } of links.get(id)) if (kinds.some(({ kind }) => kind === null)) linked(pkg, found);
  return found;
}

/** For the few packages that name their licence without bringing its text. */
const STANDARD = {
  MIT: `Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`,
  'BSD-3-Clause': `Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`,
  'MPL-2.0': 'The text of the Mozilla Public License 2.0 is at https://mozilla.org/MPL/2.0/.',
};

function textsOf({ name, authors, license, manifest_path: manifest }) {
  const folder = dirname(manifest);
  const files = readdirSync(folder, { withFileTypes: true }).filter((file) => file.isFile()).map((file) => file.name).filter((file) => /^(un)?(licen[cs]e|copying|copyright|notice)/i.test(file));
  // Where there is a choice, one licence is enough, and MIT is the shortest.
  const mit = !/ AND /.test(license) && files.filter((file) => /mit/i.test(file));
  const texts = (mit?.length ? mit : files).map((file) => readFileSync(join(folder, file), 'utf8').replace(/\r/g, '').trim());
  if (texts.length) return texts;
  if (!STANDARD[license]) throw new Error(`${name} has no text for ${license}`);
  return [`Copyright (c) ${authors.join(', ') || `the authors of ${name}`}\n\n${STANDARD[license]}`];
}

const root = about.packages.find(({ name }) => name === 'b3r-mix').id;
const parts = [...linked(root)].map((id) => packages.get(id)).filter(({ source }) => source);
const users = new Map();
const add = (text, user) => users.set(text, [...(users.get(text) ?? []), user]);
for (const part of parts) for (const text of textsOf(part)) add(text, `${part.name} ${part.version}, ${part.license}${part.repository ? `, ${part.repository}` : ''}`);
add(readFileSync('ui/fonts/LICENSE.txt', 'utf8').replace(/\r/g, '').trim(), 'The fonts IBM Plex Sans and IBM Plex Sans Condensed, OFL-1.1, https://github.com/IBM/plex');

const line = '='.repeat(80);
const all = [...users].sort(([, a], [, b]) => (a[0].toLowerCase() < b[0].toLowerCase() ? -1 : 1)).map(([text, names]) => `${names.sort().join('\n')}\n\n${text}\n`);
const { license, repository } = packages.get(root);
const own = `b3r Mix, ${license}, ${repository}\n\nCopyright (c) 2026 b3r\n\n${readFileSync('LICENSE', 'utf8').replace(/\r/g, '').trimEnd()}\n`;
writeFileSync('app/licences.txt', ['b3r Mix is made with the work of many others. Thank you!\n\nFirst comes its own licence, and then the parts it uses, each with its licence. Their\nsource code is at the addresses below.\n', own, ...all].join(`\n${line}\n\n`));
console.log(`${parts.length} parts, ${users.size} different texts`);
