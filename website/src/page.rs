//! Everything there is to read on the page.

use maud::{DOCTYPE, Html, html};

use crate::{
    config::{ADDRESS, DISCORD, MEMORY, repository_url},
    github::{Downloads, File, Person, Published},
    news::{self, News},
    site::{Data, picture_path},
    songs::Song,
    theme,
};

/// In links that people share. The tab only says "Orbit".
const TITLE: &str = "Orbit, a desktop player for Spotify";
/// Two sentences, each on its own line where there is room.
const SUMMARY: [&str; 2] = [
    "A free, open source desktop player for Spotify.",
    "Zero telemetry, and far lighter on memory than Spotify.",
];
/// The picture that other apps show with a link.
pub const PREVIEW: &str = "images/midnight.jpg";
pub const PRIVACY: &str = "privacy.html";
pub const NEWS: &str = "news.html";
const NO_RELEASE: &str = "No releases yet. Orbit is still in development.";
const LOGO: &str = include_str!("../../assets/icons/logo.svg");
const DISCORD_LOGO: &str = "M20.317 4.37a19.791 19.791 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.865-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.736 19.736 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.058a.082.082 0 0 0 .031.056 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.874-1.295 1.226-1.994a.076.076 0 0 0-.041-.106 13.107 13.107 0 0 1-1.872-.892.077.077 0 0 1-.008-.128c.126-.094.252-.192.372-.291a.074.074 0 0 1 .077-.01c3.928 1.793 8.18 1.793 12.062 0a.074.074 0 0 1 .078.009c.12.099.246.198.373.292a.077.077 0 0 1-.006.128 12.299 12.299 0 0 1-1.873.891.077.077 0 0 0-.041.107c.36.698.772 1.363 1.225 1.993a.076.076 0 0 0 .084.029 19.839 19.839 0 0 0 6.002-3.03.077.077 0 0 0 .032-.055c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.029zM8.02 15.331c-1.183 0-2.157-1.086-2.157-2.419s.955-2.419 2.157-2.419c1.21 0 2.176 1.095 2.157 2.419 0 1.333-.956 2.419-2.157 2.419zm7.975 0c-1.183 0-2.157-1.086-2.157-2.419s.955-2.419 2.157-2.419c1.21 0 2.176 1.095 2.157 2.419 0 1.333-.946 2.419-2.157 2.419z";
const GITHUB_LOGO: &str = "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12";
/// Each line, and for how many seconds each of its words is sung. A line without words is a pause.
///
/// They say what the lyrics do, as the words of the song on the cover belong to someone.
const LYRICS: [(&str, &[f32]); 11] = [
    ("This line lights up", &[0.3, 0.4, 0.6, 1.1]),
    ("One word at a time", &[0.35, 0.5, 0.2, 0.15, 1.2]),
    ("The next one waits", &[0.25, 0.5, 0.35, 1.2]),
    ("Until it gets its turn", &[0.45, 0.2, 0.4, 0.25, 1.2]),
    ("", &[3.4]),
    ("Sing along", &[0.7, 2.]),
    ("Colors from the cover", &[0.6, 0.35, 0.2, 1.3]),
    ("Glow behind the words", &[0.6, 0.5, 0.2, 1.3]),
    ("Turn it up", &[0.5, 0.3, 1.5]),
    ("You know this one", &[0.35, 0.5, 0.4, 1.6]),
    ("", &[2.6]),
];
const FONT: &str = "https://fonts.googleapis.com/css2?family=Outfit:wght@400..600&display=swap";

pub fn render(data: &Data) -> Html {
    let downloads = data.downloads.as_ref();
    html! {
        (DOCTYPE)
        html lang="en" {
            (head(TITLE, &SUMMARY.join(" "), "", true))
            body {
                a.skip href="#main" { "Skip to the page" }
                (header(data, "#main"))
                main #main {
                    (hero(data))
                    (promises())
                    (memory())
                    (open_source(data))
                    (features())
                    (sing())
                    (themes())
                    (people(data))
                    (questions())
                    (download(downloads))
                }
                (footer(data))
            }
        }
    }
}

