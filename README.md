# b3r Mix

A simple audio mixer for streaming and gaming on Windows. It makes three separate mixes: one
for your headphones, one for your stream, and one for your friends in voice chat.

[The page for the people who use it](release/page/README.md) says what it does and how to
install it. They get it from [b3r-mix-releases](https://github.com/b3r-rbx/b3r-mix-releases),
which is public. This repository with the code is private.

![The mixer](release/page/mixer.png)

## Make a new version

1. Raise the version in `Cargo.toml`, and write what's new in `release/news.md`.
2. Push to `main`. GitHub then builds the installer, runs all tests and signs it. Until here
   nobody else gets it.
3. When [Build](../../actions/workflows/build.yml) has a green tick, open
   [Release](../../actions/workflows/release.yml) and press **Run workflow**. A minute later
   it's public, and every b3r Mix finds it as an update.

Two [secrets](../../settings/secrets/actions) are needed for that:

| Secret | What it is |
|---|---|
| `SIGNING_KEY` | The key that signs every version. `app/update.pub` is its public half |
| `RELEASES_TOKEN` | A [GitHub token](https://github.com/settings/personal-access-tokens) that may change the contents of `b3r-mix-releases`, and nothing else |

**Keep a copy of the signing key in a safe place outside GitHub.** Whoever has it can make
updates that every b3r Mix installs. If it's lost, the ones that people already have can never
get an update again, because they only take what this key signed.

## How it works

| Folder | What it holds |
|---|---|
| `crates/engine` | The audio, in Rust. Talks to Windows through WASAPI and mixes every 2.5 ms |
| `app` | The Windows app around it, made with Tauri: settings, hotkeys, warnings, updates and the window |
| `ui` | The screens, in plain HTML, CSS and JavaScript |
| `release` | The public page, what's new, and what publishes a version |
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

**Updates.** b3r Mix looks for `latest.json` in the newest public release. It installs a new
version only if the signature fits to the key that it was built with, and to the version that
it says it is.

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

## Thanks

Noise removal by [nnnoiseless](https://github.com/jneem/nnnoiseless), based on RNNoise. The font
is [IBM Plex](https://github.com/IBM/plex), under the SIL Open Font License. `app/licences.txt`
lists everything else.
