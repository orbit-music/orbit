use orbit_website::{
    config::DISCORD,
    github::{Downloads, Person},
    page::render,
    site::Data,
};

fn page(released: bool, published: bool) -> String {
    let file = |name: &str| format!("https://files/{name}");
    let data = Data {
        downloads: released.then(|| Downloads {
            version: "0.2.0".into(),
            mac: file("a.dmg"),
            windows: file("a.exe"),
            linux: file("a.AppImage"),
            debian: file("a.deb"),
        }),
        people: vec![Person {
            name: "<b>&".into(),
            url: "https://github.com/someone".into(),
            picture: Some(vec![]),
        }],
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
    assert!(last < find("See what you hear"));
}
