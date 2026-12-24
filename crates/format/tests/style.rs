//! How files, selections, imports and unfinished blocks look afterwards.

use std::{fs, num::NonZeroUsize, path::Path};

use datatest_stable::{Result, harness};
use globset::{Glob, GlobSet};
use instar_fixtures::expect;

use instar_format::{
    BlankLines, Group, Indentation, Insertion, LineEnding, Options, Order, Quotes, close, format,
    format_range, organize,
};

use instar_syntax::{Edit, File};
use toml::{Table, Value};

const CURSOR: char = '$';

fn group(value: &Value) -> Result<Group> {
    Ok(match value.as_str() {
        Some("alias") => Group::Alias,
        Some("relative") => Group::Relative,
        Some("other") => Group::Other,
        Some(name) => return Err(format!("unknown group {name}").into()),

        None => {
            let mut patterns = GlobSet::builder();

            for pattern in value["patterns"].as_array().ok_or("patterns")? {
                patterns.add(Glob::new(pattern.as_str().ok_or("pattern")?)?);
            }

            Group::Matching(patterns.build()?)
        }
    })
}

fn options(input: &Path) -> Result<Options> {
    let mut options = Options::default();
    let path = input.with_file_name("settings.toml");

    if !path.try_exists()? {
        return Ok(options);
    }

    let settings: Table = fs::read_to_string(path)?.parse()?;

    for (name, value) in &settings {
        let number = || {
            let number = usize::try_from(value.as_integer().ok_or("number")?)?;

            NonZeroUsize::new(number)
                .ok_or("zero")
                .map_err(Box::<dyn std::error::Error>::from)
        };

        match (name.as_str(), value.as_str()) {
            ("width", _) => options.width = number()?,
            ("indent_width", _) => options.indent_width = number()?,
            ("indentation", Some("spaces")) => options.indentation = Indentation::Spaces,

            ("line_ending", Some("crlf")) => {
                options.line_ending = LineEnding::CarriageReturnLineFeed;
            }

            ("quotes", Some("single")) => options.quotes = Quotes::Single,
            ("quotes", Some("preserve")) => options.quotes = Quotes::Preserve,
            ("order", Some("alphabetical")) => options.order = Order::Alphabetical,
            ("order", Some("grouped")) => options.order = Order::Grouped,
            ("blank_lines", Some("none")) => options.blank_lines = BlankLines::None,

            ("groups", _) => {
                options.groups = value
                    .as_array()
                    .ok_or("groups")?
                    .iter()
                    .map(group)
                    .collect::<Result<_>>()?;
            }

            _ => return Err(format!("unknown setting {name} = {value}").into()),
        }
    }

    Ok(options)
}

fn style(input: &Path) -> Result<()> {
    let file = File::new(fs::read_to_string(input)?);
    let options = options(input)?;
    let output = format(&file, &options).map_err(|error| error.message)?;

    let again = format(&File::new(output.as_str()), &options).map_err(|error| error.message)?;

    assert_eq!(again, output, "formatting again changes the output");

    expect(&input.with_file_name("output.luau"), &output)
}

fn selection(input: &Path) -> Result<()> {
    let marked = fs::read_to_string(input)?;
    let start = marked.find(CURSOR).ok_or("cursor")?;
    let end = marked.rfind(CURSOR).ok_or("cursor")?;
    let range = start..end - usize::from(end > start);
    let file = File::new(marked.replace(CURSOR, ""));

    let edit = format_range(&file, &options(input)?, &range).map_err(|error| error.message)?;

    let output = Edit::apply(file.text(), edit.into_iter().collect());

    expect(&input.with_file_name("output.luau"), &output)
}

fn organization(input: &Path) -> Result<()> {
    let options = options(input)?;
    let file = File::new(fs::read_to_string(input)?);
    let edits = organize(&file, &options).map_err(|error| error.message)?;
    let output = File::new(Edit::apply(file.text(), edits));

    let again = organize(&output, &options).map_err(|error| error.message)?;

    assert!(again.is_empty(), "sorting again changes the output");

    expect(&input.with_file_name("output.luau"), output.text())
}

fn closing(input: &Path) -> Result<()> {
    let marked = fs::read_to_string(input)?;
    let offset = marked.find(CURSOR).ok_or("cursor")?;
    let file = File::new(marked.replacen(CURSOR, "", 1));
    let edit = close(&file, offset);

    assert!(edit.iter().all(|edit| edit.range.start >= offset));

    let mut output = Edit::apply(file.text(), edit.into_iter().collect());
    output.insert(offset, CURSOR);

    expect(&input.with_file_name("output.luau"), &output)
}

fn insertion(input: &Path) -> Result<()> {
    let marked = fs::read_to_string(input)?;
    let offset = marked.find(CURSOR).ok_or("cursor")?;
    let file = File::new(marked.replacen(CURSOR, "", 1));
    let options = options(input)?;
    let statements = File::new(fs::read_to_string(input.with_file_name("import.luau"))?);

    let output = match Insertion::new(&file, &options, offset) {
        None => "-- no place for imports\n".to_owned(),

        Some(insertion) => {
            let taken = statements.names().bindings().find_map(|(_, binding)| {
                let name = &statements.text()[statements.node(binding.name?)];

                insertion
                    .is_taken(binding.kind.space(), name)
                    .then(|| format!("-- {name} is taken\n"))
            });

            if let Some(taken) = taken {
                taken
            } else {
                let edits = insertion
                    .insert(statements.text())
                    .map_err(|error| error.message)?;

                assert!(edits.iter().all(|edit| edit.range.end <= offset));

                Edit::apply(file.text(), edits)
            }
        }
    };

    expect(&input.with_file_name("output.luau"), &output)
}

harness! {
    { test = style, root = "tests/fixtures/style", pattern = r"input\.luau$" },
    { test = selection, root = "tests/fixtures/selection", pattern = r"input\.luau$" },
    { test = organization, root = "tests/fixtures/organize", pattern = r"input\.luau$" },
    { test = insertion, root = "tests/fixtures/insertion", pattern = r"input\.luau$" },
    { test = closing, root = "tests/fixtures/closing", pattern = r"input\.luau$" },
}
