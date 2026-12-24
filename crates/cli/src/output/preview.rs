use std::{
    io::{self, Write},
    iter::repeat_n,
};

use console::Term;
use owo_colors::Style;

use similar::{ChangeTag, InlineChange, InlineChangeMode, InlineChangeOptions, TextDiff};

use super::highlighting::Highlighting;

pub(crate) fn preview(
    output: &mut impl Write,
    name: &str,
    before: &str,
    after: &str,
    indent_width: usize,
) -> io::Result<()> {
    let difference = TextDiff::from_lines(before, after);
    let mut unified = difference.unified_diff();
    unified.header(name, name);

    if !console::colors_enabled() {
        return write!(output, "{unified}");
    }

    let painter = Painter {
        before: Highlighting::new(before),
        after: Highlighting::new(after),
        indent_width,
        is_terminal: Term::stdout().is_term(),
    };

    let mut options = InlineChangeOptions::new();
    options.mode(InlineChangeMode::Chars);

    let mut hunks = unified.iter_hunks().peekable();

    if hunks.peek().is_some() {
        let old = format!("--- {name}");
        let new = format!("+++ {name}");

        writeln!(output, "{}", Style::new().red().style(old))?;
        writeln!(output, "{}", Style::new().green().style(new))?;
    }

    for hunk in hunks {
        writeln!(output, "{}", Style::new().cyan().style(hunk.header()))?;

        for operation in hunk.ops() {
            for change in difference.iter_inline_changes_with_options(operation, options) {
                painter.line(output, &change)?;
            }
        }
    }

    Ok(())
}

struct Painter {
    before: Highlighting,
    after: Highlighting,
    indent_width: usize,

    is_terminal: bool,
}

impl Painter {
    fn line(&self, output: &mut impl Write, change: &InlineChange<'_, str>) -> io::Result<()> {
        let tag = change.tag();
        let row = background(tag, false);
        let fills_row = self.is_terminal && tag != ChangeTag::Equal;

        let gutter = if fills_row { row } else { Style::new() };

        let (highlighting, line, gutter) = match tag {
            ChangeTag::Delete => (&self.before, change.old_index(), gutter.red()),
            ChangeTag::Insert => (&self.after, change.new_index(), gutter.green()),
            ChangeTag::Equal => (&self.after, change.new_index(), gutter),
        };

        let line = line.expect("changes have a line");

        if fills_row {
            fill(output, row)?;
        }

        write!(output, "{}", gutter.style(tag))?;

        let (indentation, is_indentation_different) = indentation(change);
        let mut offset = 0;
        let mut column = 0;

        for (is_different, value) in change.values() {
            let content = value.trim_end_matches(['\r', '\n']);
            let boundary = indentation.saturating_sub(offset).min(content.len());

            for (start, part, is_different) in [
                (
                    0,
                    &content[..boundary],
                    *is_different || is_indentation_different,
                ),
                (boundary, &content[boundary..], *is_different),
            ] {
                let background = background(tag, is_different);

                for mut painted in highlighting.paint(line, offset + start, part, background) {
                    let expanded;

                    if self.is_terminal {
                        expanded = self.expand(painted.inner(), &mut column);
                        *painted.inner_mut() = &expanded;
                    }

                    write!(output, "{painted}")?;
                }
            }

            if !self.is_terminal {
                write!(output, "{}", &value[content.len()..])?;
            }

            offset += value.len();
        }

        if fills_row {
            fill(output, row)?;
        }

        if change.missing_newline() {
            writeln!(output, "\n\\ No newline at end of file")
        } else if self.is_terminal {
            writeln!(output)
        } else {
            Ok(())
        }
    }

    fn expand(&self, text: &str, column: &mut usize) -> String {
        let mut expanded = String::new();

        for (index, part) in text.split('\t').enumerate() {
            if index > 0 {
                let width = self.indent_width - *column % self.indent_width;
                expanded.push('→');
                expanded.extend(repeat_n(' ', width - 1));
                *column += width;
            }

            expanded.push_str(&part.replace(' ', "·"));
            *column += console::measure_text_width(part);
        }

        expanded
    }
}

fn indentation(change: &InlineChange<'_, str>) -> (usize, bool) {
    let mut length = 0;
    let mut has_difference = false;

    for (is_different, value) in change.values() {
        let part = value.len() - value.trim_start_matches([' ', '\t']).len();
        length += part;
        has_difference |= *is_different && part > 0;

        if part < value.len() {
            break;
        }
    }

    (length, has_difference)
}

fn fill(output: &mut impl Write, style: Style) -> io::Result<()> {
    write!(
        output,
        "{}\u{1b}[K{}",
        style.prefix_formatter(),
        style.suffix_formatter()
    )
}

fn background(tag: ChangeTag, is_different: bool) -> Style {
    let style = Style::new().truecolor(230, 237, 243);

    match (tag, is_different) {
        (ChangeTag::Delete, false) => style.on_truecolor(61, 28, 32),
        (ChangeTag::Delete, true) => style.on_truecolor(102, 39, 46),
        (ChangeTag::Insert, false) => style.on_truecolor(22, 49, 38),
        (ChangeTag::Insert, true) => style.on_truecolor(35, 83, 58),
        (ChangeTag::Equal, _) => Style::new(),
    }
}
