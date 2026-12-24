use vermis::{
    token::TokenKind,
    tree::{NodeIndex, NodeKind},
};

use crate::{Rule, context::Context};

pub(crate) fn escapes(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::String { token } = context.kind(node) else {
        return;
    };

    if context.token(token) == TokenKind::RawString {
        return;
    }

    let is_quoted = context.token(token) == TokenKind::QuotedString;
    let bytes = context.text(node);
    let start = context.file.node(node).start;
    let mut position = 0;

    while let Some(offset) = bytes[position..].iter().position(|byte| *byte == b'\\') {
        position += offset;

        let is_known = match bytes.get(position + 1) {
            Some(b'`' | b'{') => !is_quoted,

            Some(byte) => byte.is_ascii_digit() || b"abfnrtvzxu\\'\"\n\r".contains(byte),

            None => return,
        };

        if !is_known {
            let text = &context.file.text()[start + position..];
            let length = text.chars().take(2).map(char::len_utf8).sum::<usize>();

            context.report_range(
                Rule::BadStringEscape,
                node,
                start + position..start + position + length,
                "This backslash does nothing. Use `\\\\` for a real one.",
            );
        }

        position += 2;
    }
}
