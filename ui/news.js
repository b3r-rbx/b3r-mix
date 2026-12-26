// What changed in each version. It shows once after an update, and any time from the settings.

import { $, el } from './dom.js';
import { invoke, view } from './state.js';
import { short } from './updates.js';

/** Remembers the version whose news were closed. */
const SEEN = 'news';
/** Versions up to 1.1.0 didn't tell their news, so whoever comes from one gets what's after this. */
const SILENT = '1.0.3';
const remember = () => localStorage.setItem(SEEN, view.version);
const isNewer = (a, b) => a.localeCompare(b, 'en', { numeric: true }) > 0;

/** Finds the versions in release/news.md, each with its paragraphs and lists. */
function read(text) {
  const versions = [];
  for (const block of text.split(/(?:\r?\n){2,}/).map((block) => block.trim())) {
    if (block.startsWith('# ')) versions.push({ version: block.slice(2), blocks: [] });
    else if (block) versions.at(-1).blocks.push(block);
  }
  return versions;
}

/** Sets **this** in bold. */
const words = (text) => text.split('**').map((part, n) => (n % 2 ? el('strong', {}, part) : part));
const draw = (block) => (block.startsWith('- ')
  ? el('ul', {}, ...block.slice(2).split(/\r?\n- /).map((item) => el('li', {}, ...words(item))))
  : el('p', {}, ...words(block)));

async function open(isWanted = () => true) {
  const versions = read(await invoke('news')).filter(isWanted);
  if (!versions.length) return remember();
  $('news-text').replaceChildren(...versions.flatMap(({ version, blocks }) => [el('h3', {}, `Version ${short(version)}`), ...blocks.map(draw)]));
  $('news').showModal();
  $('news-text').scrollTop = 0;
}
$('news').addEventListener('close', remember);
$('close-news').addEventListener('click', () => $('news').close());

/** Tells what changed since the last time. */
export function tellNews() {
  // For somebody who just got b3r Mix, all of it is new.
  if (!view.settings.ready) return remember();
  const seen = localStorage.getItem(SEEN) ?? SILENT;
  if (isNewer(view.version, seen)) open(({ version }) => isNewer(version, seen));
}

/** What a version that isn't installed yet changes is only on its page. */
export const showNews = () => (view.update.state === 'ready' ? invoke('show_release') : open());
$('whats-new').addEventListener('click', showNews);