/// What Orbit and this site do with what they know about people. All of it has to be true, so check it
/// when the app talks to someone new or keeps something else.
pub fn render_privacy(data: &Data) -> Html {
    let description = "Orbit collects nothing about you. This is what stays on your computer, and who \
                       the app talks to.";
    html! {
        (DOCTYPE)
        html lang="en" {
            (head("Privacy Policy – Orbit", description, PRIVACY, false))
            body {
                a.skip href="#main" { "Skip to the page" }
                (header(data, "./"))
                main #main { (privacy()) }
                (footer(data))
            }
        }
    }
}

/// What is new in the newest version, and in those before. `None` before the first release.
pub fn render_news(data: &Data) -> Option<Html> {
    let mut versions = news::released(&data.versions).into_iter();
    let (newest, published) = versions.next()?;
    let title = format!("What's new in Orbit {}", newest.version);
    let description = match &newest.features[..] {
        [] => "Everything that is new in Orbit, version by version.".to_owned(),
        features => {
            let titles: Vec<_> = features.iter().map(|one| one.title.as_str()).collect();
            format!("{}, and more.", titles.join(", "))
        }
    };
    Some(html! {
        (DOCTYPE)
        html lang="en" {
            (head(&title, &description, NEWS, false))
            body {
                a.skip href="#main" { "Skip to the page" }
                (header(data, "./"))
                main #main.whats-new {
                    div.version {
                        picture {
                            source media="(max-width: 600px)" srcset="images/comet-small.png"
                                width="750" height="380";
                            img src="images/comet-wide.png" width="2000" height="560" alt="";
                        }
                        h1 { "Orbit " (newest.version) }
                        (day(published))
                    }
                    (changes(&newest))
                    div.get-it {
                        a.download href="./#download" { (arrow()) span { "Download" } }
                        a href=(published.address) { "View on GitHub" }
                    }
                    @if versions.len() > 0 {
                        div.earlier {
                            h2 { "Earlier versions" }
                            @for (news, published) in versions {
                                details {
                                    summary { span { (news.version) " " (day(published)) } }
                                    (changes(&news))
                                }
                            }
                        }
                    }
                }
                (footer(data))
            }
        }
    })
}

fn changes(news: &News) -> Html {
    let new = if news.features.is_empty() {
        "New"
    } else {
        "Also new"
    };
    let only_better = news.features.is_empty() && news.new.is_empty();
    let better = if only_better { "Fixes" } else { "Better" };
    html! {
        @for feature in &news.features {
            div.feature {
                h2 { (feature.title) }
                p { (feature.text) }
                img src={ "images/" (feature.picture) } width=(feature.size[0]) height=(feature.size[1]) alt=(feature.shows) loading="lazy";
            }
        }
        @if !news.new.is_empty() || !news.better.is_empty() {
            div.changes {
                @if !news.new.is_empty() {
                    div {
                        h3 { (new) }
                        ul { @for change in &news.new { li { strong { (change.title) } (change.text) } } }
                    }
                }
                @if !news.better.is_empty() {
                    div {
                        h3 { (better) }
                        ul { @for change in &news.better { li { (change) } } }
                    }
                }
            }
        }
        @if let Some(note) = &news.note { p.remark { (note) } }
    }
}

/// Such as "December 31, 2026".
fn day(published: &Published) -> Html {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let parts: Vec<usize> = published.day.split('-').flat_map(str::parse).collect();
    let written = match parts[..] {
        [year, month @ 1..=12, day] => format!("{} {day}, {year}", MONTHS[month - 1]),
        _ => published.day.clone(),
    };
    html! { time datetime=(published.day) { (written) } }
}

