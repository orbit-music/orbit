# Working on Orbit

Bug reports, ideas, and pull requests are all welcome. For something big, please
[open an issue](https://github.com/orbit-music/orbit/issues) or ask on
[Discord](https://discord.gg/vpvwJjPFrs) first.

## Run it

You need [Rust](https://rustup.rs) and your system's build tools:

- **macOS:** Xcode's command line tools
- **Windows:** Visual Studio's C++ build tools
- **Debian and Ubuntu:**

  ```sh
  sudo apt-get install build-essential pkg-config libasound2-dev libfontconfig-dev libssl-dev \
    libwayland-dev libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev
  ```

Then:

```sh
cargo run
```

To see the steps for new people again:

```sh
ORBIT_ONBOARDING=1 cargo run
```

## Before a pull request

```sh
cargo fmt
cargo clippy
cargo test
```

## Build the app

| Command | What it makes | Needs |
| :-- | :-- | :-- |
| `scripts/mac-app.sh` | `Orbit.app` | macOS |
| `scripts/mac-dmg.sh` | the `.dmg` | macOS and pipx |
| `scripts/windows-app.ps1` | the `.exe` installer | Windows and Inno Setup |
| `scripts/linux-app.sh` | the `.deb` and the `.AppImage` | Debian or Ubuntu |

## The website

It is in [`website`](website), and is written in Rust too:

```sh
cd website
cargo run
```

Then open http://localhost:4000. `cargo run -- --example-release` shows it as if there was a release.
The Discord link and the address of the site are in `website/src/config.rs`.

## Publish a release

Change `version` in `Cargo.toml`, commit it, and push a tag with the same version, such as `v0.1.0`.
GitHub then builds the app for every system and adds it to Releases.
