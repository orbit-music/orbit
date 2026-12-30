use std::{env, path::Path, process::ExitCode};

use orbit_website::{
    config,
    github::{self, Downloads, Person},
    serve::serve,
    site::{self, Data},
};

const HELP: &str = "\
cargo run                       show the site on this computer
cargo run -- --example-release  the same, as if there was a release
cargo run -- build              write the site to dist, with what GitHub knows";

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let result = match arguments[..] {
        [] => preview(None),
        ["--example-release"] => preview(Some(example_downloads())),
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

fn preview(downloads: Option<Downloads>) -> Result<(), Box<dyn std::error::Error>> {
    let krixiup = Person {
        name: "krixiup".into(),
        url: "https://github.com/krixiup".into(),
        picture: github::picture_of("krixiup").ok(),
    };
    let data = Data {
        downloads,
        people: vec![krixiup],
        published: false,
    };
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/preview");
    serve(&out, &data)
}

fn build() -> Result<(), Box<dyn std::error::Error>> {
    let data = Data {
        downloads: github::downloads()?,
        people: github::contributors()?,
        published: true,
    };
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist");
    site::clear(&out)?;
    site::write(&out, &data)?;
    println!("The site is in {}", out.display());
    Ok(())
}

fn example_downloads() -> Downloads {
    let file = |ending: &str| {
        let releases = format!("{}/releases/download", config::repository_url());
        format!("{releases}/v0.1.0/Orbit-Music-0.1.0-{ending}")
    };
    Downloads {
        version: "0.1.0".into(),
        mac: file("mac-arm64.dmg"),
        windows: file("windows-x64-setup.exe"),
        linux: file("linux-x86_64.AppImage"),
        debian: file("linux-amd64.deb"),
    }
}
