// Stands in for the Rust side, so the screen can be tested in a plain browser.
(() => {
  const cell = (on, vol) => ({ on, vol });
  const clean = () => ({ noise: { on: false, strength: 85 }, gate: { on: false, thresholdDb: -45, releaseMs: 250 }, eq: { on: false, lowCutHz: 80, bassDb: -2, middleDb: 0, trebleDb: 3 }, comp: { on: false, amount: 50, boostDb: 4 } });
  const scene = (mix) => ({ mix, clean: { voicemod: clean(), backup: clean() } });
  const presets = {
    gaming: scene([[cell(false, 50), cell(false, 90), cell(true, 90)], [cell(true, 80), cell(false, 60), cell(false, 40)], [cell(true, 75), cell(false, 60), cell(false, 50)], [cell(true, 40), cell(false, 25), cell(false, 20)], [cell(true, 80), cell(false, 60), cell(false, 40)]]),
    streaming: scene([[cell(false, 50), cell(true, 90), cell(true, 90)], [cell(true, 80), cell(true, 60), cell(false, 40)], [cell(true, 75), cell(true, 60), cell(false, 50)], [cell(true, 45), cell(true, 25), cell(false, 20)], [cell(true, 80), cell(true, 60), cell(false, 40)]]),
    brb: scene([[cell(false, 50), cell(false, 90), cell(false, 90)], [cell(true, 50), cell(false, 60), cell(false, 40)], [cell(true, 75), cell(false, 60), cell(false, 50)], [cell(true, 45), cell(true, 70), cell(false, 20)], [cell(true, 50), cell(false, 60), cell(false, 40)]]),
  };
  const copy = (value) => JSON.parse(JSON.stringify(value));
  const none = { kind: 'none' };
  const view = {
    settings: {
      preset: 'streaming', presets, live: copy(presets.streaming), muted: [false, false, false, false, false], source: 'voicemod',
      duck: { on: true, to: 35 }, hotkeys: { mic: 'Ctrl+Alt+KeyV', discord: 'Ctrl+Alt+KeyD', backup: 'Ctrl+Alt+KeyB' },
      devices: { inputs: [none, none, none, none, none, none], outputs: [null, null, null, null] }, ignored: [],
    },
    voicemodLost: false, loops: [false, false, false, false], takenHotkeys: [], version: '0.3.0', update: { state: 'newest' },
  };
  const fake = {
    view,
    calls: [],
    levels: { inputs: [0, 0, 0, 0, 0, 0], channels: [0.3, 0.25, 0.1, 0.05, 0.15], outputs: [0.2, 0.35, 0.3, 0.3], ducked: true, trial: null },
    devices: { recording: [], playback: [], apps: [] },
    cables: { steam: true, state: 'missing' },
    /** Why commands that change something in Windows fail, if they should. */
    refuse: null,
    guide: {
      names: { mic: null, headphones: null, stream: null, voice: null, replay: null }, speakers: null, mic: null,
      apps: ['voicemod', 'discord', 'roblox', 'obs', 'nvidia'].map((program) => ({ program, uses: { state: 'closed' } })), echoes: [],
    },
    /** What's wrong, the most important first, with a key each. */
    warnings: [],
    /** Statuses that differ from what the chosen devices suggest. */
    status: {},
    show() { listeners.forEach((f) => f({ payload: snapshot() })); },
  };
  const listeners = [];
  const slots = { inputs: ['voicemod', 'backup', 'game', 'discord', 'music', 'browser'], outputs: ['headphones', 'stream', 'voice', 'replay'] };

  function snapshot() {
    const s = view.settings;
    const state = (side, n, chosen) => fake.status[`${side}${n}`] ?? { state: chosen ? 'running' : 'off' };
    return copy({
      ...view,
      notice: fake.warnings.find(({ key }) => !s.ignored.includes(key)) ?? null,
      changed: JSON.stringify(s.live) !== JSON.stringify(s.presets[s.preset]),
      status: {
        inputs: s.devices.inputs.map((d, n) => state('input', n, d.kind !== 'none')),
        outputs: s.devices.outputs.map((d, n) => state('output', n, d)),
      },
    });
  }

  const actions = {
    pickPreset: (s, { id }) => { s.preset = id; s.live = copy(s.presets[id]); },
    savePreset: (s) => { s.presets[s.preset] = copy(s.live); },
    undoChanges: (s) => { s.live = copy(s.presets[s.preset]); },
    setCell: (s, { channel, output, cell }) => { s.live.mix[channel][output] = cell; },
    toggleMute: (s, { channel }) => { s.muted[channel] = !s.muted[channel]; },
    setSource: (s, { source }) => { s.source = source; view.voicemodLost = false; },
    setCleanup: (s, { source, cleanup }) => { s.live.clean[source] = cleanup; },
    setDuck: (s, { duck }) => { s.duck = duck; },
    setHotkey: (s, { id, keys }) => { s.hotkeys[id] = keys; },
    setInput: (s, { slot, input }) => { s.devices.inputs[slots.inputs.indexOf(slot)] = input; },
    setOutput: (s, { slot, device }) => { s.devices.outputs[slots.outputs.indexOf(slot)] = device; },
    ignoreWarning: (s, { key }) => { s.ignored.push(key); },
  };

  const commands = {
    load: snapshot,
    act: ({ action }) => { actions[action.type](view.settings, action); return snapshot(); },
    pause_hotkeys: () => null,
    meters: () => copy(fake.levels),
    devices: () => copy(fake.devices),
    cables: () => copy(fake.cables),
    add_cables: () => {
      if (fake.refuse) throw fake.refuse;
      const own = ['b3r Mix Stream', 'b3r Mix Voice', 'b3r Mix Replay'].map((name) => `${name} (${name})`).map((name) => ({ id: name, name }));
      fake.cables = { ...fake.cables, state: 'ready' };
      fake.devices.playback.push(...own.map((device) => ({ ...device, isDefault: false })));
      view.settings.devices.outputs.splice(1, 3, ...own);
      return snapshot();
    },
    guide: () => copy(fake.guide),
    fix_default: ({ playback }) => {
      if (fake.refuse) throw fake.refuse;
      const side = playback ? 'speakers' : 'mic';
      if (fake.guide[side]) fake.guide[side] = { device: fake.guide[side].better, better: null, useless: false };
      fake.warnings = fake.warnings.filter(({ kind }) => kind !== side);
      return snapshot();
    },
    try_out: ({ mix }) => { fake.levels.trial = { mix, state: 'recording', done: 0 }; },
    stop_trial: () => { fake.levels.trial = null; },
    open_key_page: () => null,
    use_key: ({ pasted }) => {
      if (pasted !== 'github_pat_right') throw 'GitHub doesn’t know this key.';
      view.update = { state: 'newest' };
      return snapshot();
    },
    forget_key: () => { view.update = { state: 'noKey' }; return snapshot(); },
    look_for_update: () => { view.update = { state: 'ready', version: '0.3.1' }; return snapshot(); },
    update_now: () => { if (fake.refuse) throw fake.refuse; },
  };

  window.fake = fake;
  window.__TAURI__ = {
    core: {
      invoke: async (name, args) => {
        if (!['meters', 'devices', 'cables', 'guide'].includes(name)) fake.calls.push([name, copy(args ?? null)]);
        return commands[name](args);
      },
    },
    event: { listen: async (_, f) => { listeners.push(f); } },
  };
})();
