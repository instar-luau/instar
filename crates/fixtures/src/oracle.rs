use std::{fs, io, path::Path};

/// What Luau itself makes of a file.
#[derive(Clone, Debug)]
pub struct Record {
    /// Path of the file below the reference sources.
    pub name: String,

    /// Contents of the file.
    pub text: String,

    /// Whether Luau can parse the file.
    pub is_accepted: bool,

    /// Lines about the file, starting with a word for their kind.
    pub facts: Vec<String>,
}

impl Record {
    /// Returns the facts of one kind without the leading word.
    pub fn facts<'record>(&'record self, kind: &'record str) -> impl Iterator<Item = &'record str> {
        self.facts
            .iter()
            .filter_map(move |fact| fact.strip_prefix(kind)?.strip_prefix(' '))
    }
}

/// Reads the results that the `oracle` submodule recorded from Luau.
///
/// # Errors
/// The submodule is missing.
pub fn records() -> io::Result<Vec<Record>> {
    let reference = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../oracle/reference");
    let mut records = Vec::new();

    for list in ["files.txt", "snippets.txt"] {
        let list = fs::read_to_string(reference.join(list))?;
        let mut lines = list.lines();

        while let Some(line) = lines.next() {
            let Some(name) = line.strip_prefix("input ") else {
                continue;
            };

            let facts: Vec<_> = lines
                .by_ref()
                .take_while(|line| *line != "end")
                .map(str::to_owned)
                .collect();

            let path = reference.join("sources").join(name);

            if let Ok(text) = fs::read_to_string(path) {
                records.push(Record {
                    name: name.to_owned(),
                    text,
                    is_accepted: facts.iter().any(|fact| fact == "accepted"),
                    facts,
                });
            }
        }
    }

    Ok(records)
}
