//! Puts everything the site consists of into a folder.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    github::{Downloads, Person},
    page,
    script::to_javascript,
};

/// What is not always the same.
pub struct Data {
    pub downloads: Option<Downloads>,
    pub people: Vec<Person>,
    pub counts: Counts,
    /// Whether it is for everyone, or only for this computer.
    pub published: bool,
}

/// Left out of the page while there are none.
#[derive(Default)]
pub struct Counts {
    pub stars: u64,
    pub members: u64,
}

const SCRIPTS: [&str; 2] = ["site", "system"];

pub fn write(out: &Path, data: &Data) -> Result<(), Box<dyn std::error::Error>> {
    let assets = assets();
    fs::create_dir_all(out.join("images"))?;
    fs::create_dir_all(out.join("people"))?;

    fs::write(out.join("index.html"), page::render(data).into_string())?;
    let privacy = page::render_privacy(data).into_string();
    fs::write(out.join(page::PRIVACY), privacy)?;
    fs::copy(assets.join("style.css"), out.join("style.css"))?;
    for name in SCRIPTS {
        let typescript = fs::read_to_string(assets.join(name).with_extension("ts"))?;
        let javascript =
            to_javascript(&typescript).map_err(|error| format!("{name}.ts:\n{error}"))?;
        fs::write(out.join(name).with_extension("js"), javascript)?;
    }
    for image in fs::read_dir(assets.join("images"))? {
        let image = image?;
        fs::copy(image.path(), out.join("images").join(image.file_name()))?;
    }
    for person in &data.people {
        if let Some(picture) = &person.picture {
            fs::write(out.join(picture_path(person)), picture)?;
        }
    }
    Ok(())
}

/// Where the site has the picture of a person. Names on GitHub are letters, digits and hyphens.
pub fn picture_path(person: &Person) -> String {
    format!("people/{}", person.name)
}

/// Starts from nothing, so that no file of an earlier build stays behind.
pub fn clear(out: &Path) -> io::Result<()> {
    match fs::remove_dir_all(out) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}