fn privacy() -> Html {
    html! {
        article.policy {
            h1 { "Privacy Policy" }
            p.date { "Last changed on 30 December 2026" }
            p {
                "We collect nothing about you. Orbit has no accounts of its own, no ads, no "
                "analytics and no crash reports, and we run no server that it could send anything to."
            }

            h2 { "What stays on your computer" }
            ul {
                li {
                    strong { "Your sign-in. " }
                    "You sign in on Spotify's own page, and Orbit never sees your password. What "
                    "keeps you signed in is in your computer's password store."
                }
                li {
                    strong { "Your settings, " }
                    "and the likes, playlists, and profile changes that you choose to keep in Orbit."
                }
                li {
                    strong { "Songs from YouTube, " }
                    "so that they start faster the next time. You can clear them in the settings."
                }
            }

            h2 { "Who Orbit talks to" }
            p {
                "Orbit gets music and lyrics from others, directly from your computer. Like every "
                "website you visit, they see your IP address, and their own privacy policies apply."
            }
            ul {
                li {
                    strong { "Spotify, " }
                    "for your account, library, search, and music. Spotify knows what you do there, "
                    "as it does with its own app."
                }
                li {
                    strong { "YouTube, " }
                    "only if you play music from there. It gets the title, artists, and album of the "
                    "song to find it. Orbit doesn't sign you in to YouTube."
                }
                li {
                    strong { "LRCLIB and the AMLL collection on GitHub, " }
                    "when you open the lyrics. They only learn which song it is."
                }
                li {
                    strong { "GitHub, " }
                    "when you check for updates, and to download yt-dlp and keep it up to date if "
                    "you play music from YouTube."
                }
            }

            h2 { "This website" }
            p {
                "We use no cookies and don't count visitors. The site is on GitHub Pages, which "
                "keeps the IP addresses of visitors for security, and its font comes from Google, "
                "which sees your IP address too."
            }

            h2 { "Changes and questions" }
            p {
                "If something here changes, this page changes with it. Its history is "
                a href=(repository_url()) { "on GitHub" }
                ", and that's also where you can ask us anything."
            }
        }
    }
}

/// `file` is what comes after the address of the site.
fn head(title: &str, description: &str, file: &str, scripted: bool) -> Html {
    let address = format!("{ADDRESS}{file}");
    html! {
        head {
            meta charset="utf-8";
            meta name="viewport" content="width=device-width, initial-scale=1";
            title { @if title == TITLE { "Orbit" } @else { (title) } }
            meta name="description" content=(description);
            link rel="canonical" href=(address);
            meta property="og:title" content=(title);
            meta property="og:description" content=(description);
            meta property="og:type" content="website";
            meta property="og:url" content=(address);
            meta property="og:image" content={ (ADDRESS) (PREVIEW) };
            meta name="twitter:card" content="summary_large_image";
            link rel="icon" href="images/planet.svg" type="image/svg+xml";
            link rel="stylesheet" href=(FONT);
            style { (Html::from_already_escaped(theme::start())) }
            link rel="stylesheet" href="style.css";
            @if scripted {
                script #theme-data type="application/json" {
                    (Html::from_already_escaped(theme::all().to_string()))
                }
                script type="module" src="site.js" {}
            }
        }
    }
}

fn header(data: &Data, home: &str) -> Html {
    html! {
        header {
            a.brand href=(home) { (logo()) "Orbit" }
            nav aria-label="Orbit elsewhere" { (elsewhere(data, true)) }
        }
    }
}

/// Without an address, Discord is only there for us to see where it will be.
fn elsewhere(data: &Data, counted: bool) -> Html {
    html! {
        @if !DISCORD.is_empty() {
            a href=(DISCORD) { "Discord" }
        } @else if !data.published {
            span title="The link is still empty in src/config.rs" { "Discord" }
        }
        a href=(repository_url()) {
            "GitHub"
            @if counted { (count(data.counts.stars, star(), "stars")) }
        }
    }
}

