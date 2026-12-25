// What apps and devices are called, and how they look.

export const ICONS = {
  mic: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3',
  game: 'M7 7h10a4 4 0 0 1 4 4.5l-.6 4a2.4 2.4 0 0 1-4.4 1L14.5 14h-5L8 16.5a2.4 2.4 0 0 1-4.4-1l-.6-4A4 4 0 0 1 7 7zM8.5 9.3v2.8M7.1 10.7h2.8M15.5 10h.01M17 11.5h.01',
  chat: 'M4 5h16v11h-9l-5 4v-4H4zM8.5 10.5h.01M12 10.5h.01M15.5 10.5h.01',
  music: 'M9 17.5V6l10-2v11.5M9 17.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0zM19 15.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0z',
  browser: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3.5 12h17M12 3c2.4 2.5 3.6 5.5 3.6 9s-1.2 6.5-3.6 9c-2.4-2.5-3.6-5.5-3.6-9s1.2-6.5 3.6-9z',
  video: 'M4 5h16v14H4zM10 9l5 3-5 3z',
  replay: 'M4 12a8 8 0 1 0 2.4-5.7L4 8.5M4 4v4.5h4.5M12 8v4.5l3 1.8',
  sound: 'M4 9.5h3.5L12 5.5v13l-4.5-4H4zM15.5 9.2a4 4 0 0 1 0 5.6M18.2 6.5a8 8 0 0 1 0 11',
};

/** Which of the usual channels a kind of sound is like. */
export const LIKE = { game: 1, chat: 2, music: 3, browser: 4 };

/**
 * Apps whose name or kind Windows doesn't tell well: their file, what people call them, what
 * they are, and what else they're called in the Start menu.
 */
const APPS = [
  ['Discord.exe', 'Discord', 'chat'],
  ['DiscordPTB.exe', 'Discord PTB', 'chat'],
  ['DiscordCanary.exe', 'Discord Canary', 'chat'],
  ['ts3client_win64.exe', 'TeamSpeak 3', 'chat', 'TeamSpeak 3 Client'],
  ['TeamSpeak.exe', 'TeamSpeak', 'chat'],
  ['mumble.exe', 'Mumble', 'chat'],
  ['Spotify.exe', 'Spotify', 'music'],
  ['AppleMusic.exe', 'Apple Music', 'music'],
  ['iTunes.exe', 'iTunes', 'music'],
  ['Amazon Music.exe', 'Amazon Music', 'music'],
  ['YouTube Music.exe', 'YouTube Music', 'music'],
  ['Deezer.exe', 'Deezer', 'music'],
  ['TIDAL.exe', 'TIDAL', 'music'],
  ['foobar2000.exe', 'foobar2000', 'music'],
  ['MusicBee.exe', 'MusicBee', 'music'],
  ['vlc.exe', 'VLC', 'video', 'VLC media player'],
  ['RobloxPlayerBeta.exe', 'Roblox', 'game', 'Roblox Player'],
  ['Minecraft.Windows.exe', 'Minecraft', 'game', 'Minecraft for Windows'],
  ['javaw.exe', 'Minecraft Java', 'game', 'Minecraft Launcher'],
  ['FortniteClient-Win64-Shipping.exe', 'Fortnite', 'game'],
  ['VALORANT-Win64-Shipping.exe', 'VALORANT', 'game'],
  ['League of Legends.exe', 'League of Legends', 'game'],
  ['cs2.exe', 'Counter-Strike 2', 'game'],
  ['RocketLeague.exe', 'Rocket League', 'game'],
  ['Overwatch.exe', 'Overwatch', 'game'],
  ['GTA5.exe', 'GTA V', 'game', 'Grand Theft Auto V'],
  // Its voice chat runs in here. In the Start menu, everybody has it for the cables.
  ['steamwebhelper.exe', 'Steam', 'chat', null],
].map(([exe, name, kind, start]) => ({ exe, name, kind, names: start === null ? [exe] : [exe, name, start ?? name] }));

const same = (a, b) => a.toLowerCase() === b.toLowerCase();
const knownApp = (exe) => APPS.find((app) => same(app.exe, exe));

