// Stands in for the Rust side, so the screen can be tested in a plain browser.
(() => {
  const copy = (value) => JSON.parse(JSON.stringify(value));
  /** Below zero it's off, and this loud once it's switched on. */
  const row = (...volumes) => volumes.map((vol) => ({ on: vol > 0, vol: Math.abs(vol) }));
  const NEW = row(80, -60, -40);
  const effects = (noise) => ({ noise: { on: noise, strength: 85, breaths: true }, pop: { on: false, strength: 60 }, gate: { on: false, thresholdDb: -45, attackMs: 2, holdMs: 120, releaseMs: 250 }, ess: { on: false, strength: 50, fromHz: 5000 }, eq: { on: false, lowCutHz: 80, bands: [-3, -2, -3, -1, 0, 2, 4, 3] }, auto: { on: false, loudnessDb: -20, mostDb: 15, seconds: 3 }, comp: { on: false, amount: 50, boostDb: 4, attackMs: 5, releaseMs: 140 }, skipSounds: true });
  const app = (exe, name) => ({ kind: 'app', exe, name });
  const mix = (...rows) => Object.fromEntries(rows.map((volumes, id) => [id, row(...volumes)]));
  const device = (name) => ({ id: name, name });
  const cable = (name) => device(`${name} (${name})`);

  const settings = {
    ready: true,
    uses: { stream: true, voice: true, replay: true },
    mics: { main: device('Microphone (USB mic)'), backup: device('Microphone (Headset mic)') },
    source: 'main',
    effects: { main: effects(false), backup: effects(true) },
    profiles: [], profile: { main: null, backup: null }, talk: { when: 'always', key: '', holdMs: 200 },
    channels: [
      { id: 1, name: 'Game', from: { kind: 'others' } }, { id: 2, name: 'Chat', from: app('Discord.exe', 'Discord') },
      { id: 3, name: 'Music', from: app('Spotify.exe', 'Spotify') }, { id: 4, name: 'Browser', from: { kind: 'browsers' } },
    ],
    presets: [
      { id: 1, name: 'Gaming', mix: mix([-50, -90, 90], [80, -60, -40], [75, -60, -50], [40, -25, -20], [80, -60, -40]) },
      { id: 2, name: 'Streaming', mix: mix([-50, 90, 90], [80, 60, -40], [75, 60, -50], [45, 25, -20], [80, 60, -40]) },
      { id: 3, name: 'Be Right Back', mix: mix([-50, -90, -90], [50, -60, -40], [75, -60, -50], [45, 70, -20], [50, -60, -40]) },
    ],
    preset: 2, live: null, muted: [], duck: { on: true, to: 35, channels: [3] },
    hotkeys: [{ does: 'mute', channel: 0, keys: 'Ctrl+Alt+KeyV' }, { does: 'mute', channel: 2, keys: 'Ctrl+Alt+KeyD' }, { does: 'mic', keys: 'Ctrl+Alt+KeyB' }],
    background: { stay: null, start: false }, sign: { on: true, corner: 'bottomRight', sound: true },
    outputs: [device('Headphones (USB headset)'), cable('b3r Mix Stream'), cable('b3r Mix Voice'), cable('b3r Mix Replay')],
    ignored: [],
  };
  settings.live = copy(settings.presets[1].mix);

  const info = ({ id, name }, isDefault = false) => ({ id, name, isDefault });
  const none = Array(17).fill(0);
  const fake = {
    settings,
    calls: [],
    /** What `installed` finds. */
    programs: ['Discord', 'Spotify', 'Roblox Player', 'OBS Studio (64bit)', 'NVIDIA App', 'Steam', 'VLC media player'],
    levels: { inputs: [0.3, 0.2, ...none.slice(2)], channels: [0.3, 0.25, 0.1, 0.05, 0.15, ...none.slice(6)], outputs: [0.2, 0.35, 0.3, 0.3], ducked: false, paused: false, open: true, trial: null },
    /** Why commands that change something in Windows fail, if they should. */
    refuse: null,
    /** What's wrong, the most important first, with a key each. */
    warnings: [],
    /** Statuses that differ from what the chosen devices suggest, such as `input3`. */
    status: {},
    removed: null,
    /** Whether this is the first start after an update. */
    updated: false,
    news: '# 1.0.0\n\nIt’s here.\n',
    view: {
      version: '1.0.0', loops: [false, false, false, false], takenHotkeys: [], micLost: false, hasSpareMic: true, micLevel: 80, realMic: 'Microphone (USB mic)', startBlocked: false, update: { state: 'newest' },
      devices: {
        recording: [info(settings.mics.main, true), info(settings.mics.backup), info(device('Microphone (Voicemod Virtual Audio Device (WDM))')), ...settings.outputs.slice(1).map((d) => info(d))],
        playback: [info(settings.outputs[0], true), info(device('Speakers (Realtek Audio)')), ...settings.outputs.slice(1).map((d) => info(d))],
        apps: ['Discord', 'Spotify'].map((name) => ({ exe: `${name}.exe`, name, playsOn: ['Headphones (USB headset)'], listensTo: [] })),
      },
      cables: { steam: true, stream: 'ready', voice: 'ready', replay: 'ready' },
      guide: {
        names: { mic: 'Microphone (USB mic)', headphones: 'Headphones (USB headset)', stream: 'b3r Mix Stream (b3r Mix Stream)', voice: 'b3r Mix Voice (b3r Mix Voice)', replay: 'b3r Mix Replay (b3r Mix Replay)' },
        speakers: null, mic: null, echoes: [],
        apps: ['voicemod', 'discord', 'roblox', 'teamspeak', 'steam', 'obs', 'nvidia'].map((program) => ({ program, uses: { state: 'closed' } })),
      },
    },
    /** Tells the window about a change, or what was true before. */
    show(view = snapshot()) { fake.tell('view', view); },
    tell(event, payload = null) { listeners.filter(([name]) => name === event).forEach(([, f]) => f({ payload })); },
    snapshot: () => snapshot(),
  };
  let number = 0;
  const listeners = [];
  const slots = ['headphones', 'stream', 'voice', 'replay'];
  const channel = (id) => settings.channels.find((c) => c.id === id);
  const preset = (id = settings.preset) => settings.presets.find((p) => p.id === id);
  const sameJob = (a, b) => a.does === b.does && a.channel === b.channel && a.id === b.id;

  function snapshot() {
    const s = settings;
    const state = (side, n, chosen) => fake.status[`${side}${n}`] ?? { state: chosen ? 'running' : 'off' };
    const inputs = [s.mics.main, s.mics.backup, ...none.slice(2).map((_, n) => channel(n + 1)?.from).map((from) => from?.kind !== 'none' && from)];
    return copy({
      ...fake.view,
      number: number += 1,
      settings: s,
      changed: JSON.stringify(s.live) !== JSON.stringify(preset().mix),
      removed: fake.removed?.channel ?? null,
      notice: fake.warnings.find(({ key }) => !s.ignored.includes(key)) ?? null,
      status: { inputs: inputs.map((chosen, n) => state('input', n, chosen)), outputs: s.outputs.map((chosen, n) => state('output', n, chosen && (n === 0 || s.uses[slots[n]]))) },
    });
  }

  const everyMix = (change) => [...settings.presets.map((p) => p.mix), settings.live].forEach(change);
  const actions = {
    pickPreset: ({ id }) => { settings.preset = id; settings.live = copy(preset(id).mix); },
    savePreset: () => { preset().mix = copy(settings.live); },
    undoChanges: () => { settings.live = copy(preset().mix); },
    addPreset: ({ name }) => {
      const id = Math.max(...settings.presets.map((p) => p.id)) + 1;
      settings.presets.push({ id, name, mix: copy(settings.live) });
      settings.preset = id;
    },
    renamePreset: ({ id, name }) => { preset(id).name = name; },
    removePreset: ({ id }) => {
      settings.presets = settings.presets.filter((p) => p.id !== id);
      if (settings.preset === id) actions.pickPreset(settings.presets[0]);
    },
    setCell: ({ channel, output, cell }) => { settings.live[channel][output] = cell; },
    toggleMute: ({ channel }) => { settings.muted = settings.muted.includes(channel) ? settings.muted.filter((id) => id !== channel) : [...settings.muted, channel]; },
    addChannel: ({ name, from }) => {
      let id = 1;
      while (channel(id)) id += 1;
      settings.channels.push({ id, name, from });
      everyMix((mix) => { mix[id] = copy(NEW); });
      fake.removed = null;
    },
    renameChannel: ({ id, name }) => { channel(id).name = name; },
    setFrom: ({ id, from }) => { channel(id).from = from; },
    removeChannel: ({ id }) => {
      fake.removed = { channel: channel(id), before: copy(settings) };
      settings.channels = settings.channels.filter((c) => c.id !== id);
      settings.duck.channels = settings.duck.channels.filter((c) => c !== id);
      settings.hotkeys = settings.hotkeys.filter((h) => h.channel !== id);
      everyMix((mix) => { delete mix[id]; });
    },
    bringBack: () => { Object.assign(settings, fake.removed.before); fake.removed = null; },
    letGo: () => { fake.removed = null; },
    setMic: ({ mic, device }) => {
      const other = mic === 'main' ? 'backup' : 'main', { mics } = settings;
      if (device && mics[other]?.id === device.id) mics[other] = mics[mic];
      mics[mic] = device;
      if (!mics.backup) settings.source = 'main';
    },
    useMic: ({ mic }) => { settings.source = mic; fake.view.micLost = false; },
    setEffects: ({ mic, effects }) => {
      settings.effects[mic] = effects;
      const profile = settings.profiles.find((p) => p.id === settings.profile[mic]);
      if (profile) profile.effects = copy(effects);
    },
    addProfile: ({ name }) => {
      const id = Math.max(0, ...settings.profiles.map((p) => p.id)) + 1;
      settings.profiles.push({ id, name, effects: copy(settings.effects[settings.source]) });
      settings.profile[settings.source] = id;
    },
    pickProfile: ({ id }) => {
      settings.effects[settings.source] = copy(settings.profiles.find((p) => p.id === id).effects);
      settings.profile[settings.source] = id;
    },
    renameProfile: ({ id, name }) => { settings.profiles.find((p) => p.id === id).name = name; },
    removeProfile: ({ id }) => {
      settings.profiles = settings.profiles.filter((p) => p.id !== id);
      for (const mic of ['main', 'backup']) if (settings.profile[mic] === id) settings.profile[mic] = null;
    },
    setTalk: ({ talk }) => { settings.talk = talk; },
    setDuck: ({ duck }) => { settings.duck = duck; },
    setOutput: ({ slot, device }) => { settings.outputs[slots.indexOf(slot)] = device; },
    setUse: ({ slot, on }) => { settings.uses[slot] = on; },
    setHotkey: ({ job, keys }) => {
      const known = settings.hotkeys.find((h) => sameJob(h, job));
      if (!keys) settings.hotkeys = settings.hotkeys.filter((h) => h !== known);
      else if (known) known.keys = keys;
      else settings.hotkeys.push({ ...job, keys });
    },
    setBackground: ({ background }) => { settings.background = background; },
    setSign: ({ sign }) => { settings.sign = sign; },
    ignoreWarning: ({ key }) => { settings.ignored.push(key); },
    finishSetup: () => { settings.ready = true; fake.removed = null; },
  };

  const commands = {
    load: () => {
      const answer = snapshot();
      fake.whileLoading?.();
      return answer;
    },
    act: ({ action }) => { actions[action.type](action); return snapshot(); },
    pause_hotkeys: () => null,
    meters: () => copy(fake.levels),
    look: snapshot,
    installed: () => copy(fake.programs),
    add_cables: () => {
      if (fake.refuse) throw fake.refuse;
      for (const [n, name] of ['b3r Mix Stream', 'b3r Mix Voice', 'b3r Mix Replay'].entries()) {
        if (!settings.uses[slots[n + 1]]) continue;
        fake.view.cables[slots[n + 1]] = 'ready';
        settings.outputs[n + 1] = cable(name);
      }
      return snapshot();
    },
    get_steam: () => null,
    get_help: () => null,
    show_licences: () => null,
    fix_default: ({ playback }) => {
      if (fake.refuse) throw fake.refuse;
      const side = playback ? 'speakers' : 'mic';
      fake.view.guide[side] = null;
      fake.warnings = fake.warnings.filter(({ kind }) => kind !== side);
      return snapshot();
    },
    turn_mic_down: () => {
      if (fake.refuse) throw fake.refuse;
      fake.warnings = fake.warnings.filter(({ kind }) => kind !== 'loud');
      return snapshot();
    },
    set_mic_level: ({ level }) => {
      if (fake.refuse) throw fake.refuse;
      fake.view.micLevel = level;
      return snapshot();
    },
    play_plain: () => null,
    try_out: () => { fake.levels.trial = { state: 'recording', done: 0, effects: null }; },
    stop_trial: () => { fake.levels.trial = null; },
    answer_closing: () => null,
    look_for_update: () => { fake.view.update = { state: 'ready', version: '1.0.1' }; return snapshot(); },
    news: () => fake.news,
    show_release: () => null,
    update_now: () => { if (fake.refuse) throw fake.refuse; },
    save_report: () => { if (fake.refuse) throw fake.refuse; return 'b3r Mix report.txt'; },
  };

  window.fake = fake;
  window.fakeSetup?.(fake);
  if (!fake.updated) localStorage.setItem('news', fake.view.version);
  window.__TAURI__ = {
    core: {
      invoke: async (name, args) => {
        if (!['meters', 'look', 'installed'].includes(name)) fake.calls.push([name, copy(args ?? null)]);
        return commands[name](args);
      },
    },
    event: { listen: async (event, f) => { listeners.push([event, f]); } },
  };
})();
