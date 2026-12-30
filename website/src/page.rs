//! Everything there is to read on the page.

use maud::{DOCTYPE, Html, html};

use crate::{
    config::{ADDRESS, DISCORD, repository_url},
    github::{Downloads, Person},
    site::{Data, picture_path},
    theme,
};

const TITLE: &str = "Orbit, a desktop player for Spotify";
const SUMMARY: &str = "A free, open source desktop player for Spotify. Zero telemetry, and far \
                       lighter on memory than Spotify's own app.";
const NO_RELEASE: &str = "No releases yet. Orbit is still in development.";
const LOGO: &str = include_str!("../../assets/icons/logo.svg");
/// We wrote these ourselves, as real lyrics belong to someone.
const LYRICS: [&str; 7] = [
    "I folded up the evening",
    "and I threw it at the moon",
    "It came back as a comet",
    "with a paper kind of tune",
    "Turn it up and let it circle",
    "round the ceiling of my room",
    "We will pass again soon",
];
const FONT: &str = "https://fonts.googleapis.com/css2?family=Outfit:wght@400..600&display=swap";

pub fn render(data: &Data) -> Html {
    let downloads = data.downloads.as_ref();
    html! {
        (DOCTYPE)
        html lang="en" {
            (head())
            body {
                a.skip href="#main" { "Skip to the page" }
                (header(data))
                main #main {
                    (hero(downloads))
                    (promises())
                    (listen())
                    (sing())
                    (themes())
                    (local())
                    (people(data))
                    (download(downloads))
                }
                (footer(data))
            }
        }
    }
}

fn head() -> Html {
    let themes = theme::all().to_string();
    html! {
        head {
            meta charset="utf-8";
            meta name="viewport" content="width=device-width, initial-scale=1";
            title { (TITLE) }
            meta name="description" content=(SUMMARY);
            link rel="canonical" href=(ADDRESS);
            meta property="og:title" content=(TITLE);
            meta property="og:description" content=(SUMMARY);
            meta property="og:type" content="website";
            meta property="og:url" content=(ADDRESS);
            meta property="og:image" content={ (ADDRESS) "images/midnight.jpg" };
            meta name="twitter:card" content="summary_large_image";
            link rel="icon" href="images/icon.svg" type="image/svg+xml";
            link rel="stylesheet" href=(FONT);
            style { (Html::from_already_escaped(theme::start())) }
            link rel="stylesheet" href="style.css";
            script #theme-data type="application/json" { (Html::from_already_escaped(themes)) }
            script type="module" src="site.js" {}
        }
    }
}

fn header(data: &Data) -> Html {
    html! {
        header {
            a.brand href="#main" { (logo()) "Orbit" }
            nav aria-label="Orbit elsewhere" { (elsewhere(data)) }
        }
    }
}

/// Without an address, Discord is only there for us to see where it will be.
fn elsewhere(data: &Data) -> Html {
    html! {
        @if !DISCORD.is_empty() {
            a href=(DISCORD) { "Discord" }
        } @else if !data.published {
            span title="The link is still empty in src/config.rs" { "Discord" }
        }
        a href=(repository_url()) { "GitHub" }
    }
}

fn hero(downloads: Option<&Downloads>) -> Html {
    html! {
        section.hero {
            canvas.comet.behind aria-hidden="true" {}
            div.words {
                h1 { "Your music, in\u{a0}its own\u{a0}orbit" }
                p.lead { (SUMMARY) }
                (get(downloads))
            }
            div.stage {
                (window(html! {
                    img #shot src="images/midnight.jpg" width="1280" height="820"
                        alt="Orbit's home page, with playlists, liked songs and the player";
                }))
            }
            canvas.comet.before aria-hidden="true" {}
        }
    }
}

