<img src=".github/icon.png" width="128" alt="">

# Orbit Music

A clean, fast desktop music client for Spotify, written in Rust with
[GPUI](https://gpui.rs).

> [!IMPORTANT]
> Orbit is not made, approved or supported by Spotify. It uses parts of Spotify that are not
> officially open to other apps, so it can stop working at any time, and using it may go against
> Spotify's terms. Playing music needs Spotify Premium.

## Install

Orbit runs on Macs with Apple silicon.

1. Download the zip from [Releases](https://github.com/orbit-music/orbit/releases) and open it.
2. Move Orbit to your Applications folder and open it.
3. macOS blocks it the first time, because the app is not signed with an Apple developer
   certificate. Allow it in System Settings → Privacy & Security.

## Settings

Everything in the settings window is also in `~/.config/orbit-music/settings.json`, along with
themes you can change.

## Build it yourself

You need [Rust](https://rustup.rs) and Xcode's command line tools.

```sh
cargo run              # try it
cargo test             # run the tests
scripts/mac-app.sh     # build Orbit.app
```

To publish a release, change `version` in `Cargo.toml`, commit it, and push a tag with the same
version, such as `v0.1.0`. GitHub then builds the app and adds it to Releases.

## Thanks

Orbit plays music with [our fork](https://github.com/orbit-music/orbit-librespot) of
[librespot](https://github.com/librespot-org/librespot). Most icons are from
[Lucide](https://lucide.dev).

Orbit is under the [MIT license](LICENSE). Spotify is a trademark of Spotify AB.
