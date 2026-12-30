<div align="center">

<picture>
  <source media="(prefers-color-scheme: light)" srcset=".github/logo-light.svg">
  <img src=".github/logo-dark.svg" width="104" alt="">
</picture>

# Orbit

A free, open source desktop player for Spotify.<br>
Zero telemetry, and far lighter on memory than Spotify.

[Website](https://orbit-music.github.io/orbit/) &nbsp;·&nbsp;
[Download](https://github.com/orbit-music/orbit/releases) &nbsp;·&nbsp;
[Discord](https://discord.gg/vpvwJjPFrs) &nbsp;·&nbsp;
[Build it yourself](CONTRIBUTING.md)

<br>

<picture>
  <source media="(prefers-color-scheme: light)" srcset=".github/orbit-light.png">
  <img src=".github/orbit-dark.png" alt="Orbit's home page, with playlists, liked songs, and the player">
</picture>

</div>

<br>

## Why Orbit

- **Light on memory.** Orbit uses 104 MB where Spotify uses 753 MB, thanks to Rust and
  [GPUI](https://gpui.rs).
- **Zero telemetry.** No tracking, no analytics, and no crash reports.
- **Live lyrics.** The words light up as they are sung.
- **A player that moves.** The progress bar dances along with the music.
- **Made to be yours.** Pick from six themes, or make your own colors and choose any font.
- **Works without Premium.** Orbit can play the songs from YouTube instead.

<sub>Memory measured on a Mac, with both apps just opened and nothing playing.</sub>

## Install

Get the file for your system from [Releases](https://github.com/orbit-music/orbit/releases).

| System | File | The first time |
| :-- | :-- | :-- |
| **macOS**<br>Apple silicon | `.dmg` | Drag Orbit onto the Applications folder and open it once. Then allow it in System Settings, under Privacy & Security. |
| **Windows**<br>64-bit | `.exe` | Run the installer. If Windows warns you, choose More info, then Run anyway. |
| **Debian,&nbsp;Ubuntu**<br>Intel&nbsp;and&nbsp;AMD | `.deb` | Open it, or use `sudo apt install ./Orbit-Music-*.deb`. Needs Debian 12, Ubuntu 22.04, or newer. |
| **Other&nbsp;Linux**<br>Intel&nbsp;and&nbsp;AMD | `.AppImage` | Make it executable and open it. |

macOS and Windows ask because Orbit isn't signed with a paid certificate. On Linux, staying signed
in needs a keyring, such as GNOME Keyring or KWallet.

## Good to know

- **Orbit is not made, approved, or supported by Spotify.** It uses parts of Spotify that are not
  officially open to other apps. It can stop working at any time, and using it may go against
  Spotify's terms.
- **Playing from Spotify needs Premium.** Without it, Orbit plays the songs from YouTube with
  [yt-dlp](https://github.com/yt-dlp/yt-dlp), and offers to set that up for you.
- **All settings are also in a file.** `settings.json` is in `~/.config/orbit-music`, or in
  `%APPDATA%\Orbit Music` on Windows. Editors like Zed and VS Code suggest what you can write in it.

## Contributing

Found a bug, or have an idea? [Open an issue](https://github.com/orbit-music/orbit/issues) or tell
us on [Discord](https://discord.gg/vpvwJjPFrs). [CONTRIBUTING.md](CONTRIBUTING.md) shows how to
build Orbit and work on it.

## License and thanks

Orbit is under the [GPL-3.0](LICENSE) license. You can use, change, and share it, as long as what you
share stays open source under the same license.

It plays music with [our fork](https://github.com/orbit-music/orbit-librespot) of
[librespot](https://github.com/librespot-org/librespot), and most icons are from
[Lucide](https://lucide.dev).

<sub>Copyright (C) 2026 Krixiup. Spotify is a trademark of Spotify AB.</sub>
