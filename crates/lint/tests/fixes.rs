//! Fixes leave code that still parses, and safe fixes settle.

use std::error::Error;

use instar_fixtures::records;
use instar_lint::{Options, Preset, Symbols, check, fix};
use instar_syntax::{Edit, File};

#[test]
fn fixed_files_parse() -> Result<(), Box<dyn Error>> {
    let mut options = Options::new(Preset::All);
    options.unused.parameters = true;
    options.unused.loop_variables = true;
    options.unused.global_functions = true;

    let symbols = Symbols::default();
    let mut failures = Vec::new();
    let mut count = 0;

    for record in records()? {
        let file = File::new(record.text.as_str());

        let Ok(findings) = check(&file, &options, &symbols) else {
            continue;
        };

        for finding in &findings {
            for fix in fix(&file, finding) {
                count += 1;

                let text = Edit::apply(file.text(), fix.edits);
                let fixed = File::new(text.as_str());

                let has_finding = || {
                    check(&fixed, &options, &symbols).is_ok_and(|remaining| {
                        remaining
                            .iter()
                            .filter(|remaining| remaining.rule == finding.rule)
                            .count()
                            >= findings
                                .iter()
                                .filter(|other| other.rule == finding.rule)
                                .count()
                    })
                };

                let reason = match fixed.errors().next() {
                    Some(error) => error.message,
                    None if fix.is_safe && has_finding() => "the finding remains".into(),
                    None => continue,
                };

                failures.push(format!(
                    "{}: {} at {}: {reason}",
                    record.name, fix.title, finding.range.start
                ));
            }
        }
    }

    assert!(count > 0, "no fixes ran");
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    Ok(())
}
