//! Names that linting knows without asking Luau.

use std::{error::Error, fmt::Write as _};

use instar_lint::{Options, Preset, Rule, Symbols, check};
use instar_syntax::File;
use instar_types::builtins;

#[test]
fn every_builtin_is_known() -> Result<(), Box<dyn Error>> {
    let mut text = "--!nocheck\n".to_owned();

    for builtin in builtins()? {
        if builtin.is_member || builtin.is_type_function {
            continue;
        }

        if builtin.is_type {
            writeln!(text, "type _{0} = typeof(nil :: {0}<any>)", builtin.name)?;
        } else {
            writeln!(text, "print({})", builtin.name)?;
        }
    }

    let findings = check(
        &File::new(text),
        &Options::new(Preset::All),
        &Symbols::default(),
    )
    .map_err(|error| error.message)?;

    let unknown: Vec<_> = findings
        .iter()
        .filter(|finding| matches!(finding.rule, Rule::UnknownGlobal | Rule::UnknownType))
        .map(|finding| finding.message.as_ref())
        .collect();

    assert_eq!(unknown, [] as [&str; 0]);

    Ok(())
}
