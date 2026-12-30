<img src=".github/icon.png" width="128" alt="">

# Orbit Music

A clean, fast desktop music client for Spotify, written in Rust with
[GPUI](https://gpui.rs).

> [!IMPORTANT]
> Orbit is not made, approved, or supported by Spotify. It uses parts of Spotify that are not
> officially open to other apps, so it can stop working at any time, and using it may go against
> Spotify's terms. Playing music needs Spotify Premium, or else
> [yt-dlp](https://github.com/yt-dlp/yt-dlp), which gets the audio from YouTube and which Orbit
> offers to download.

## Install

Download Orbit for your system from [Releases](https://github.com/orbit-music/orbit/releases).

- **macOS** (Apple silicon): open the `.dmg` and drag Orbit onto the Applications folder. macOS
  blocks it the first time, because the app is not signed with an Apple developer certificate.
  Allow it in System Settings → Privacy & Security.
- **Windows** (64-bit): run the `.exe`, which needs no administrator. Windows may warn you about it
  the first time, because the app is not signed. Choose More info → Run anyway.
- **Debian and Ubuntu** (64-bit Intel and AMD): open the `.deb`, or install it with
  `sudo apt install ./Orbit-Music-*.deb`. It needs Ubuntu 22.04, Debian 12 or newer.
- **Other Linux** (64-bit Intel and AMD): make the `.AppImage` executable and open it. Nothing has
  to be installed.

On Linux, staying signed in needs a keyring, such as GNOME Keyring or KWallet.

## Settings

Under Theme in the settings window you choose a theme and a font, and change any color to make a
theme of your own.

Everything there is also in a file called `settings.json`. It is in `~/.config/orbit-music`, or in
`%APPDATA%\Orbit Music` on Windows. Editors like Zed and VS Code suggest what you can write in it,
such as the fonts on your computer, and point out mistakes.

## Build it yourself

You need [Rust](https://rustup.rs) and your system's build tools: Xcode's command line tools on
macOS, Visual Studio's C++ build tools on Windows, and on Debian or Ubuntu:

```sh
sudo apt-get install build-essential pkg-config libasound2-dev libfontconfig-dev libssl-dev \
  libwayland-dev libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev
```

```sh
cargo run                # try it
ORBIT_ONBOARDING=1 cargo run  # try the steps for new people again
cargo test               # run the tests
scripts/mac-app.sh       # build Orbit.app
scripts/mac-dmg.sh       # build the .dmg, which needs pipx
scripts/windows-app.ps1  # build the .exe installer, which needs Inno Setup
scripts/linux-app.sh     # build the .deb and the AppImage, on Debian or Ubuntu
```

To publish a release, change `version` in `Cargo.toml`, commit it, and push a tag with the same
version, such as `v0.1.0`. GitHub then builds the app for every system and adds it to Releases.

## Website

The website is in [`website`](website), and is written in Rust too:

```sh
cd website
cargo run                       # look at it on http://localhost:4000
cargo run -- --example-release  # the same, as if there was a release
cargo test                      # run the tests
```

The Discord link and the address of the site are in `website/src/config.rs`.

## Thanks

Orbit plays music with [our fork](https://github.com/orbit-music/orbit-librespot) of
[librespot](https://github.com/librespot-org/librespot). Most icons are from
[Lucide](https://lucide.dev).

Copyright (C) 2026 Krixiup. Orbit is under the [GPL-3.0 license](LICENSE): you can use, change and
share it, as long as what you share stays open source under the same license.

Spotify is a trademark of Spotify AB.
