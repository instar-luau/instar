use std::{borrow::Cow, fmt::Write as _, iter::Peekable, slice::Iter};

use vermis::{
    lexer,
    token::TokenKind,
    tree::{NodeIndex, NodeKind, Tree},
};

/// Returns the bytes that a string node stands for, unless it is malformed or interpolated.
#[must_use]
pub fn string<'source>(tree: &Tree<'source>, node: NodeIndex) -> Option<Cow<'source, [u8]>> {
    let NodeKind::String { token } = tree.node(node).kind() else {
        return None;
    };

    let token = tree.token(token);
    let bytes = &tree.source[token.span().start..token.span().end];

    match token.kind {
        TokenKind::QuotedString | TokenKind::InterpolatedStringSimple => {
            unescape(&bytes[1..bytes.len() - 1])
        }

        TokenKind::RawString => {
            let width = 2 + bytes[1..].iter().take_while(|byte| **byte == b'=').count();

            Some(normalize(&bytes[width..bytes.len() - width]))
        }

        _ => None,
    }
}

fn normalize(content: &[u8]) -> Cow<'_, [u8]> {
    let content = content
        .strip_prefix(b"\r\n")
        .or_else(|| content.strip_prefix(b"\n"))
        .unwrap_or(content);

    if !content.windows(2).any(|pair| pair == b"\r\n") {
        return Cow::Borrowed(content);
    }

    let mut bytes = content.iter().copied().peekable();
    let mut result = Vec::with_capacity(content.len());

    while let Some(byte) = bytes.next() {
        if byte != b'\r' || bytes.peek() != Some(&b'\n') {
            result.push(byte);
        }
    }

    Cow::Owned(result)
}

fn unescape(content: &[u8]) -> Option<Cow<'_, [u8]>> {
    if !content.contains(&b'\\') {
        return Some(Cow::Borrowed(content));
    }

    let mut bytes = content.iter().peekable();
    let mut result = Vec::with_capacity(content.len());

    while let Some(&byte) = bytes.next() {
        if byte == b'\\' {
            escape(&mut bytes, &mut result)?;
        } else {
            result.push(byte);
        }
    }

    Some(Cow::Owned(result))
}

fn escape(bytes: &mut Peekable<Iter<'_, u8>>, result: &mut Vec<u8>) -> Option<()> {
    match *bytes.next()? {
        b'a' => result.push(0x07),
        b'b' => result.push(0x08),
        b'f' => result.push(0x0c),
        b'n' | b'\n' => result.push(b'\n'),
        b'r' => result.push(b'\r'),
        b't' => result.push(b'\t'),
        b'v' => result.push(0x0b),

        b'\r' => {
            bytes.next_if(|byte| **byte == b'\n');
            result.push(b'\n');
        }

        b'x' => {
            let high = digit(*bytes.next()?, 16)?;
            let low = digit(*bytes.next()?, 16)?;
            result.push((high * 16 + low) as u8);
        }

        b'z' => while bytes.next_if(|byte| is_space(**byte)).is_some() {},
        b'u' => codepoint(bytes, result)?,

        first @ b'0'..=b'9' => {
            let mut code = digit(first, 10)?;

            for _ in 0..2 {
                let Some(next) = bytes.next_if(|byte| byte.is_ascii_digit()) else {
                    break;
                };

                code = code * 10 + digit(*next, 10)?;
            }

            result.push(u8::try_from(code).ok()?);
        }

        other => result.push(other),
    }

    Some(())
}

fn codepoint(bytes: &mut Peekable<Iter<'_, u8>>, result: &mut Vec<u8>) -> Option<()> {
    bytes.next_if(|byte| **byte == b'{')?;
    let mut code = digit(*bytes.next()?, 16)?;

    loop {
        match *bytes.next()? {
            b'}' => break,
            byte => code = code.checked_mul(16)?.checked_add(digit(byte, 16)?)?,
        }
    }

    let continuation = |shift: u32| (0x80 | (code >> shift & 0x3f)) as u8;

    match code {
        0..0x80 => result.push(code as u8),
        0x80..0x800 => result.extend([(0xc0 | code >> 6) as u8, continuation(0)]),

        0x800..0x1_0000 => {
            result.extend([(0xe0 | code >> 12) as u8, continuation(6), continuation(0)]);
        }

        0x1_0000..0x11_0000 => result.extend([
            (0xf0 | code >> 18) as u8,
            continuation(12),
            continuation(6),
            continuation(0),
        ]),

        _ => return None,
    }

    Some(())
}

fn digit(byte: u8, radix: u32) -> Option<u32> {
    char::from(byte).to_digit(radix)
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

/// Writes text as a string literal in double quotes.
#[must_use]
pub fn quoted(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');

    for character in text.chars() {
        match character {
            '\\' => quoted.push_str(r"\\"),
            '"' => quoted.push_str("\\\""),

            character if character.is_ascii_control() => {
                write!(quoted, "\\{:03}", u32::from(character))
                    .expect("writing to a string failed");
            }

            character => quoted.push(character),
        }
    }

    quoted.push('"');

    quoted
}

/// Returns whether text can name a variable.
#[must_use]
pub fn is_name(text: &str) -> bool {
    let lexemes = lexer::lex(text.as_bytes());

    matches!(lexemes.tokens.as_slice(), [token, _]
        if token.kind == TokenKind::Name && token.span().start == 0 && token.span().end == text.len())
}