fn hero(data: &Data) -> Html {
    let downloads = data.downloads.as_ref();
    // On GitHub if nothing was written about this version.
    let news = |files: &Downloads| {
        let newest = news::released(&data.versions).into_iter().next();
        match newest {
            Some((news, _)) if news.version == files.version => NEWS.to_owned(),
            _ => files.news.clone(),
        }
    };
    html! {
        section.hero {
            canvas.comet.behind aria-hidden="true" {}
            div.words {
                @if let Some(files) = downloads {
                    a.news href=(news(files)) {
                        "Orbit " (files.version) " is out"
                        span { "See what's new" }
                    }
                }
                h1 { "Your music, in\u{a0}its own\u{a0}orbit" }
                p.lead { (SUMMARY[0]) " " br; (SUMMARY[1]) }
                (get(downloads))
            }
            div.stage {
                (window(html! {
                    img #shot src="images/midnight.jpg" width="1280" height="820"
                        alt="Orbit's home page, with playlists, liked songs, and the player";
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
                    (systems(downloads, false))
                }
            }
            p.note {
                @if downloads.is_some() { "Free and open source" } @else { (NO_RELEASE) }
            }
        }
    }
}

/// Every file. The script also reads the addresses from here.
fn systems(downloads: Option<&Downloads>, detailed: bool) -> Html {
    let file = |pick: fn(&Downloads) -> &File| downloads.map(pick);
    let systems = [
        ("mac", "macOS", ".dmg", apple(), file(|files| &files.mac)),
        (
            "windows",
            "Windows",
            ".exe",
            windows(),
            file(|files| &files.windows),
        ),
        (
            "linux",
            "Linux",
            ".AppImage",
            penguin(),
            file(|files| &files.linux),
        ),
        (
            "debian",
            "Debian, Ubuntu",
            ".deb",
            swirl(),
            file(|files| &files.debian),
        ),
    ];
    let label = |name: &str, ending: &str, logo: &Html, size: Option<u64>| {
        html! {
            @if detailed { (logo) }
            (name)
            span {
                (ending)
                @if let (true, Some(size)) = (detailed, size) { ", " (megabytes(size)) " MB" }
            }
        }
    };
    html! {
        ul.systems {
            @for (id, name, ending, logo, file) in &systems {
                li {
                    @if let Some(file) = file {
                        a href=(file.address) data-system=(id) {
                            (label(name, ending, logo, Some(file.size)))
                        }
                    } @else {
                        div { (label(name, ending, logo, None)) }
                    }
                }
            }
        }
    }
}

/// As computers count them when they download something, and never 0.
fn megabytes(bytes: u64) -> u64 {
    (bytes + 500_000).max(1_000_000) / 1_000_000
}

/// What sets Orbit apart. Each of these has to stay true, so check them when the app changes.
fn promises() -> Html {
    html! {
        section.promises {
            div.text { h2 { "Nothing to pay, nothing to hide" } }
            ul {
                li {
                    (gift())
                    h3 { "Free" }
                    p {
                        "Orbit costs nothing and shows no ads. Only playing from Spotify itself \
                         needs Premium."
                    }
                }
                li {
                    (code())
                    h3 { "Open source" }
                    p {
                        "Every line is "
                        a href=(repository_url()) { "on GitHub" }
                        ", under the GPL-3.0 license. Read it, change it, make it better."
                    }
                }
                li {
                    (unseen())
                    h3 { "Zero telemetry" }
                    p {
                        "No tracking, no analytics, no crash reports. Even your likes and \
                         playlists can stay on your computer."
                    }
                }
                li {
                    (feather())
                    h3 { "Light on memory" }
                    p {
                        "Spotify runs a whole web browser. Orbit is made with Rust and GPUI, using \
                         far less memory."
                    }
                }
            }
        }
    }
}

fn memory() -> Html {
    let orbits = ORBITS.len() as u32;
    html! {
        section.memory {
            div.text {
                h2 { "Seven Orbits in one Spotify" }
                p { "Even all seven together use less memory than Spotify does." }
            }
            // The script opens them one by one and fills the bar.
            div.windows aria-hidden="true" {
                @for (ix, view) in ORBITS.iter().enumerate() {
                    div style={ "--ix:" (ix) } {
                        (window(html! {
                            img data-view=(view) src={ "images/" (view) "-midnight.jpg" }
                                width="1280" height="820" alt="" loading="lazy";
                        }))
                    }
                }
            }
            div.meter data-orbit=(MEMORY.orbit) data-spotify=(MEMORY.spotify)
                style={ "--part:" (orbits * MEMORY.orbit * 100 / MEMORY.spotify) "%" } {
                p {
                    b.together { (orbits) " Orbits" }
                    " "
                    span.sum { (orbits * MEMORY.orbit) " MB" }
                }
                p { b { "Spotify" } " " (MEMORY.spotify) " MB" }
            }
            p.measured { "Measured on a Mac, with both apps just opened and nothing playing." }
        }
    }
}

/// What each Orbit shows, as many as fit in the memory that Spotify uses. The title says how many.
/// There is a picture of each in every theme.
const ORBITS: [&str; 7] = ["flash", "search", "artists", "ella", "week", "lana", "home"];

/// What it means for people, most of whom don't read code.
fn open_source(data: &Data) -> Html {
    html! {
        section.open {
            h2 { "Open source, " br; "so it's yours too" }
            p { "See how it works, change what you like, and make it your own." }
            a.github href=(repository_url()) {
                (github())
                "View on GitHub"
                (count(data.counts.stars, star(), "stars"))
            }
            // Everyone's own Orbit. Midnight and Graphite have the same colors, so only one is here.
            div.planets aria-hidden="true" {
                @for theme in ["Aurora", "Midnight", "Dusk", "Ember", "Daylight"] {
                    canvas data-colors=(theme) {}
                }
            }
        }
    }
}

/// What people can do with Orbit, each with the part of the app where they do it. All of it has to
/// be there, so check it when the app changes.
fn features() -> Html {
    // Not among the covers in the picture of the app.
    let video_games = html! { i.art style="background:url(images/video-games.jpg) 0/cover" {} };
    html! {
        section.features {
            div.text {
                h2 { "Made for how you listen" }
                p { "The things you do every day, made quick and simple." }
            }
            ul {
                (feature("Swipe a song", "One way adds it to your queue, and the other way likes it.", html! {
                    div.swipe.queue { (list_end()) (song("In the End", "Linkin Park", cover(LINKIN_PARK), html! {})) }
                    div.swipe.like { (song("Video Games", "Lana Del Rey", video_games, html! {})) (heart()) }
                }))
                (feature("Line up what's next", "See what plays next, and drag songs into the order you \
                    want.", html! {
                    (song("Choosin' Texas", "Ella Langley", cover(TEXAS), html! { span { "3:52" } }))
                    div.lifted { (song("Starboy", "The Weeknd", cover(STARBOY), html! { span { "3:50" } })) }
                }))
                (feature("Make your own playlists", "Give them a name and a cover, and add songs from \
                    anywhere.", html! {
                    div.covers { (cover(FLASH)) (cover(MIX)) div.new { (plus()) } }
                }))
                (feature("Search as you type", "Songs, artists, albums, and playlists, all in one \
                    place.", html! {
                    div.field { (magnifier()) span { "lana" } }
                    (song("National Anthem", "Lana Del Rey", cover(ANTHEM), html! { span { "3:49" } }))
                }))
                (feature("Change your mind", "Undo a like with one click. You can even keep your changes \
                    off Spotify.", html! {
                    div.message { "Added to your liked songs" (undo()) }
                }))
                (feature("Pick up where you left off", "Orbit remembers the song, the moment, and what \
                    was next.", html! {
                    (song("National Anthem", "Lana Del Rey", cover(ANTHEM), play()))
                    div.moment { i {} span { "1:10" } span { "3:49" } }
                }))
            }
        }
    }
}

fn feature(title: &str, text: &str, part: Html) -> Html {
    html! {
        li {
            div.part aria-hidden="true" { (part) }
            h3 { (title) }
            p { (text) }
        }
    }
}

/// Where the covers begin in the picture of the app, from the left.
const FLASH: u32 = 425;
const ANTHEM: u32 = 683;
const TEXAS: u32 = 941;
const STARBOY: u32 = 1199;
const MIX: u32 = 1458;
const LINKIN_PARK: u32 = 1716;

fn cover(left: u32) -> Html {
    html! { i.art style={ "--left:" (left) } {} }
}

fn song(title: &str, artist: &str, art: Html, end: Html) -> Html {
    html! {
        div.song {
            (art)
            div { strong { (title) } (artist) }
            (end)
        }
    }
}

fn sing() -> Html {
    let song = Song::of(theme::built_in::DEFAULT);
    html! {
        section.sing {
            div.text {
                h2 { "Live Lyrics" }
                p { "The words light up as they are sung, over colors from the cover." }
            }
            // The script changes the song with the theme.
            div.lyrics role="img" aria-label="Lyrics in Orbit, lighting up word by word"
                style=(song.style()) {
                div.cover {
                    img src=(song.picture()) width="720" height="720" alt="" loading="lazy";
                    strong { (song.title) }
                    span { (song.artist) }
                }
                div.lines {
                    ol {
                        @for (line, seconds) in LYRICS { (lyric(line, seconds)) }
                    }
                }
            }
        }
    }
}

fn lyric(line: &str, seconds: &[f32]) -> Html {
    if line.is_empty() {
        return html! { li.pause data-seconds=(seconds[0]) { i {} i {} i {} } };
    }
    html! {
        li {
            @for (ix, (word, seconds)) in line.split(' ').zip(seconds).enumerate() {
                @if ix > 0 { " " }
                span data-seconds=(seconds) { (word) }
            }
        }
    }
}

fn themes() -> Html {
    let names = theme::built_in::all().map(|(name, _)| name);
    html! {
        section.yours {
            div.text { h2 { "Make it yours" } }
            div.columns {
                div {
                    div.choices role="group" aria-label="Themes" {
                        @for name in names {
                            @let song = Song::of(name);
                            button type="button" data-theme=(name)
                                data-title=(song.title) data-artist=(song.artist)
                                data-cover=(song.picture()) data-glow=(song.style())
                                aria-pressed=(name == theme::built_in::DEFAULT) {
                                canvas aria-hidden="true" {}
                                (name)
                            }
                        }
                    }
                    h3 { "Themes" }
                    p {
                        "Pick one, or change any color to make your own. This page follows along, just "
                        "like the app."
                    }
                }
                div {
                    canvas #bars aria-hidden="true" {}
                    h3 { "Visualizer" }
                    p {
                        "The progress bar moves with the sound. Make it livelier or calmer, or turn "
                        "it off. Click anywhere to jump."
                    }
                }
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
                a href="https://gpui.rs" { "GPUI" } ", and "
                a href="https://lucide.dev" { "Lucide" } "."
            }
            (join(data))
        }
    }
}

/// Without an address, it is only there for us to see how it will look.
fn join(data: &Data) -> Html {
    let label = html! {
        (discord())
        "Join our Discord"
        (count(data.counts.members, members(), "members"))
    };
    html! {
        @if !DISCORD.is_empty() {
            a.join href=(DISCORD) { (label) }
        } @else if !data.published {
            span.join title="The link is still empty in src/config.rs" { (label) }
        }
    }
}

/// How many there are, if any.
fn count(number: u64, icon: Html, what: &str) -> Html {
    html! {
        @if number > 0 {
            span.count aria-label={ (number) " " (what) } { (icon) (short(number)) }
        }
    }
}

/// 1234 as 1.2k, never rounded up.
fn short(number: u64) -> String {
    match number {
        0..1_000 => number.to_string(),
        1_000..10_000 if number % 1_000 >= 100 => {
            format!("{}.{}k", number / 1_000, number % 1_000 / 100)
        }
        _ => format!("{}k", number / 1_000),
    }
}

fn questions() -> Html {
    html! {
        section.questions {
            div.text { h2 { "Common questions" } }
            div.answers {
                (answer("Do I need Spotify Premium?", "question", html! {
                    "Only to play music from Spotify itself. Without Premium, Orbit can play the "
                    "songs from YouTube instead. It offers to set that up when you first open it."
                }))
                (answer("Is it safe to sign in?", "question", html! {
                    "You sign in on Spotify's own page, in your browser, so Orbit never sees your "
                    "password. Your computer's password store keeps you signed in, and nothing is "
                    "sent to us."
                }))
                (answer("Could my Spotify account get in trouble?", "question", html! {
                    "It is very unlikely. Orbit uses "
                    a href="https://github.com/librespot-org/librespot" { "librespot" }
                    ", an open source library that many other Spotify players have used for years. "
                    strong { "We know of no reports of accounts being banned for using librespot." }
                }))
                (answer("Is there an app for my phone?", "question", html! {
                    "Not currently. For now, Orbit runs on macOS, Windows, and Linux."
                }))
            }
        }
    }
}

/// Of those in the same group, only one is open at a time.
fn answer(title: &str, group: &str, text: Html) -> Html {
    html! {
        details name=(group) {
            summary { (title) }
            p { (text) }
        }
    }
}

fn face(person: &Person) -> Html {
    html! {
        a href=(person.url) {
            @if person.picture.is_some() {
                img.picture src=(picture_path(person)) width="48" height="48" alt="" loading="lazy";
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
            (systems(downloads, true))
            div.help.answers {
                p {
                    "Orbit isn't signed yet, so your system may warn you the first time you open "
                    "it."
                }
                (answer("On a Mac", "first-time", html! {
                    "Needs Apple silicon (M1 or newer). Drag Orbit onto the Applications folder and "
                    "open it once. Then allow it in System Settings, under Privacy & Security."
                }))
                (answer("On Windows", "first-time", html! {
                    "Needs 64-bit Windows. Run the installer. If Windows warns you, choose More "
                    "info, then Run anyway."
                }))
                (answer("On Linux", "first-time", html! {
                    "For 64-bit Intel and AMD. On Ubuntu 22.04, Debian 12 or newer, open the .deb. "
                    "Anywhere else, make the .AppImage executable and open it."
                }))
            }
        }
    }
}

fn footer(data: &Data) -> Html {
    html! {
        footer {
            p {
                "Orbit is not affiliated with Spotify."
            }
            nav aria-label="More" {
                (elsewhere(data, false))
                a href=(PRIVACY) { "Privacy Policy" }
                a href={ (repository_url()) "/blob/main/LICENSE" } { "GPL-3.0 license" }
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

fn discord() -> Html {
    brand(DISCORD_LOGO)
}

fn github() -> Html {
    brand(GITHUB_LOGO)
}

fn brand(path: &str) -> Html {
    html! {
           svg viewBox="0 0 24 24" fill="currentColor" fill-rule="evenodd" aria-hidden="true" {
    path d=(path) {}
    }
       }
}

fn plus() -> Html {
    icon("M5 12h14M12 5v14")
}

fn star() -> Html {
    icon("M12 3l2.8 5.7 6.2.9-4.5 4.4 1.1 6.2L12 17.3l-5.6 2.9 1.1-6.2L3 9.6l6.2-.9z")
}

fn members() -> Html {
    brand(
        "M8.5 4a4.25 4.25 0 1 0 0 8.5 4.25 4.25 0 0 0 0-8.5zM8.5 14.5C4.4 14.5 1 16.7 1 19.4c0 .6.5 \
         1.1 1.1 1.1h12.8c.6 0 1.1-.5 1.1-1.1 0-2.7-3.4-4.9-7.5-4.9zM16.5 5a3.5 3.5 0 1 1-1.7 6.56 \
         6.2 6.2 0 0 0 0-6.12A3.5 3.5 0 0 1 16.5 5zM16.6 14.2c3.6 0 6.4 1.9 6.4 4.3 0 .6-.5 1-1 1h-4\
         c0-2.1-1.2-3.9-3.1-5.1.5-.1 1.1-.2 1.7-.2z",
    )
}

fn list_end() -> Html {
    icon("M16 5H3M16 12H3M9 19H3M16 16l-3 3 3 3M21 5v12a2 2 0 0 1-2 2h-6")
}

fn magnifier() -> Html {
    icon("M21 21l-4.34-4.34M11 3a8 8 0 1 0 0 16 8 8 0 0 0 0-16z")
}

fn undo() -> Html {
    icon("M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11")
}

fn heart() -> Html {
    brand(
        "M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 \
         5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5",
    )
}

fn play() -> Html {
    brand("M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z")
}

fn apple() -> Html {
    brand(
        "M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 \
         9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 \
         2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039\
         -.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39\
         -2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052\
         -2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701",
    )
}

fn windows() -> Html {
    brand("M2 2h9.5v9.5H2zM12.5 2H22v9.5h-9.5zM2 12.5h9.5V22H2zM12.5 12.5H22V22h-9.5z")
}

/// For Linux. The eyes, the beak and the belly are holes.
fn penguin() -> Html {
    brand(
        "M12 1.5c-2.900 0-4.600 2.100-4.600 5 0 2.400-.4 3.600-1.700 5.800-1.100 1.800-1.700 3.400-1.700 5 0 3.100 3.5 5.200 8 \
         5.200s8-2.100 8-5.200c0-1.600-.6-3.200-1.700-5-1.300-2.200-1.700-3.400-1.700-5.800 0-2.900-1.700-5-4.600-5zM12 11c-2.300 0\
         -4.200 2.600-4.200 5.5 0 2.400 1.700 3.900 4.200 3.900s4.200-1.5 4.200-3.900c0-2.900-1.900-5.5-4.200-5.5zM10.200 5.100a1 1 0 \
         1 0 0 2 1 1 0 0 0 0-2zM13.800 5.100a1 1 0 1 0 0 2 1 1 0 0 0 0-2zM10.400 7.900h3.200L12 9.5z",
    )
}

/// For Debian.
fn swirl() -> Html {
    icon(
        "M14.1 15.98c-2.41 0.43 -4.4 -1.14 -4.4 -3.41 0 -2.7 2.27 -4.54 4.97 -4.26 3.55 0.28 5.68 3.41 5.25 6.82 -0.57 4.26 -4.4 6.82 -8.52 6.39\
         C6 20.8 2.31 16.4 2.88 11.01 3.59 4.76 8.99 0.64 15.09 1.35",
    )
}

fn gift() -> Html {
    icon(
        "M4 8h16a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1zM12 8v13M19 12v7a2 2 0 \
         0 1-2 2H7a2 2 0 0 1-2-2v-7M7.5 8a2.5 2.5 0 0 1 0-5A4.8 8 0 0 1 12 8a4.8 8 0 0 1 4.5-5 2.5 \
         2.5 0 0 1 0 5",
    )
}

fn code() -> Html {
    icon("M18 16l4-4-4-4M6 8l-4 4 4 4M14.5 4l-5 16")
}

/// A crossed out eye.
fn unseen() -> Html {
    icon(
        "M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 \
         2.49M14.084 14.158a3 3 0 0 1-4.242-4.242M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 \
         0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143M2 2l20 20",
    )
}

fn feather() -> Html {
    icon(
        "M12.67 19a2 2 0 0 0 1.416-.588l6.154-6.172a6 6 0 0 0-8.49-8.49L5.586 9.914A2 2 0 0 0 5 \
         11.328V18a1 1 0 0 0 1 1zM16 8L2 22M17.5 15H9",
    )
}

fn icon(path: &str) -> Html {
    html! {
        svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { path d=(path) {} }
    }
}
