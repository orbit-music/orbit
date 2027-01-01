use orbit_website::{
    config::{DISCORD, MEMORY},
    github::{Downloads, File, Person, Published},
    news,
    page::{NEWS, PRIVACY, render, render_news, render_privacy},
    site::{Counts, Data},
};

fn page(released: bool, published: bool) -> String {
    page_with(released, published, Counts::default())
}

fn page_with(released: bool, published: bool, counts: Counts) -> String {
    let file = |name: &str, size: u64| File {
        address: format!("https://files/{name}"),
        size,
    };
    let data = Data {
        downloads: released.then(|| Downloads {
            version: "0.2.0".into(),
            news: "https://news".into(),
            mac: file("a.dmg", 24_499_999),
            windows: file("a.exe", 24_500_000),
            linux: file("a.AppImage", 1),
            debian: file("a.deb", 38_000_000),
        }),
        versions: Vec::new(),
        people: vec![Person {
            name: "<b>&".into(),
            url: "https://github.com/someone".into(),
            picture: Some(vec![]),
        }],
        counts,
        published,
    };
    render(&data).into_string()
}

#[test]
fn without_a_release_the_button_does_nothing_and_says_why() {
    let page = page(false, true);
    assert!(page.contains("disabled"));
    assert!(page.contains("No releases yet. Orbit is still in development."));
    assert!(!page.contains("data-system"));
}

#[test]
fn a_release_can_be_downloaded_for_every_system() {
    let page = page(true, true);
    for file in ["a.dmg", "a.exe", "a.AppImage", "a.deb"] {
        // At the top and at the bottom.
        assert_eq!(page.matches(&format!("https://files/{file}")).count(), 2);
    }
    assert!(!page.contains("disabled"));
    assert!(!page.contains("No releases yet"));
}

