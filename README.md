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

b3r Mix needs virtual cables: devices that carry sound from one app to another. The
free [VB-CABLE](https://vb-audio.com/Cable/) is one cable, and the same page has more.

| Cable | What plays into it | Who listens to it |
|---|---|---|
| 1 | Games: make it the default output in Windows | b3r Mix, as **Game** |
| 2 | Discord and your music app: pick it for each in the Windows volume mixer | b3r Mix, which can tell the two apps apart |
| 3 | b3r Mix, **Stream mix** | OBS, as an audio input capture |
| 4 | b3r Mix, **Discord mix** | Discord, as its microphone |

Three cables are enough if you send games into cable 2 as well, and pick the game by
name under **Game**.

Then press **Sound setup** at the bottom of b3r Mix and choose the devices. In
Voicemod, pick your real mic as the input. In the Windows sound settings, under
Communications, choose "Do nothing", or Windows lowers other sounds during calls.

## How it works

| Folder | What it holds |
|---|---|
| `crates/engine` | The audio, in Rust. Talks to Windows through WASAPI and mixes every 5 ms |
| `app` | The Windows app around it, made with Tauri: settings, hotkeys and the window |
| `ui` | The screen, in plain HTML, CSS and JavaScript |
| `tests` | Clicks through the screen, and a test of the finished app with real sound |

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
