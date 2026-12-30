use orbit_website::github::{Asset, Contributor, Downloads, Release, people};

fn release(files: &[&str]) -> Release {
    let asset = |name: &&str| Asset {
        name: name.to_string(),
        browser_download_url: format!("https://files/{name}"),
        size: name.len() as u64,
    };
    Release {
        tag_name: "v0.2.0".into(),
        html_url: "https://news".into(),
        assets: files.iter().map(asset).collect(),
    }
}

const FILES: [&str; 4] = [
    "Orbit-Music-0.2.0-linux-amd64.deb",
    "Orbit-Music-0.2.0-linux-x86_64.AppImage",
    "Orbit-Music-0.2.0-mac-arm64.dmg",
    "Orbit-Music-0.2.0-windows-x64-setup.exe",
];

#[test]
fn every_system_gets_its_file() {
    let downloads = Downloads::of(&release(&FILES)).unwrap();
    assert_eq!(downloads.version, "0.2.0");
    assert_eq!(downloads.news, "https://news");
    assert_eq!(downloads.mac.size, FILES[2].len() as u64);
    assert!(downloads.mac.address.ends_with("mac-arm64.dmg"));
    assert!(downloads.windows.address.ends_with("windows-x64-setup.exe"));
    assert!(downloads.linux.address.ends_with("linux-x86_64.AppImage"));
    assert!(downloads.debian.address.ends_with("linux-amd64.deb"));
}

#[test]
fn a_release_without_one_of_the_files_is_a_mistake() {
    for missing in 0..FILES.len() {
        let mut files = FILES.to_vec();
        let ending = files.remove(missing).rsplit_once('.').unwrap().1;
        let error = Downloads::of(&release(&files)).unwrap_err();
        assert!(error.contains(ending), "{error}");
    }
}

#[test]
fn bots_are_not_people() {
    let one = |login: &str, kind: &str| Contributor {
        login: login.into(),
        html_url: String::new(),
        avatar_url: String::new(),
        kind: kind.into(),
    };
    let all = vec![
        one("krixiup", "User"),
        one("dependabot[bot]", "Bot"),
        one("sam", "User"),
    ];
    let names: Vec<_> = people(all).into_iter().map(|one| one.login).collect();
    assert_eq!(names, ["krixiup", "sam"]);
}
