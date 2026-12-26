use std::{error::Error, fs, path::Path};

use instar_assets::Library;
use instar_types::{Class, Enumeration, Roblox};
use serde::Deserialize;

#[derive(Deserialize)]
struct Metadata {
    classes: Vec<Class>,
}

pub(crate) fn library(cache: &Path) -> Result<Library, Box<dyn Error>> {
    let shared = Path::new("../types/tests/fixtures");
    let metadata = fs::read_to_string(shared.join("roblox.json"))?;

    let enumeration = |name: &str, items: &[&str]| Enumeration {
        name: name.to_owned(),
        items: items.iter().map(|item| (*item).to_owned()).collect(),
    };

    let roblox = Roblox {
        declarations: fs::read_to_string(shared.join("roblox.d.luau"))?.into(),
        classes: serde_json::from_str::<Metadata>(&metadata)?.classes,
        enumerations: vec![
            enumeration("Material", &["Grass", "Sand"]),
            enumeration("Shape", &["Ball", "Block"]),
        ],
        deprecations: Vec::new(),
        restrictions: Vec::new(),
        palette: Vec::new(),
    };

    for name in ["luau", "roblox"] {
        fs::create_dir_all(cache.join(name))?;

        fs::write(
            cache.join(name).join("documentation.json"),
            fs::read_to_string(format!("tests/fixtures/{name}.json"))?,
        )?;
    }

    fs::write(
        cache.join("roblox/none.json"),
        serde_json::to_string(&roblox)?,
    )?;

    Ok(Library::new("http://localhost:0", Some(cache.to_owned())))
}
