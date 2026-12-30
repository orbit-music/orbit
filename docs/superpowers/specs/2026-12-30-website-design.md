# Orbit's website

A one-page site where people read about Orbit and download it.

## Why

Orbit can only be found and downloaded through GitHub, which suits programmers but not most people
who listen to music. The site should make someone want Orbit within a few seconds, and give them the
right file with one click.

**Goals**

- Clean, but good to look at, and it tells a story as you scroll.
- The real app is on screen straight away.
- One download button that already knows your system.
- Contributors and Discord have a place.
- Written in Rust where that makes sense.

**Not in the first version:** a blog, documentation pages, accounts, statistics about visitors,
other languages, Orbit itself running in the browser.

**It has failed if** it looks like a template, promises something Orbit can't do, looks as if Spotify
made it, or the download button leads nowhere.

## Decided by krixiup

- A Rust program generates the page, and GitHub Pages hosts it.
- It can be viewed on this computer while we work on it.
- A custom domain can be added.
- The download button detects the system and takes the file from GitHub's releases: `.dmg` for macOS,
  `.exe` for Windows, one of the Linux files for Linux.
- The Discord link stays blank until krixiup adds it.
- A contributors section.
- The download comes first on the page, like in good marketing.
- While there is no release, the site says so, and that Orbit is still in development.
- TypeScript instead of JavaScript.
- Simple, but visually appealing and well laid out.

## Ways to build it

| | Good | Bad |
| --- | --- | --- |
| **Rust generates plain pages (chosen)** | Fast, easy to find through search, works on phones | Still needs CSS and a little TypeScript |
| Leptos or Dioxus | The interactive parts are Rust too | Bigger download, more than one page needs |
| GPUI in the browser | Looks exactly like the app | Heavy, poor for search, phones and screen readers |

## The page

One idea holds it together: a comet of dots, like the one in the `.dmg` window. It circles the app at
the top of the page, and moves along as you scroll. Everything below it stays quiet.

1. **Download.** The first thing anyone sees: a short headline, one sentence and the download button,
   with every other system one click away in the same place. Right below it, a large picture of the
   real app window. Above it only Orbit's name and links to Discord and GitHub.
2. **Listen.** The visualizer in the progress bar, moving. Playing with Spotify Premium, or free.
3. **Sing along.** Lyrics that light up word by word, with lines we wrote ourselves.
4. **Make it yours.** The six themes from the app. Choosing one recolors the whole site and the
   pictures of the app. This is the part people should remember.
5. **Keep it local.** Changes can stay on your computer and never reach Spotify.
6. **Contributors.** Pictures and names from GitHub, an invitation to join, and thanks to librespot,
   GPUI and Lucide.
7. **Download, once more.** The same button for people who read to the end, and what to do when macOS
   or Windows warns that the app is not signed.
8. **Bottom.** Links, the GPL-3.0 license, and: "Orbit is not made, approved, or supported by Spotify."

The look is "B: Comet", chosen by krixiup from three: centered, the typeface Outfit, and a comet of
dots that circles the app window, behind and in front of it. In front of the window it is fainter.

**Pictures** come from the real app with made-up songs, artists and covers. No real album covers,
real lyrics or Spotify logo.

**Movement** follows the visitor's scrolling or clicks. With "reduce motion" on, nothing moves by
itself. The page works on phones, with a keyboard and with a screen reader.

## The download button

| Visitor | Button | Below it |
| --- | --- | --- |
| Mac | Download for Mac → `…-mac-arm64.dmg` | "For Macs with Apple silicon (M1 or newer)" |
| Windows | Download for Windows → `…-windows-x64-setup.exe` | "Windows, 64-bit" |
| Linux | Download for Linux → `…-linux-x86_64.AppImage` | A link to the `.deb` for Debian and Ubuntu |
| Phone or tablet | See all downloads | "Orbit is for computers" |
| Unknown, or no JavaScript | See all downloads | |

- "Other systems" is always next to it and opens the full list right there.
- The AppImage is the main Linux file because it works on nearly every distribution, and a browser
  can't reliably tell which one it is on.
- There is no version for Intel Macs, and Safari doesn't say which kind of Mac it is on. That is why
  the button says who it is for.
- Files are matched by their ending (`.dmg`, `.exe`, `.AppImage`, `.deb`), as the version is in the
  name. The links go straight to the newest release, and nothing is stored on the site itself.
- While there is no release, the button is there but greyed out, and below it stands: "No releases
  yet. Orbit is still in development." It starts working by itself with the first release.

## How it works

It lives in `website/` in the Orbit repo, as a Rust package of its own, so the app's build and its
list of libraries stay as they are.

- `cargo run` in `website/` builds the page and shows it at `http://localhost:4000`. It asks GitHub
  for nothing and shows the page without a release. `cargo run -- --example-release` shows it with
  one, to try the button.
- `cargo run -- build` writes the finished site to `website/dist`, which git ignores. It asks GitHub
  for the newest release and the contributors. If GitHub doesn't answer, the build fails and the site
  that is already online stays.
- The HTML is written with `maud`. There is one CSS file and one small TypeScript file for the
  system, the themes and the ring.
- Browsers only run JavaScript, so the Rust program turns the TypeScript into it with `oxc` during
  the build. Nobody needs Node. `deno check` finds type mistakes, here and before publishing.
- Theme colors come straight from the app's `src/theme/built_in.rs`, so the two can't differ.
- The Discord link is one empty line in the site's settings. While it is empty, "Discord" is visible
  on this computer but does nothing, and it is left out of the published site.
- Contributor pictures are saved into the site during the build, so visitors' browsers don't load
  them from elsewhere. Bots are left out.

### Publishing

A new GitHub workflow builds the site and puts it on GitHub Pages:

- when something in `website/` changes on `main`,
- when the Release workflow has published a version (it starts the site's workflow as its last step,
  since a release made by a workflow doesn't start other workflows),
- once a day, for new contributors,
- by hand.

It does nothing until the repo's variable `PUBLISH_WEBSITE` is `true`, because GitHub Pages isn't
available while the repo is private.

### Domain

The site starts at `https://orbit-music.github.io/orbit/`. A custom domain is added later in the
repo's Pages settings and at the company that sells the domain, with HTTPS. The site's address is one
line in its settings, and links inside the page work with either address.

## Before it can go online

These are krixiup's decisions, and none of them stop us from building it:

- The repo has to be public for free GitHub Pages and for the downloads.
- There has to be a first release. The Windows installer, `.deb` and AppImage are untested so far.
- Whether the public version of Orbit keeps playback through YouTube. If not, "Listen" only talks
  about Premium.
- Buying a domain, and the Discord link.

## How we know it works

- Tests: the right file is picked from a release, a release with a missing file fails the build, no
  release gives the greyed out button and its text, no empty links in the published site.
- By eye: large window, small window and phone, all six themes, keyboard only, reduced motion.
- System detection: with the browser reporting macOS, Windows, Linux, iPhone, iPad and Android.
  An iPad says it is a Mac, so it is told apart by its touch screen.

## Left to whoever builds it

Spacing, type sizes, how the ring is drawn, how files are split up, and the wording of the smaller
texts, in the plain style the app uses.