export const OTHERS = { kind: 'others' };
export const BROWSERS = { kind: 'browsers' };
export const NOTHING = { kind: 'none' };

/** What to pick to hear this app. Without a better name, it's the one of its file. */
export function appSource({ exe, name = '' }) {
  const plain = exe.replace(/\.exe$/i, '');
  return { kind: 'app', exe, name: knownApp(exe)?.name ?? (name || plain.charAt(0).toUpperCase() + plain.slice(1)) };
}

/** These play finished mixes, so b3r Mix doesn't listen to them. */
export const isAudioTool = ({ exe }) => /^(voicemod.*|obs64|obs32|streamlabs (obs|desktop))\.exe$/i.test(exe);

/** Known apps that are on this PC, by what the Start menu has and what plays now. */
export function appsHere(installed, playing) {
  const found = new Set([...installed, ...playing.map(({ exe }) => exe)].map((name) => name.toLowerCase()));
  return APPS.filter(({ names }) => names.some((name) => found.has(name.toLowerCase()))).map(appSource);
}

export const isHere = (installed, pattern) => installed.some((name) => pattern.test(name));

/** Whether two sources are the same sound. */
export function sameSource(a, b) {
  if (a.kind !== b.kind) return false;
  if (a.kind === 'app') return same(a.exe, b.exe);
  return !['recording', 'playback'].includes(a.kind) || sameDevice(a, b);
}
export const sameDevice = (a, b) => a === b || (!!a && !!b && (a.id === b.id || a.name === b.name));

export function nameOf(source) {
  switch (source.kind) {
    case 'none': return 'Nothing';
    case 'others': return 'All other apps';
    case 'browsers': return 'All browsers';
    case 'app': return appSource(source).name;
    default: return inShort(source.name);
  }
}

/** game, chat, music, browser, video, mic or sound. */
export function kindOf(source) {
  switch (source.kind) {
    case 'others': return 'game';
    case 'browsers': return 'browser';
    case 'app': return knownApp(source.exe)?.kind ?? 'sound';
    case 'recording': return 'mic';
    default: return 'sound';
  }
}

/** The usual names of new channels, for sounds that nearly everybody has. */
export function channelName(source) {
  if (source.kind === 'others') return 'Game';
  if (source.kind === 'browsers') return 'Browser';
  return { Discord: 'Chat', Spotify: 'Music' }[nameOf(source)] ?? nameOf(source);
}

export const isOwnCable = ({ name }) => /^b3r Mix /.test(name);

/** Windows shows a cable's name twice, with a number in between. Once is enough. */
export const clear = (name) => (isOwnCable({ name }) ? name.replace(/ \(.*/, '') : name);

/**
 * For small places. Windows calls a device "Headset Microphone (2- Arctis 7 Chat)", and only
 * the part in brackets tells it from others, except where a driver has several devices.
 */
export function inShort(name) {
  if (/voicemod/i.test(name)) return 'Voicemod';
  const [, front, inside] = /^(.*?) ?\((?:\d+- ?)?(.*)\)$/.exec(name) ?? [];
  return !inside || isOwnCable({ name }) || /virtual|cable|voicemeeter|steam streaming/i.test(inside) ? front || name : inside;
}

/** What Windows calls this kind of device, such as "Headphones". */
export const sortOf = (name) => name.replace(/ \(.*/, '');

export const quoted = (name) => `“${clear(name)}”`;
export const listed = (names) => names.join(', ').replace(/, ([^,]*)$/, ' and $1');

/** What people call these keys, which have the names that browsers use. */
export const keyNames = (keys) => keys.split('+')
  .map((key) => key.replace(/^(Key|Digit)/, '').replace(/^Super$/, 'Win').replace(/^Numpad(?=.)/, 'Num ').replace(/^Arrow/, '')
    .replace(/^(Shift|Control|Alt)(Left|Right)$/, (_, key, side) => `${side} ${key.replace('Control', 'Ctrl')}`)
    .replace(/^Mouse3$/, 'Middle mouse button').replace(/^Mouse(?=\d)/, 'Mouse button '))
  .join(' + ');
