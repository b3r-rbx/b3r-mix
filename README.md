# b3r Mix

A simple Windows audio mixer for streaming and gaming. It mixes four sounds (mic,
game, Discord and music) into three separate mixes: one for your headphones, one for
your stream and one for Discord.

- An on/off button and a volume for every sound in every mix
- Works with Voicemod, with one click or a hotkey to switch to your real mic
- Lowers the music while you talk
- Optional noise removal, gate and compressor. Right-click one to adjust it. Voicemod
  and your real mic each have their own settings
- Mute hotkeys that also work in a game
- Presets for gaming, streaming and breaks

## Install

Download the `setup.exe` from the [latest release](../../releases/latest) and run it.
Windows may warn about an unknown publisher, because the installer isn't signed.

## Set up the sound

You need [Steam](https://store.steampowered.com/about/), opened at least once. It brings
the signed audio driver that b3r Mix's own cables run on.

1. Leave your game, Discord and music on your headphones, as they are. b3r Mix sets how
   loud each one is there. They play straight to your headphones, without any delay.
2. In Voicemod, pick your real mic as the input.
3. In b3r Mix, press **Sound setup** at the bottom, check your headphones and mics, and
   press **Add the cables**. Windows asks for your permission.
4. In Discord, under Voice & Video, choose **b3r Mix Discord** as the input device. If
   you send games or music to your friends, turn off Discord's noise suppression too, or
   it removes them.
5. In OBS, add an Audio Input Capture and choose **b3r Mix Stream**. Turn off OBS's own
   Desktop Audio and Mic, or viewers hear everything twice.

Other recorders, such as NVIDIA Instant Replay, record your apps themselves. Give them
**b3r Mix Discord** as their microphone, never **b3r Mix Stream**, or everything echoes.

In the Windows sound settings, under Communications, choose "Do nothing", or Windows
lowers other sounds during calls.

**Game** starts as "All other apps", which is everything that isn't chosen for Discord or
Music. Pick one game there if you don't want to stream the rest.

While b3r Mix is open, it is in charge of the volumes in the Windows volume mixer. It puts
them back when you close it. Uninstalling b3r Mix also takes its cables away.

## How it works

| Folder | What it holds |
|---|---|
| `crates/engine` | The audio, in Rust. Talks to Windows through WASAPI and mixes every 5 ms |
| `app` | The Windows app around it, made with Tauri: settings, hotkeys and the window |
| `ui` | The screen, in plain HTML, CSS and JavaScript |
| `tests` | Clicks through the screen, and a test of the finished app with real sound |

The cables are extra copies of the "Steam Streaming Microphone" driver under b3r Mix's
name. Windows only loads drivers signed by Microsoft, and that one is. It is used from
where Steam put it and isn't part of this repository. The driver also adds a silent device
for Steam itself, which b3r Mix takes away again unless Steam was already using it.

Settings are kept in `%APPDATA%\com.b3r.mix\settings.json`.

## Build it yourself

Every push to GitHub builds the installer and runs all tests. The installer is at the
bottom of the run's page under [Actions](../../actions). A new release with a tag such
as `v0.1.0` gets the installer added to it by itself.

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
