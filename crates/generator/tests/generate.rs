//! Files generated from small versions of every input.

use std::{collections::BTreeMap, error::Error, fs, path::Path};

use instar_fixtures::expect;
use instar_generator::{Inputs, generate};
use instar_types::builtins;
use serde_json::{Map, Value, json};

type Result<Value = ()> = std::result::Result<Value, Box<dyn Error>>;

type Change = fn(&mut Inputs);

const INPUTS: &str = "tests/fixtures/inputs";

const FILLER: &str = "Filler.";

fn inputs() -> Result<Inputs> {
    let read = |name: &str| fs::read_to_string(Path::new(INPUTS).join(name));
    let mut documentation: Map<String, Value> = serde_json::from_str(&read("documentation.json")?)?;

    for builtin in builtins()? {
        let name = builtin.documentation.trim_start_matches("@luau/");

        if !documentation.contains_key(&format!("@roblox/{name}")) {
            documentation.insert(
                builtin.documentation.clone(),
                json!({ "documentation": FILLER }),
            );
        }
    }

    for name in [
        "global/math.ceil",
        "global/math.pi",
        "global/coroutine.finally",
        "globaltype/type.value",
    ] {
        documentation.remove(&format!("@luau/{name}"));
    }

    let mut articles = BTreeMap::new();

    for category in fs::read_dir(Path::new(INPUTS).join("articles"))? {
        let category = category?;

        for page in fs::read_dir(category.path())? {
            let page = page?;

            articles.insert(
                format!(
                    "{}/{}",
                    category.file_name().display(),
                    page.file_name().display()
                ),
                fs::read_to_string(page.path())?,
            );
        }
    }

    Ok(Inputs {
        dump: read("dump.json")?,
        declarations: read("types.d.luau")?,
        documentation: serde_json::to_string(&documentation)?,
        articles,

        guides: [
            ("https://luau.org/library/", "guides/library.md"),
            ("https://luau.org/types-library/", "guides/types.md"),
            (
                "https://rfcs.luau.org/function-coroutine-finally.html",
                "guides/finally.md",
            ),
        ]
        .into_iter()
        .map(|(link, name)| Ok((link.to_owned(), read(name)?)))
        .collect::<Result<_>>()?,
    })
}

#[test]
fn inputs_become_types_and_documentation() -> Result {
    let files = generate(&inputs()?)?;

    for name in [
        "roblox/none.d.luau",
        "roblox/local.d.luau",
        "roblox/plugin.d.luau",
        "roblox/roblox.d.luau",
    ] {
        expect(&Path::new("tests/fixtures/output").join(name), &files[name])?;
    }

    for name in [
        "roblox/metadata.json",
        "roblox/documentation.json",
        "luau/documentation.json",
    ] {
        let mut values: Map<String, Value> = serde_json::from_str(&files[name])?;
        values.retain(|_, value| value["documentation"] != FILLER);

        expect(
            &Path::new("tests/fixtures/output").join(name),
            &(serde_json::to_string_pretty(&values)? + "\n"),
        )?;
    }

    Ok(())
}

#[test]
fn disagreements_are_errors() -> Result {
    let cases: [(Change, &str); 5] = [
        (
            |inputs| inputs.dump = inputs.dump.replace("\"HttpCompression\"", "\"Other\""),
            "Nothing describes `Enum.HttpCompression`.",
        ),
        (
            |inputs| inputs.dump = inputs.dump.replace("\"GenericSettings\"", "\"Other\""),
            "These types are missing or need each other: `GenericSettings`.",
        ),
        (
            |inputs| {
                inputs.guides.clear();
            },
            "`https://luau.org/library/#vector-library` does not exist anymore.",
        ),
        (
            |inputs| {
                inputs.articles.remove("datatypes/BrickColor.yaml");
            },
            "The reference page of `BrickColor` lists no names.",
        ),
        (
            |inputs| {
                inputs.documentation = inputs
                    .documentation
                    .replace("@luau/global/bit32.band", "@luau/other");
            },
            "Nothing documents @luau/global/bit32.band.",
        ),
    ];

    for (change, expected) in cases {
        let mut inputs = inputs()?;
        change(&mut inputs);

        let message =
            generate(&inputs).map_or_else(|error| error.to_string(), |_| "no error".to_owned());

        assert!(
            message.contains(expected),
            "{message}\nexpected: {expected}"
        );
    }

    Ok(())
}