/// The button, which the script makes the right one for the system, and all others.
fn get(downloads: Option<&Downloads>) -> Html {
    html! {
        div.get {
            div.buttons {
                @if downloads.is_some() {
                    a.download href="#download" { (arrow()) span { "See all downloads" } }
                } @else {
                    button.download type="button" disabled { (arrow()) span { "Download" } }
                }
                details.others {
                    summary { "Other systems" }
                    (systems(downloads))
                }
            }
            p.note {
                @if downloads.is_some() { "Free and open source" } @else { (NO_RELEASE) }
            }
        }
    }
}

/// Every file. The script also reads the addresses from here.
fn systems(downloads: Option<&Downloads>) -> Html {
    let address = |pick: fn(&Downloads) -> &String| downloads.map(pick);
    let systems = [
        ("mac", "macOS", ".dmg", address(|files| &files.mac)),
        (
            "windows",
            "Windows",
            ".exe",
            address(|files| &files.windows),
        ),
        ("linux", "Linux", ".AppImage", address(|files| &files.linux)),
        (
            "debian",
            "Debian, Ubuntu",
            ".deb",
            address(|files| &files.debian),
        ),
    ];
    html! {
        ul.systems {
            @for (id, name, ending, address) in systems {
                li {
                    @if let Some(address) = address {
                        a href=(address) data-system=(id) { (name) span { (ending) } }
                    } @else {
                        div { (name) span { (ending) } }
                    }
                }
            }
        }
    }
}

/// What sets Orbit apart. Each of these has to stay true, so check them when the app changes.
fn promises() -> Html {
    html! {
        section.promises {
            div.text { h2 { "Nothing to pay, nothing to hide" } }
            ul {
                li {
                    h3 { "Free" }
                    p {
                        "Orbit costs nothing and shows no ads. Only playing from Spotify itself \
                         needs Premium."
                    }
                }
                li {
                    h3 { "Open source" }
                    p {
                        "Every line is "
                        a href=(repository_url()) { "on GitHub" }
                        ", under the MIT license. Read it, change it, make it better."
                    }
                }
                li {
                    h3 { "Zero telemetry" }
                    p {
                        "No tracking, no analytics, no crash reports. Orbit never tells us what \
                         you do."
                    }
                }
                li {
                    h3 { "Light on memory" }
                    p {
                        "Spotify's app runs a whole web browser. Orbit is made with Rust and GPUI, \
                         and needs far less."
                    }
                }
            }
        }
    }
}

fn listen() -> Html {
    html! {
        section.listen {
            div.text {
                h2 { "See what you hear" }
                p {
                    "The progress bar moves with the sound. Make it livelier or calmer, or turn it "
                    "off. Try it: click anywhere to jump."
                }
            }
            canvas #bars aria-hidden="true" {}
        }
    }
}

fn sing() -> Html {
    html! {
        section.sing {
            div.text {
                h2 { "Sing along" }
                p { "The words light up as they are sung, over colors from the cover." }
            }
            div.lyrics role="img" aria-label="Lyrics in Orbit, lighting up word by word" {
                div.cover {
                    img src="images/comet.png" width="560" height="560" alt="" loading="lazy";
                    strong { "Paper Comet" }
                    span { "Marlow Vane" }
                }
                div.lines {
                    ol {
                        @for line in LYRICS { li { (line) } }
                    }
                }
            }
        }
    }
}

fn themes() -> Html {
    let names = theme::built_in::all().map(|(name, _)| name);
    html! {
        section.themes {
            div.text {
                h2 { "Make it yours" }
                p {
                    "Pick a theme, or change any color to make your own. Try one: this page "
                    "follows along, just like the app."
                }
            }
            div.choices role="group" aria-label="Themes" {
                @for name in names {
                    button type="button" data-theme=(name)
                        aria-pressed=(name == theme::built_in::DEFAULT) {
                        canvas aria-hidden="true" {}
                        (name)
                    }
                }
            }
        }
    }
}

