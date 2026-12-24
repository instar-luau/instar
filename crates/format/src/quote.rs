use super::Quotes;

pub(crate) fn quote(literal: &str, style: Quotes) -> Option<String> {
    let content = &literal[1..literal.len() - 1];
    let has_single = content.contains('\'');
    let has_double = content.contains('"');

    let delimiter = match style {
        Quotes::Preserve => return None,
        Quotes::Double if has_double && !has_single => '\'',
        Quotes::Single if has_single && !has_double => '"',
        Quotes::Double => '"',
        Quotes::Single => '\'',
    };

    if literal.starts_with(delimiter) && !content.contains("\\'") && !content.contains("\\\"") {
        return None;
    }

    let mut result = String::with_capacity(literal.len() + 2);
    let mut characters = content.chars();
    result.push(delimiter);

    while let Some(character) = characters.next() {
        let character = match character {
            '\\' => match characters.next() {
                Some(quote @ ('\'' | '"')) => quote,

                Some(other) => {
                    result.extend(['\\', other]);
                    continue;
                }

                None => break,
            },

            other => other,
        };

        if character == delimiter {
            result.push('\\');
        }

        result.push(character);
    }

    result.push(delimiter);

    (result != literal).then_some(result)
}
