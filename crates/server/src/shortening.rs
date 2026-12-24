use std::{iter, ops::Range};

const REST: &str = "\u{2026}";

pub(crate) fn brief(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let brief = fit(&text, limit);

    if width(&brief) <= limit {
        return brief;
    }

    brief
        .chars()
        .take(limit.saturating_sub(1))
        .chain(REST.chars())
        .collect()
}

struct Shape {
    groups: Vec<Range<usize>>,
    separators: Vec<Range<usize>>,
}

fn shape(text: &str) -> Shape {
    let mut shape = Shape {
        groups: Vec::new(),
        separators: Vec::new(),
    };

    let mut depth = 0_usize;
    let mut start = 0;
    let mut quote = None;

    for (index, character) in text.char_indices() {
        if quote.is_some() {
            if quote == Some(character) {
                quote = None;
            }

            continue;
        }

        match character {
            '"' | '\'' => quote = Some(character),

            '(' | '{' | '<' | '[' => {
                if depth == 0 {
                    start = index + 1;
                }

                depth += 1;
            }

            ')' | '}' | '>' | ']' if depth > 0 && !text[..index].ends_with('-') => {
                depth -= 1;

                if depth == 0 {
                    shape.groups.push(start..index);
                }
            }

            ',' if depth == 0 => shape.separators.push(index..index + 1),

            '|' | '&' if depth == 0 => {
                let before = text[..index].trim_end().len();

                shape.separators.push(before..index + 1);
            }

            _ => {}
        }
    }

    shape
}

fn width(text: &str) -> usize {
    text.chars().count()
}

fn fit(text: &str, limit: usize) -> String {
    if width(text) <= limit {
        return text.to_owned();
    }

    if let Some((name, definitions)) = text.split_once(" where ") {
        let definition = definitions
            .split(" ; ")
            .find_map(|definition| definition.strip_prefix(name)?.strip_prefix(" = "));

        return fit(definition.unwrap_or(name), limit);
    }

    let Shape { groups, separators } = shape(text);

    if separators.is_empty() {
        return collapse(text, &groups, limit);
    }

    let starts = iter::once(0).chain(separators.iter().map(|separator| separator.start));
    let ends = separators.iter().map(|separator| separator.start);

    let parts: Vec<_> = starts
        .zip(ends.chain([text.len()]))
        .map(|(start, end)| &text[start..end])
        .collect();

    let mut kept: Vec<String> = Vec::new();
    let mut used = 0;

    for (position, part) in parts.iter().enumerate() {
        let least = collapse(part, &shape(part).groups, 0);

        let rest = if position + 1 == parts.len() { 0 } else { 3 };

        if used + width(&least) + rest > limit && position > 0 {
            break;
        }

        used += width(&least);
        kept.push(least);
    }

    let is_whole = kept.len() == parts.len();

    let mut spare = limit.saturating_sub(used + if is_whole { 0 } else { 4 });

    for (least, part) in kept.iter_mut().zip(&parts) {
        let before = width(least);
        let fuller = collapse(part, &shape(part).groups, before + spare);

        if width(&fuller) <= before + spare {
            spare = (before + spare).saturating_sub(width(&fuller));
            *least = fuller;
        }

        spare = spare.min(limit);
    }

    let mut result = kept.concat();

    if let Some(separator) = separators.get(kept.len() - 1).filter(|_| !is_whole) {
        result.push_str(&text[separator.clone()]);
        result.push(' ');
        result.push_str(REST);
    }

    result
}

fn collapse(text: &str, groups: &[Range<usize>], limit: usize) -> String {
    if width(text) <= limit {
        return text.to_owned();
    }

    let content: usize = groups
        .iter()
        .map(|group| width(&text[group.clone()]).saturating_sub(1))
        .sum();

    let mut spare = limit.saturating_sub(width(text) - content);
    let mut result = String::new();
    let mut end = 0;

    for group in groups {
        let inner = &text[group.clone()];
        let trimmed = inner.trim();
        let margin = width(inner) - width(trimmed);
        let brief = fit(trimmed, (spare + 1).saturating_sub(margin));

        result.push_str(&text[end..group.start]);

        if width(inner) <= 1 {
            result.push_str(inner);
        } else if brief != REST && width(&brief) + margin <= spare + 1 {
            spare = (spare + 1).saturating_sub(width(&brief) + margin);
            result.push_str(&inner.replacen(trimmed, &brief, 1));
        } else {
            result.push_str(REST);
        }

        end = group.end;
    }

    result.push_str(&text[end..]);

    result
}
