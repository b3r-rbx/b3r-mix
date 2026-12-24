# b3r Mix

A simple Windows audio mixer for streaming and gaming. It mixes five sounds (mic, game,
Discord, music and browser) into three separate mixes: one for your headphones, one for
your stream, and one for voice chat in Discord or Roblox.

- An on/off button and a volume for every sound in every mix
- NVIDIA replays with your game, your friends, your music and your voice, each only once
- Works with Voicemod, with one click or a hotkey to switch to your real mic
- Lowers the music while you talk
- **Test** records five seconds of what viewers or friends get and plays them to you
- Shows what to choose in each app, and warns you about echoes and wrong mics
- Optional noise removal, gate, EQ and compressor. Right-click one to adjust it. Voicemod
  and your real mic each have their own settings
- Mute hotkeys that also work in a game
- Presets for gaming, streaming and breaks

## Install

Open the newest [build that passed all tests](../../actions/workflows/build.yml?query=branch%3Amain+is%3Asuccess)
and click the installer at the bottom of the page. Windows may warn about an unknown
publisher, because the installer isn't signed.

If b3r Mix is there already, the installer updates it right away. Your settings and the
cables stay.

## Updates

b3r Mix looks for a new version here when it starts and every 6 hours, and asks before it
installs one. This repository is private, so it needs a key once: press **Version** at the
bottom of b3r Mix and follow the steps. The key can only read the builds of this
repository. Windows Credential Manager keeps it, and uninstalling b3r Mix deletes it.

## Set up the sound

You need [Steam](https://store.steampowered.com/about/), opened at least once. It brings
the signed audio driver that b3r Mix's own cables run on.

1. Leave your game, Discord, music and browser on your headphones, as they are. b3r Mix
   sets how loud each one is there. They play straight to your headphones, without any
   delay.
2. In b3r Mix, press **Sound setup** at the bottom, check your headphones and mics, and
   press **Add the cables**. Windows asks for your permission.
3. Press **Setup guide**. It shows which device to choose in Voicemod, Discord, Roblox,
   OBS and NVIDIA, and what they use now.

Good to know:

- If you send games or music to your friends, turn off Discord's noise suppression, or it
  removes them.
- NVIDIA Instant Replay records everything you hear plus one mic. Give it **b3r Mix
  Replay**. That is your voice the way friends hear it, and never has another sound in it.
  So nothing is in your replays twice, even while you play music for friends. Only Hear
  myself has to stay off.
- Friends who watch a game that you share in Discord hear it as loud as you do.
- In the Windows sound settings, under Communications, choose "Do nothing", or Windows
  lowers other sounds during calls.

**Game** starts as "All other apps", which is everything that isn't chosen for Discord,
Music or Browser. Pick one game there if you don't want to stream the rest.

While b3r Mix is open, it is in charge of the volumes in the Windows volume mixer. It puts
them back when you close it. Uninstalling b3r Mix also takes its cables away.

## How it works

| Folder | What it holds |
|---|---|
| `crates/engine` | The audio, in Rust. Talks to Windows through WASAPI and mixes every 2.5 ms |
| `app` | The Windows app around it, made with Tauri: settings, hotkeys, updates and the window |
| `ui` | The screen, in plain HTML, CSS and JavaScript |
| `tests` | Clicks through the screen, and a test of the finished app with real sound |

The cables are extra copies of the "Steam Streaming Microphone" driver under b3r Mix's
name. Windows only loads drivers signed by Microsoft, and that one is. It is used from
where Steam put it and isn't part of this repository. The driver also adds a silent device
for Steam itself, which b3r Mix takes away again unless Steam was already using it.

Settings are kept in `%APPDATA%\com.b3r.mix\settings.json`.

## Build it yourself

Every push to `main` builds the installer and runs all tests. If they all pass, the
installer appears at the bottom of the run's page under [Actions](../../actions), and
b3r Mix finds it as an update. For that, the version in `Cargo.toml` has to go up. GitHub
keeps these files for 90 days. A new release with a tag such as `v0.1.0` gets the
installer added to it by itself, and stays.

To build on your own Windows PC, install [Rust](https://rustup.rs),
[Node.js](https://nodejs.org) and the Visual Studio Build Tools with "Desktop
development with C++". Then:

```
npm install
npm run dev        # try it
npm run build      # make the installer
cargo test --workspace
npm run test:ui
```

`cargo run --example probe -p b3rmix-engine -- list` shows the sound devices, and
`probe` can also play and measure test tones.

## Thanks

Noise removal by [nnnoiseless](https://github.com/jneem/nnnoiseless), based on RNNoise.
The [Barlow](https://github.com/jpt/barlow) font is under the SIL Open Font License.
