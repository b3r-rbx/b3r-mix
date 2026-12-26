# The code of b3r Mix

For everyone who wants to know how b3r Mix works, build it or change it. The
[main page](README.md) says what it does and how to install it. If you want to change
something bigger, please [ask first](https://github.com/b3r-rbx/b3r-mix/issues/new).

## How it works

| Folder | What it holds |
|---|---|
| `crates/engine` | The audio, in Rust. Talks to Windows through WASAPI and mixes every 2.5 ms |
| `app` | The Windows app around it, made with Tauri: settings, hotkeys, warnings, updates and the window |
| `ui` | The screens, in plain HTML, CSS and JavaScript |
| `release` | What's new, and what publishes a version |
| `tests` | Clicks through the screens, and a test of the finished app with real sound |
| `tools` | Signs a version, and lists the licences of its parts |

**Your headphones.** Apps play straight to them, without any delay. b3r Mix only sets how loud
Windows plays each one there, and puts the volumes back when it closes.

**The cables.** They carry the other mixes to OBS, Discord and the like. They are extra copies
of the "Steam Streaming Microphone" driver under b3r Mix's name. Windows only loads drivers
that are signed by Microsoft, and that one is. It's used from where Steam put it and isn't part
of b3r Mix. It also adds a silent device for Steam itself, which b3r Mix takes away again unless
Steam was already using it. Uninstalling b3r Mix takes its cables away.

**Replays.** NVIDIA records everything you hear plus one mic. The cable "b3r Mix Replay" has
your voice the way friends hear it, and never another sound. So nothing is in a replay twice.

**Voicemod.** Its soundboard comes out of the same mic as your voice, so the voice effects
would change both. But Voicemod also plays each sound to you. b3r Mix watches the level that
Windows shows for that, and the effects pause for as long as there is one.

**The voice.** `dsp/cleanup.rs` has the effects in the order the voice goes through them.
Clear voice (`tune.rs`) records five seconds and sets them so that the loud parts of every
voice end up equally loud. `dsp/cracks.rs` notices when a mic is too loud for itself, because
the tops of its waves are flat then. Push to talk only looks at its key, so games get it too.

**In the background.** While its window is closed, that doesn't exist at all, which saves most
of the memory. The audio, the hotkeys and the icon next to the clock go on. So whoever wants
b3r Mix to quit, such as the installer, sets the event `Local\b3r-mix-quit`.

**The mute sign.** It's an ordinary window that stays on top and lets every click through.
b3r Mix never touches the game. Games that take over the whole screen hide it, and for those
there is the sound.

**Updates.** b3r Mix looks for `latest.json` in the newest
[release](https://github.com/b3r-rbx/b3r-mix/releases). It installs a new version only if the
signature fits to the key that it was built with, and to the version that it says it is.

The settings are in `%APPDATA%\com.b3r.mix\settings.json`.

## Build it on your own PC

Install [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and the Visual Studio Build
Tools with "Desktop development with C++". Then:

```
npm install
npm run dev             # try it
npm run build           # make the installer
cargo test --workspace
npm run test:ui
npm run test:release
```

After changing what `Cargo.toml` asks for, `node tools/licences.mjs` lists the licences again.
`cargo run --example probe -p b3rmix-engine -- list` shows the sound devices, and `probe` can
also play and measure test tones.

## Make a new version

Only b3r can do this.

1. Raise the version in `Cargo.toml`, and write what's new at the top of `release/news.md`. It's
   for the people who use b3r Mix, who see it on the page of the version and after the update.
2. Push to `main`. GitHub then builds the installer, runs all tests and signs it. Until here
   nobody gets it as an update.
3. When [Build](https://github.com/b3r-rbx/b3r-mix/actions/workflows/build.yml) has a green
   tick, open [Release](https://github.com/b3r-rbx/b3r-mix/actions/workflows/release.yml) and
   press **Run workflow**. A minute later it's on the main page, and every b3r Mix finds it.

The [secret](https://github.com/b3r-rbx/b3r-mix/settings/secrets/actions) `SIGNING_KEY` holds
the key that signs every version. `app/update.pub` is its public half.

**Keep a copy of the signing key in a safe place outside GitHub.** Whoever has it can make
updates that every b3r Mix installs. If it's lost, the ones that people already have can never
get an update again, because they only take what this key signed.

## Thanks

Noise removal by [FastEnhancer](https://github.com/aask1357/fastenhancer), as
[faster_enhancer_rs](https://github.com/TanixLu/faster_enhancer_rs), and on older processors by
[nnnoiseless](https://github.com/jneem/nnnoiseless), based on RNNoise. The font is
[IBM Plex](https://github.com/IBM/plex), under the SIL Open Font License. `app/licences.txt` lists
everything else.
