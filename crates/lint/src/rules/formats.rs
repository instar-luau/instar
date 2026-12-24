use instar_syntax::string;

use vermis::{
    token::{Keyword, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind},
};

use crate::{Rule, context::Context};

const MAGIC: &[u8] = b"^$()%.[]*+-?";
const CLASSES: &[u8] = b"acdglpsuwxz";
const DATES: &[u8] = b"aAbBcdHIjmMpSUwWxXyYzZ%";

type Reason = &'static str;

pub(crate) fn call(context: &mut Context<'_>, node: NodeIndex) {
    if !context.is_enabled(Rule::FormatString) {
        return;
    }

    let NodeKind::Call { callee, arguments } = context.kind(node) else {
        return;
    };

    let Some((library, name)) = context.member(callee) else {
        return;
    };

    let Some((first, rest)) = context.arguments(arguments).split_first() else {
        return;
    };

    match (library, name) {
        (b"string", _) => function(context, name, first.node, rest),
        (b"os", b"date") => inspect(context, first.node, date),
        _ => {}
    }
}

pub(crate) fn method(context: &mut Context<'_>, node: NodeIndex) {
    if !context.is_enabled(Rule::FormatString) {
        return;
    }

    let NodeKind::MethodCall {
        receiver,
        method,
        arguments,
        ..
    } = context.kind(node)
    else {
        return;
    };

    let receiver = context.value(receiver);

    if string(context.tree, receiver).is_some() {
        function(
            context,
            context.text(method),
            receiver,
            context.arguments(arguments),
        );
    }
}

fn function(context: &mut Context<'_>, name: &[u8], first: NodeIndex, rest: &[ListEntry]) {
    match (name, rest) {
        (b"format", _) => inspect(context, first, format),
        (b"pack" | b"unpack", _) => inspect(context, first, |text| pack(text, false)),
        (b"packsize", _) => inspect(context, first, |text| pack(text, true)),

        (b"match" | b"gmatch", [expected, ..]) | (b"find", [expected] | [expected, _]) => {
            inspect(context, expected.node, |text| pattern(text).map(drop));
        }

        (b"find", [expected, _, is_plain, ..])
            if matches!(context.kind(is_plain.node), NodeKind::Boolean { token }
                if context.token(token) == TokenKind::Keyword(Keyword::False)) =>
        {
            inspect(context, expected.node, |text| pattern(text).map(drop));
        }

        (b"gsub", [expected, replaced, ..]) => {
            let mut captures = None;

            inspect(context, expected.node, |text| {
                captures = Some(pattern(text)?);

                Ok(())
            });

            inspect(context, replaced.node, |text| replacement(text, captures));
        }

        _ => {}
    }
}

fn inspect(
    context: &mut Context<'_>,
    node: NodeIndex,
    validate: impl FnOnce(&[u8]) -> Result<(), Reason>,
) {
    if let Some(text) = string(context.tree, node)
        && let Err(reason) = validate(&text)
    {
        context.report(Rule::FormatString, node, reason);
    }
}

fn skip_digits(text: &[u8]) -> &[u8] {
    let length = text.iter().take(2).take_while(|byte| byte.is_ascii_digit());

    &text[length.count()..]
}

fn format(mut text: &[u8]) -> Result<(), Reason> {
    while let Some(start) = text.iter().position(|byte| *byte == b'%') {
        text = &text[start + 1..];

        if let [b'%', rest @ ..] = text {
            text = rest;

            continue;
        }

        while let [b'-' | b'+' | b' ' | b'#' | b'0', rest @ ..] = text {
            text = rest;
        }

        text = skip_digits(text);

        if let [b'.', rest @ ..] = text {
            text = skip_digits(rest);
        }

        match text {
            [] => return Err("This format ends in the middle of a `%` specifier."),
            [kind, ..] if b"cdiouxXeEfgGqs*".contains(kind) => {}

            _ => {
                return Err(
                    "This format has an unknown `%` specifier. Write `%%` for a percent sign.",
                );
            }
        }
    }

    Ok(())
}

