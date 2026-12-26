use std::collections::{BTreeMap, HashSet};

use instar_types::{Builtin, Class, Property, builtins};
use rayon::prelude::*;

use super::{
    Error, Inputs,
    annotations::Annotations,
    api::{self, Kind, Privilege},
    articles::{self, Article},
    blocks,
    corrections::Corrections,
    declarations::{self, Declarations},
    documents,
    dump::Dump,
    labels,
    metadata::{Deprecations, Metadata, Profile},
    reference::{Declared, Reference},
};

const DECLARATIONS: &str = include_str!("../data/declarations.d.luau");

const PROFILES: [(&str, Privilege); 4] = [
    ("none", Privilege::None),
    ("local", Privilege::LocalUser),
    ("plugin", Privilege::Plugin),
    ("roblox", Privilege::RobloxScript),
];

/// Generates the files to publish, by path.
///
/// # Errors
/// Inputs are malformed or do not fit together.
pub fn generate(inputs: &Inputs) -> Result<BTreeMap<String, String>, Error> {
    let corrections = Corrections::new()?;
    let mut dump = Dump::new(&inputs.dump, &corrections)?;
    let articles = articles::read(&inputs.articles)?;
    let builtins = builtins()?;

    let (extensions, mut declared): (Vec<_>, Vec<_>) =
        blocks::split("declarations.d.luau", DECLARATIONS)?
            .into_iter()
            .partition(|block| corrections.is_extension(block));

    let imported = blocks::split("LuauTypes.d.luau", &inputs.declarations)?;

    let names = |blocks: &'_ [blocks::Block], is_type| -> HashSet<String> {
        blocks
            .iter()
            .filter(|block| block.is_type == is_type)
            .map(|block| block.name.clone())
            .collect()
    };

    let (types, values, injected) = (
        names(&declared, true),
        names(&declared, false),
        names(&imported, false),
    );

    let annotations = Annotations {
        corrections: &corrections,

        enumerations: dump
            .enumerations
            .iter()
            .map(|enumeration| enumeration.name.clone())
            .collect(),

        types: dump
            .classes
            .iter()
            .map(|class| class.name.clone())
            .chain(names(&imported, true))
            .chain(types.iter().cloned())
            .chain(
                articles
                    .iter()
                    .filter(|(path, _)| path.starts_with("datatypes/"))
                    .map(|(_, article)| article.name.clone()),
            )
            .collect(),
    };

    labels::refine(&mut dump.classes, &articles, &annotations);

    for class in &mut dump.classes {
        for member in &mut class.members {
            corrections.apply(&class.name, member);
        }
    }

    let reference = Reference::new(
        &articles,
        &dump,
        &annotations,
        &builtins,
        &Declared {
            types: types.iter().map(String::as_str).collect(),
            values: values.iter().map(String::as_str).collect(),
            injected: injected.iter().map(String::as_str).collect(),
            extended: extensions
                .iter()
                .filter(|block| !block.is_type)
                .map(|block| block.name.as_str())
                .collect(),
        },
    )?;

    let classes: Vec<_> = dump
        .classes
        .iter()
        .chain(&reference.data_types)
        .chain(&reference.libraries)
        .collect();

    corrections.review(&classes);

    let globals: String = reference.globals.iter().map(declarations::global).collect();

    let shared = declared
        .iter()
        .fold(globals.clone(), |text, block| text + &block.text + "\n\n");

    declared.extend(blocks::split("Creator Docs globals", &globals)?);

    let declarations = Declarations {
        corrections: &corrections,
        shared,
        injected: injections(&inputs.declarations, &declared, &corrections)?,
        classes: &dump.classes,
        data_types: &reference.data_types,
        libraries: &reference.libraries,
        extensions,
    };

    declarations.review();

    let texts = PROFILES
        .into_par_iter()
        .map(|(name, privilege)| Ok((name, declarations.write(privilege)?)))
        .collect::<Result<Vec<_>, Error>>()?;

    let metadata = Metadata {
        profiles: PROFILES
            .into_iter()
            .map(|(name, privilege)| {
                (
                    name,
                    profile(&dump, &reference, &articles, &corrections, privilege),
                )
            })
            .collect(),

        enumerations: dump
            .enumerations
            .iter()
            .map(|enumeration| {
                let items = enumeration
                    .items
                    .iter()
                    .map(|item| item.name.clone())
                    .collect();

                (enumeration.name.clone(), items)
            })
            .collect(),

        palette: palette(&articles)?,
    };

    let metadata = serialize(&metadata)?;

    for (name, text) in &texts {
        instar_assets::verify(name, &metadata, text)?;
    }

    let mut files = documentation(inputs, &articles, &builtins, &texts)?;
    files.insert("roblox/metadata.json".to_owned(), metadata);

    files.extend(
        texts
            .into_iter()
            .map(|(name, text)| (format!("roblox/{name}.d.luau"), text)),
    );

    Ok(files)
}

