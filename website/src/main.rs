use std::{env, path::Path, process::ExitCode};

use orbit_website::{
    config, discord,
    github::{self, Downloads, File, Person, Published},
    news::{self, News},
    serve::serve,
    site::{self, Counts, Data},
};

const HELP: &str = "\
cargo run                       show the site on this computer
cargo run -- --example-release  the same, as if there was a release, with stars and members
cargo run -- build              write the site to dist, with what GitHub knows";

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let result = match arguments[..] {
        [] => preview(None, Vec::new(), Counts::default()),
        ["--example-release"] => {
            let counts = Counts {
                stars: 1234,
                members: 567,
            };
            preview(Some(example_downloads()), example_versions(), counts)
        }
        ["build"] => build(),
        _ => Err(HELP.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn preview(
    downloads: Option<Downloads>,
    versions: Vec<Published>,
    counts: Counts,
) -> Result<(), Box<dyn std::error::Error>> {
    let krixiup = Person {
        name: "krixiup".into(),
        url: "https://github.com/krixiup".into(),
        picture: github::picture_of("krixiup").ok(),
    };
    let data = Data {
        downloads,
        versions,
        people: vec![krixiup],
        counts,
        published: false,
    };
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/preview");
    serve(&out, &data)
}

fn build() -> Result<(), Box<dyn std::error::Error>> {
    let data = Data {
        downloads: github::downloads()?,
        versions: github::published()?,
        people: github::contributors()?,
        counts: counts(),
        published: true,
    };
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist");
    site::clear(&out)?;
    site::write(&out, &data)?;
    println!("The site is in {}", out.display());
    Ok(())
}

/// The page is fine without them, so a problem here doesn't stop it.
fn counts() -> Counts {
    let stars = github::stars().unwrap_or_else(|error| {
        eprintln!("No number of stars: {error}");
        0
    });
    let members = discord::members(config::DISCORD).unwrap_or_else(|error| {
        eprintln!("No number of members: {error}");
        None
    });
    Counts {
        stars,
        members: members.unwrap_or(0),
    }
}

/// All there is news about, as if it was out.
fn example_versions() -> Vec<Published> {
    let version = |news: News| Published {
        address: format!(
            "{}/releases/tag/v{}",
            config::repository_url(),
            news.version
        ),
        version: news.version,
        day: "2026-12-31".into(),
    };
    news::all().into_iter().map(version).collect()
}

fn example_downloads() -> Downloads {
    let version = news::all().swap_remove(0).version;
    let releases = format!("{}/releases", config::repository_url());
    let file = |ending: &str, megabytes: u64| File {
        address: format!("{releases}/download/v{version}/Orbit-Music-{version}-{ending}"),
        size: megabytes * 1_000_000,
    };
    Downloads {
        news: format!("{releases}/tag/v{version}"),
        mac: file("mac-arm64.dmg", 24),
        windows: file("windows-x64-setup.exe", 21),
        linux: file("linux-x86_64.AppImage", 38),
        debian: file("linux-amd64.deb", 23),
        version,
    }
}
