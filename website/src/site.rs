//! Puts everything the site consists of into a folder.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
};

use crate::{
    config::ADDRESS,
    github::{Downloads, Person, Published},
    page,
    script::to_javascript,
};

/// What is not always the same.
pub struct Data {
    pub downloads: Option<Downloads>,
    pub versions: Vec<Published>,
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

const SCRIPTS: [(&str, &str); 2] = [("site", "site.js"), ("system", "system.js")];

pub fn write(out: &Path, data: &Data) -> Result<(), Box<dyn std::error::Error>> {
    let assets = assets();
    fs::create_dir_all(out.join("images"))?;
    fs::create_dir_all(out.join("people"))?;

    let mut files = vec![("style.css", fs::read_to_string(assets.join("style.css"))?)];
    for (name, file) in SCRIPTS {
        let typescript = fs::read_to_string(assets.join(name).with_extension("ts"))?;
        let javascript =
            to_javascript(&typescript).map_err(|error| format!("{name}.ts:\n{error}"))?;
        files.push((file, javascript));
    }
    let version = version(&files);
    let preview = preview_link(&fs::read(assets.join(page::PREVIEW))?);
    files.push(("index.html", page::render(data).into_string()));
    files.push((page::PRIVACY, page::render_privacy(data).into_string()));
    if let Some(news) = page::render_news(data) {
        files.push((page::NEWS, news.into_string()));
    }
    for (name, content) in &files {
        let content = content.replace(&format!("{ADDRESS}{}", page::PREVIEW), &preview);
        fs::write(out.join(name), stamp(&content, &version))?;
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

/// Another one whenever any of the files is another one.
fn version(files: &(impl Hash + ?Sized)) -> String {
    let mut hasher = DefaultHasher::new();
    files.hash(&mut hasher);
    format!("{:08x}", hasher.finish() as u32)
}

/// Other apps keep the picture for as long as it has the same address, so a new one needs another.
fn preview_link(picture: &[u8]) -> String {
    format!("{ADDRESS}{}?v={}", page::PREVIEW, version(picture))
}

/// Browsers keep files for a while. With the version in the links, a new page never comes with a
/// style or script from before.
fn stamp(content: &str, version: &str) -> String {
    ["style.css", "site.js", "./system.js"]
        .iter()
        .fold(content.to_owned(), |content, link| {
            content.replace(&format!("\"{link}\""), &format!("\"{link}?v={version}\""))
        })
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