fn pack(mut text: &[u8], is_fixed: bool) -> Result<(), Reason> {
    while let [option, rest @ ..] = text {
        text = rest;

        let has_size = text.first().is_some_and(u8::is_ascii_digit);

        match option {
            b'c' if !has_size => return Err("`c` needs a size, as in `c8`."),

            b's' | b'z' if is_fixed => {
                return Err("`packsize` needs formats of a fixed size, not `s` or `z`.");
            }

            b'X' if text.first().is_none_or(|next| b"<>=!zX ".contains(next)) => {
                return Err("`X` needs an option with a size after it.");
            }

            option if !b"<>=!bBhHlLjJTiIfdnczsxX ".contains(option) => {
                return Err("This format has an unknown option.");
            }

            _ => {}
        }

        if !has_size || !matches!(option, b'!' | b'i' | b'I' | b'c' | b's') {
            continue;
        }

        let mut size = 0_i32;

        while let [digit @ b'0'..=b'9', rest @ ..] = text {
            size = size
                .checked_mul(10)
                .and_then(|size| size.checked_add(i32::from(digit - b'0')))
                .ok_or("This size is too large.")?;

            text = rest;
        }

        if *option != b'c' && !(1..=16).contains(&size) {
            return Err("Sizes of integers go from 1 to 16.");
        }
    }

    Ok(())
}

fn class(byte: u8) -> Result<(), Reason> {
    if byte.is_ascii_alphabetic() {
        if !CLASSES.contains(&byte.to_ascii_lowercase()) {
            return Err("This pattern has an unknown character class.");
        }
    } else if !MAGIC.contains(&byte) {
        return Err("`%` can only escape punctuation with a special meaning.");
    }

    Ok(())
}

fn pattern(mut text: &[u8]) -> Result<u8, Reason> {
    let mut open = Vec::new();
    let mut captures = 0_u8;

    while let [byte, rest @ ..] = text {
        text = rest;

        match byte {
            b'%' => {
                let [escaped, rest @ ..] = text else {
                    return Err("This pattern ends in the middle of a `%` escape.");
                };

                text = rest;

                match escaped {
                    b'0'..=b'9' => {
                        let index = escaped - b'0';

                        if index == 0 || index > captures || open.contains(&index) {
                            return Err("This pattern refers to a capture that is not complete.");
                        }
                    }

                    b'b' => {
                        let [_, _, rest @ ..] = text else {
                            return Err("`%b` needs two characters after it.");
                        };

                        text = rest;
                    }

                    b'f' if text.first() != Some(&b'[') => {
                        return Err("`%f` needs a set after it.");
                    }

                    b'f' => {}
                    escaped => class(*escaped)?,
                }
            }

            b'[' => text = set(text)?,

            b'(' => {
                captures = captures.saturating_add(1);
                open.push(captures);
            }

            b')' => {
                open.pop().ok_or("This `)` has no matching `(`.")?;
            }

            _ => {}
        }
    }

    if open.is_empty() {
        Ok(captures)
    } else {
        Err("This `(` is never closed.")
    }
}

fn set(text: &[u8]) -> Result<&[u8], Reason> {
    const UNCLOSED: Reason = "This `[` is never closed.";
    const RANGE: Reason = "Ranges in a set cannot start or end with a character class.";

    let mut text = text.strip_prefix(b"^").unwrap_or(text);
    text = text.strip_prefix(b"]").unwrap_or(text);

    loop {
        match text {
            [] | [b'%'] => return Err(UNCLOSED),
            [b']', rest @ ..] => return Ok(rest),
            [b'%', b'0'..=b'9', ..] => return Err("Sets cannot refer to captures."),

            [b'%', escaped, rest @ ..] => {
                class(*escaped)?;

                if let [b'-', next, ..] = rest
                    && *next != b']'
                {
                    return Err(RANGE);
                }

                text = rest;
            }

            [b'-', b'%', ..] => return Err(RANGE),
            [_, rest @ ..] => text = rest,
        }
    }
}

fn replacement(mut text: &[u8], captures: Option<u8>) -> Result<(), Reason> {
    while let Some(start) = text.iter().position(|byte| *byte == b'%') {
        match text[start + 1..] {
            [b'%', ref rest @ ..] => text = rest,

            [digit @ b'0'..=b'9', ref rest @ ..] => {
                if captures.is_some_and(|captures| digit - b'0' > captures.max(1)) {
                    return Err("The pattern has no capture with this number.");
                }

                text = rest;
            }

            _ => {
                return Err(
                    "This replacement has an unknown `%` escape. Write `%%` for a percent sign.",
                );
            }
        }
    }

    Ok(())
}

fn date(mut text: &[u8]) -> Result<(), Reason> {
    if text.contains(&0) {
        return Err("Dates cannot contain `\\0`.");
    }

    while let Some(start) = text.iter().position(|byte| *byte == b'%') {
        text = match &text[start + 1..] {
            [kind, rest @ ..] if DATES.contains(kind) => rest,

            _ => {
                return Err(
                    "This date format has an unknown `%` specifier. Write `%%` for a percent sign.",
                );
            }
        };
    }

    Ok(())
}