#[test]
fn no_link_leads_nowhere() {
    for released in [false, true] {
        let page = page(released, true);
        assert!(!page.contains(r##"href="""##) && !page.contains(r##"href="#""##));
    }
}

#[test]
fn discord_is_only_published_with_a_link() {
    assert!(page(false, false).contains("Discord"));
    assert_eq!(page(false, true).contains("Discord"), !DISCORD.is_empty());
}

#[test]
fn names_cannot_change_the_page() {
    let page = page(false, true);
    assert!(page.contains("&lt;b&gt;&amp;") && !page.contains("<b>&"));
}

#[test]
fn what_sets_orbit_apart_comes_right_after_the_download() {
    let page = page(false, true);
    let find = |text: &str| {
        page.find(text)
            .unwrap_or_else(|| panic!("{text} is missing"))
    };
    let promises = ["Free", "Open source", "Zero telemetry", "Light on memory"];
    let mut last = find("Other systems");
    for promise in promises {
        let here = find(&format!("<h3>{promise}</h3>"));
        assert!(last < here);
        last = here;
    }
    assert!(last < find("Seven Orbits in one Spotify"));
}

#[test]
fn seven_orbits_fit_in_one_spotify() {
    assert_eq!(MEMORY.spotify / MEMORY.orbit, 7);
    let page = page(false, true);
    assert!(page.contains("7 Orbits") && page.contains(&format!("{} MB", 7 * MEMORY.orbit)));
    assert!(page.contains(&format!("{} MB", MEMORY.spotify)));
}

#[test]
fn counts_only_show_up_when_there_are_some() {
    assert!(!page(false, false).contains("class=\"count\""));
    let counts = |stars, members| page_with(false, false, Counts { stars, members });
    // At the top, and where it says that Orbit is open source.
    assert_eq!(counts(7, 0).matches("class=\"count\"").count(), 2);
    let page = counts(1_299, 25_600);
    assert!(page.contains("aria-label=\"1299 stars\"") && page.contains("1.2k</span>"));
    assert!(page.contains("aria-label=\"25600 members\"") && page.contains("25k</span>"));
    assert!(counts(2_050, 0).contains("2k</span>"));
}

#[test]
fn the_privacy_policy_can_be_found_and_leads_back() {
    assert!(page(false, true).contains(&format!("href=\"{PRIVACY}\"")));
    let data = Data {
        downloads: None,
        versions: Vec::new(),
        people: vec![],
        counts: Counts::default(),
        published: true,
    };
    let policy = render_privacy(&data).into_string();
    assert!(policy.contains("<h1>Privacy Policy</h1>") && policy.contains("href=\"./\""));
    // The script expects everything that is on the first page.
    assert!(!policy.contains("<script"));
}

#[test]
fn downloads_say_how_large_they_are() {
    let released = page(true, true);
    for size in [
        ".dmg, 24 MB",
        ".exe, 25 MB",
        ".AppImage, 1 MB",
        ".deb, 38 MB",
    ] {
        assert_eq!(released.matches(size).count(), 1, "{size}");
    }
    assert!(!page(false, true).contains(".dmg,"));
}

#[test]
fn a_new_version_is_only_news_once_it_is_out() {
    let released = page(true, true);
    assert!(released.contains("Orbit 0.2.0 is out") && released.contains("href=\"https://news\""));
    assert!(!page(false, true).contains("class=\"news\""));
}

fn with_versions(versions: &[&str]) -> Data {
    let file = || File {
        address: "https://file".into(),
        size: 1,
    };
    let published = |version: &&str| Published {
        version: version.to_string(),
        day: "2026-12-31".into(),
        address: format!("https://releases/{version}"),
    };
    Data {
        downloads: versions.first().map(|version| Downloads {
            version: version.to_string(),
            news: "https://news".into(),
            mac: file(),
            windows: file(),
            linux: file(),
            debian: file(),
        }),
        versions: versions.iter().map(published).collect(),
        people: vec![],
        counts: Counts::default(),
        published: true,
    }
}

#[test]
fn the_news_are_only_about_versions_that_are_out() {
    assert!(render_news(&with_versions(&[])).is_none());
    let page = render_news(&with_versions(&["0.2.0", "0.1.0"]))
        .unwrap()
        .into_string();
    assert!(page.contains("<h1>Orbit 0.2.0</h1>") && page.contains("December 31, 2026"));
    assert!(page.contains("https://releases/0.2.0") && !page.contains("Orbit Link"));
    // Only the newest one is open.
    assert_eq!(page.matches("<details>").count(), 1);
    assert!(!page.contains("<script"));
}

#[test]
fn whats_new_leads_to_the_news_if_there_are_some() {
    let home = |versions: &[&str]| render(&with_versions(versions)).into_string();
    assert!(home(&["0.2.0", "0.1.0"]).contains(&format!("class=\"news\" href=\"{NEWS}\"")));
    let unwritten = home(&["99.0.0", "0.2.0"]);
    assert!(unwritten.contains("class=\"news\" href=\"https://news\""));
}

#[test]
fn every_picture_in_the_news_is_there() {
    for feature in news::all().iter().flat_map(|news| &news.features) {
        let picture = format!(
            "{}/assets/images/{}",
            env!("CARGO_MANIFEST_DIR"),
            feature.picture
        );
        assert!(std::path::Path::new(&picture).exists(), "{picture}");
    }
}

#[test]
fn every_picture_is_there_in_every_theme() {
    let page = page(false, true);
    let pictures = page.split("images/").skip(1);
    let pictures = pictures.map(|rest| rest.split(['"', ')', '?']).next().unwrap());
    for picture in pictures {
        for theme in [
            "midnight", "graphite", "ember", "aurora", "dusk", "daylight",
        ] {
            let picture = picture.replace("midnight", theme);
            let path = format!("{}/assets/images/{picture}", env!("CARGO_MANIFEST_DIR"));
            assert!(std::path::Path::new(&path).exists(), "{picture}");
        }
    }
}

#[test]
fn the_lyrics_start_with_the_song_of_the_first_theme() {
    let page = page(false, true);
    let (_, lyrics) = page.split_once("class=\"lyrics\"").unwrap();
    let (lyrics, rest) = lyrics.split_once("</ol>").unwrap();
    let (_, midnight) = rest.split_once("data-theme=\"Midnight\"").unwrap();
    let value = |name: &str| {
        let (_, value) = midnight.split_once(&format!("{name}=\"")).unwrap();
        value.split('"').next().unwrap()
    };
    for name in ["data-title", "data-artist", "data-cover", "data-glow"] {
        assert!(lyrics.contains(value(name)), "{name}");
    }
}

#[test]
fn the_tab_only_says_orbit() {
    assert!(page(false, true).contains("<title>Orbit</title>"));
}
