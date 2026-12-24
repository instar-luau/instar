//! Formatting keeps every token and comment, wherever comments and exempt code are, and settles
//! at once.

use std::{
    borrow::Cow,
    error::Error,
    fs,
    num::NonZeroUsize,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use instar_fixtures::records;
use instar_format::{Indentation, Insertion, LineEnding, Options, Order, Quotes, format};
use instar_syntax::{Edit, File, string};

use vermis::{
    token::{Symbol, TokenKind},
    tree::NodeKind,
};

const COMMENTS: [&str; 4] = [
    " -- note\n",
    " --[[ note ]] ",
    "\n-- note\n",
    "\n--[[\n]]\n",
];

const IMPORTS: &str = "local inserted_module = require('./inserted')
local inserted_member = inserted_module.member
type InsertedType = inserted_module.Type
local InsertedService = game:GetService('InsertedService')
";

fn styles() -> [Options; 3] {
    let width = |width| NonZeroUsize::new(width).expect("nonzero width");

    [
        Options::default(),
        Options {
            width: width(20),
            indentation: Indentation::Spaces,
            quotes: Quotes::Single,
            ..Options::default()
        },
        Options {
            width: width(60),
            line_ending: LineEnding::CarriageReturnLineFeed,
            order: Order::Grouped,
            ..Options::default()
        },
    ]
}

fn contents(file: &File, is_sorted: bool) -> Vec<Cow<'_, [u8]>> {
    let tree = file.tree();
    let mut contents = Vec::with_capacity(tree.tokens.len() + tree.comments.len());
    let mut strings = Vec::new();

    for index in tree.nodes() {
        if let NodeKind::String { token } = tree.node(index).kind()
            && let Some(value) = string(tree, index)
        {
            strings.push((tree.token(token).span().start, value));
        }
    }

    strings.sort_by_key(|(start, _)| *start);

    let mut strings = strings.into_iter().peekable();

    let mut tokens: Vec<_> = tree.tokens.iter().chain(&tree.comments).collect();
    tokens.sort_by_key(|token| token.span().start);

    for token in tokens {
        let text = token.bytes(tree.source);

        match token.kind {
            TokenKind::EndOfFile | TokenKind::Symbol(Symbol::Comma | Symbol::Semicolon) => {}

            TokenKind::Comment | TokenKind::BlockComment => contents.push(Cow::Owned(
                text.split(u8::is_ascii_whitespace)
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join(&b' '),
            )),

            _ => contents.push(
                strings
                    .next_if(|(start, _)| *start == token.span().start)
                    .map_or(Cow::Borrowed(text), |(_, value)| value),
            ),
        }
    }

    if is_sorted {
        contents.sort_unstable();
    }

    contents
}

fn check(text: &str, options: &Options) -> Result<(), String> {
    let file = File::new(text);

    let Ok(output) = format(&file, options) else {
        return Ok(());
    };

    let formatted = File::new(output.as_str());
    let is_sorted = options.order != Order::Preserve;

    if contents(&file, is_sorted) != contents(&formatted, is_sorted) {
        return Err(format!("lost code:\n{text}\n=>\n{output}"));
    }

    match format(&formatted, options) {
        Ok(again) if again == output => Ok(()),
        Ok(again) => Err(format!("unsettled:\n{text}\n=>\n{output}\n=>\n{again}")),
        Err(error) => Err(format!("{}:\n{text}\n=>\n{output}", error.message)),
    }
}

fn check_insertion(text: &str, options: &Options) -> Result<(), String> {
    let Ok(formatted) = format(&File::new(text), options) else {
        return Ok(());
    };

    let file = File::new(formatted.as_str());

    let Some(insertion) = Insertion::new(&file, options, formatted.len()) else {
        return Err(format!("no place for imports:\n{formatted}"));
    };

    let edits = insertion
        .insert(IMPORTS)
        .map_err(|error| error.message.into_owned())?;

    let output = File::new(Edit::apply(&formatted, edits));

    if let Some(error) = output.errors().next() {
        return Err(format!("{}:\n{}", error.message, output.text()));
    }

    let mut expected = contents(&file, true);
    let imports = File::new(IMPORTS);
    expected.extend(contents(&imports, true));
    expected.sort_unstable();

    if contents(&output, true) != expected {
        return Err(format!("lost code:\n{formatted}\n=>\n{}", output.text()));
    }

    match format(&output, options) {
        Ok(again) if again == output.text().as_ref() => Ok(()),

        Ok(again) => Err(format!(
            "unsettled:\n{formatted}\n=>\n{}\n=>\n{again}",
            output.text()
        )),

        Err(error) => Err(format!("{}:\n{}", error.message, output.text())),
    }
}

fn check_all<Item: Sync>(items: &[Item], check: impl Fn(&Item) -> Result<(), String> + Sync) {
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism().map_or(1, NonZeroUsize::get);

    let mut failures: Vec<_> = thread::scope(|scope| {
        let workers: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut failures = Vec::new();

                    while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                        failures.extend(check(item).err());
                    }

                    failures
                })
            })
            .collect();

        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("formatter panicked"))
            .collect()
    });

    failures.sort_by_key(String::len);

    assert!(!items.is_empty(), "nothing to check");

    assert!(
        failures.is_empty(),
        "{} failures\n\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n\n")
    );
}

fn inputs() -> Result<Vec<String>, Box<dyn Error>> {
    let mut pending = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/style")];
    let mut inputs = Vec::new();

    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();

            if path.is_dir() {
                pending.push(path);
            } else if path.ends_with("input.luau") {
                inputs.push(fs::read_to_string(path)?);
            }
        }
    }

    Ok(inputs)
}

fn starts(text: &str) -> Vec<usize> {
    let file = File::new(text);

    file.tree()
        .tokens
        .iter()
        .map(|token| file.range(token.span()).start)
        .collect()
}

#[test]
fn files_keep_their_contents() -> Result<(), Box<dyn Error>> {
    let styles = styles();

    check_all(&records()?, |record| {
        styles
            .iter()
            .try_for_each(|style| check(&record.text, style))
    });

    Ok(())
}

#[test]
fn inserted_imports_need_no_formatting() -> Result<(), Box<dyn Error>> {
    let styles = styles();
    let mut texts = inputs()?;
    texts.extend(records()?.into_iter().map(|record| record.text));

    check_all(&texts, |text| {
        styles
            .iter()
            .try_for_each(|style| check_insertion(text, style))
    });

    Ok(())
}

#[test]
fn comments_survive_everywhere() -> Result<(), Box<dyn Error>> {
    let styles = styles();

    check_all(&inputs()?, |text| {
        for start in starts(text) {
            for comment in COMMENTS {
                let mut commented = text.clone();
                commented.insert_str(start, comment);

                styles
                    .iter()
                    .try_for_each(|style| check(&commented, style))?;
            }
        }

        Ok(())
    });

    Ok(())
}

#[test]
fn exempt_code_survives_everywhere() -> Result<(), Box<dyn Error>> {
    let styles = styles();

    check_all(&inputs()?, |text| {
        let starts = starts(text);

        for (position, start) in starts.iter().enumerate() {
            let mut open = text.clone();
            open.insert_str(*start, " -- stylua: ignore start\n");
            styles.iter().try_for_each(|style| check(&open, style))?;

            for end in starts[position..].iter().take(4) {
                let mut closed = text.clone();
                closed.insert_str(*end, " -- format: on\n");
                closed.insert_str(*start, " -- format: off\n");
                styles.iter().try_for_each(|style| check(&closed, style))?;
            }
        }

        Ok(())
    });

    Ok(())
}