fn local() -> Html {
    html! {
        section.local {
            div.text {
                h2 { "Keep it to yourself" }
                p {
                    "Likes, playlists and your profile can stay on your computer and never reach "
                    "Spotify. Changed your mind? Send them over, or undo them all."
                }
            }
            div.setting {
                div {
                    strong #save-name { "Save to Spotify" }
                    p #save-detail aria-live="polite"
                        data-on="Your likes, playlists and profile are on all your devices" {
                        "New likes, playlists and profile changes stay in Orbit"
                    }
                }
                button.switch #save type="button" role="switch" aria-checked="false"
                    aria-labelledby="save-name" {}
            }
        }
    }
}

fn people(data: &Data) -> Html {
    html! {
        section.people {
            div.text {
                h2 { "Made by people like you" }
                p {
                    "Fix a bug, add an idea, or just tell us what is missing."
                }
            }
            ul.faces {
                @for person in &data.people { li { (face(person)) } }
                li {
                    a.you href=(repository_url()) {
                        span.picture { (plus()) }
                        span.name { "You?" }
                    }
                }
            }
            p.thanks {
                "Built on "
                a href="https://github.com/librespot-org/librespot" { "librespot" } ", "
                a href="https://gpui.rs" { "GPUI" } " and "
                a href="https://lucide.dev" { "Lucide" } "."
            }
        }
    }
}

fn face(person: &Person) -> Html {
    html! {
        a href=(person.url) {
            @if person.picture.is_some() {
                img.picture src=(picture_path(person)) width="56" height="56" alt="" loading="lazy";
            } @else {
                span.picture { (logo()) }
            }
            span.name { (person.name) }
        }
    }
}

fn download(downloads: Option<&Downloads>) -> Html {
    html! {
        section.download-all #download {
            div.text {
                h2 { "Bring Orbit home" }
                @if let Some(files) = downloads {
                    p { "Version " (files.version) ". You need a Spotify account." }
                } @else {
                    p { (NO_RELEASE) }
                }
            }
            (systems(downloads))
            div.help {
                p {
                    "Orbit isn't signed yet, so your system may warn you the first time you open "
                    "it."
                }
                (first_time("On a Mac", html! {
                    "Needs Apple silicon (M1 or newer). Drag Orbit onto the Applications folder and "
                    "open it once. Then allow it in System Settings, under Privacy & Security."
                }))
                (first_time("On Windows", html! {
                    "Needs 64-bit Windows. Run the installer. If Windows warns you, choose More "
                    "info, then Run anyway."
                }))
                (first_time("On Linux", html! {
                    "For 64-bit Intel and AMD. On Ubuntu 22.04, Debian 12 or newer, open the .deb. "
                    "Anywhere else, make the .AppImage executable and open it."
                }))
            }
        }
    }
}

fn first_time(system: &str, steps: Html) -> Html {
    html! {
        details name="first-time" {
            summary { (system) }
            p { (steps) }
        }
    }
}

fn footer(data: &Data) -> Html {
    html! {
        footer {
            p {
                "Orbit is not made, approved, or supported by Spotify. Spotify is a trademark of "
                "Spotify AB. The music on this page is made up."
            }
            nav aria-label="More" {
                (elsewhere(data))
                a href={ (repository_url()) "/blob/main/LICENSE" } { "MIT license" }
            }
        }
    }
}

/// The app's window. The picture comes without its buttons.
fn window(content: Html) -> Html {
    html! {
        div.window {
            span.lights aria-hidden="true" { i {} i {} i {} }
            (content)
        }
    }
}

fn logo() -> Html {
    Html::from_already_escaped(LOGO.into())
}

fn arrow() -> Html {
    icon("M12 4v11m-5-5 5 5 5-5M5 20h14")
}

fn plus() -> Html {
    icon("M5 12h14M12 5v14")
}

fn icon(path: &str) -> Html {
    html! {
        svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { path d=(path) {} }
    }
}