fn injections(
    text: &str,
    declared: &[blocks::Block],
    corrections: &Corrections,
) -> Result<String, Error> {
    let mut sections = String::new();
    let mut rest = text;

    while let Some((_, section)) = rest.split_once("-- SECTION BEGIN: ")
        && let Some((name, section)) = section.split_once('\n')
        && let Some((section, remaining)) = section.split_once("-- SECTION END: ")
    {
        rest = remaining;

        if !corrections.exclusions.sections.contains(name.trim_end()) {
            sections += section;
            sections += "\n";
        }
    }

    let mut output = String::new();

    for block in blocks::split("LuauTypes.d.luau", &sections)? {
        let is_declared = declared
            .iter()
            .any(|known| (known.is_type, &known.name) == (block.is_type, &block.name));

        if is_declared || (!block.is_type && corrections.exclusions.globals.contains(&block.name)) {
            continue;
        }

        if corrections.exports.contains(&block.name) && block.text.starts_with("type ") {
            output += "export ";
        }

        output += &block.text;
        output += "\n\n";
    }

    Ok(output)
}

fn profile(
    dump: &Dump,
    reference: &Reference,
    articles: &BTreeMap<&str, Article>,
    corrections: &Corrections,
    privilege: Privilege,
) -> Profile {
    let mut deprecations = corrections.deprecations.clone();

    for class in dump.classes.iter().chain(&reference.data_types) {
        if !corrections.exclusions.types.contains(&class.name) {
            deprecate(class, articles, privilege, &mut deprecations);
        }
    }

    let mut classes: Vec<_> = dump
        .classes
        .iter()
        .filter_map(|class| permissions(class, privilege))
        .collect();

    classes.sort_unstable_by(|left, right| left.name.cmp(&right.name));

    Profile {
        classes,
        deprecations,
        restrictions: corrections.restrictions(&dump.classes, privilege),
    }
}

fn deprecate(
    class: &api::Class,
    articles: &BTreeMap<&str, Article>,
    privilege: Privilege,
    deprecations: &mut Deprecations,
) {
    let article = ["classes", "datatypes"]
        .iter()
        .find_map(|category| articles.get(format!("{category}/{}.yaml", class.name).as_str()));

    for member in &class.members {
        if !member.is_deprecated || !member.access.is_any(privilege) {
            continue;
        }

        let advice = deprecations
            .entry(class.name.clone())
            .or_default()
            .entry(member.name.clone())
            .or_default();

        if advice.reason.is_none() {
            advice.reason = article
                .and_then(|article| article.deprecation(&member.name))
                .map(str::to_owned);
        }
    }
}

fn permissions(class: &api::Class, privilege: Privilege) -> Option<Class> {
    let properties: Vec<_> = class
        .members
        .iter()
        .filter(|member| {
            matches!(member.kind, Kind::Property(_))
                && !instar_syntax::is_name(&member.name)
                && member.access.is_any(privilege)
        })
        .map(|member| Property {
            name: member.name.clone(),
            can_read: member.access.can_read(privilege),
            can_write: member.access.can_write(privilege),
        })
        .collect();

    (class.is_service || class.is_creatable || !properties.is_empty()).then(|| Class {
        name: class.name.clone(),
        is_service: class.is_service,
        is_creatable: class.is_creatable,
        properties,
    })
}

fn palette(articles: &BTreeMap<&str, Article>) -> Result<Vec<String>, Error> {
    let mut lines = articles
        .get("datatypes/BrickColor.yaml")
        .map_or_default(Article::text)
        .lines()
        .map(str::trim);

    let mut names = Vec::new();

    while let Some(line) = lines.next() {
        if line.starts_with("<td><ColorSwatch")
            && let Some(name) = lines
                .next()
                .and_then(|line| line.strip_prefix("<td>")?.strip_suffix("</td>"))
        {
            names.push(name.to_owned());
        }
    }

    if names.is_empty() {
        return Err(Error::Mismatch(
            "The reference page of `BrickColor` lists no names.".to_owned(),
        ));
    }

    Ok(names)
}

fn documentation(
    inputs: &Inputs,
    articles: &BTreeMap<&str, Article>,
    builtins: &[Builtin],
    texts: &[(&str, String)],
) -> Result<BTreeMap<String, String>, Error> {
    let mut declared = HashSet::new();

    for (name, text) in texts {
        for block in blocks::split(name, text)? {
            declared.insert((block.is_type, block.name));
        }
    }

    let documents = documents::assemble(inputs, articles, builtins, &declared)?;
    let mut files = BTreeMap::new();

    for namespace in ["luau", "roblox"] {
        let prefix = format!("@{namespace}/");

        let documents: BTreeMap<_, _> = documents
            .iter()
            .filter(|(symbol, _)| symbol.starts_with(&prefix))
            .collect();

        files.insert(
            format!("{namespace}/documentation.json"),
            serialize(&documents)?,
        );
    }

    Ok(files)
}

fn serialize(value: &impl serde::Serialize) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|error| Error::input("Generated files", &error))
}
