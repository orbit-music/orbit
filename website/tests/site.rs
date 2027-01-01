use std::{fs, path::Path};

use orbit_website::site::{self, Counts, Data};

#[test]
fn pages_only_use_the_style_and_scripts_they_came_with() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("site");
    site::clear(&out).unwrap();
    let data = Data {
        downloads: None,
        versions: Vec::new(),
        people: Vec::new(),
        counts: Counts::default(),
        published: true,
    };
    site::write(&out, &data).unwrap();
    let read = |name: &str| fs::read_to_string(out.join(name)).unwrap();

    let home = read("index.html");
    let (_, rest) = home.split_once("\"style.css?v=").unwrap();
    let (version, _) = rest.split_once('"').unwrap();
    assert_eq!(version.len(), 8);
    assert!(home.contains(&format!("\"site.js?v={version}\"")));
    assert!(read("site.js").contains(&format!("\"./system.js?v={version}\"")));
    assert!(read("privacy.html").contains(&format!("\"style.css?v={version}\"")));
    // The picture for links too, or other apps would go on showing an old one.
    for name in ["index.html", "privacy.html"] {
        assert!(
            read(name).contains("orbit/images/midnight.jpg?v="),
            "{name}"
        );
    }
}
