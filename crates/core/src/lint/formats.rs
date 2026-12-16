use vermis::tree::{NodeIndex, NodeKind};

use crate::{
    lint::{calls::arguments_list, context::Context},
    syntax::literal::string,
};

const MAGIC: &[u8] = b"^$()%.[]*+-?)";
const CLASSES: &[u8] = b"acdglpsuwxz";

pub(super) fn check(context: &mut Context<'_, '_>, node: NodeIndex) {
    let tree = context.tree;

    match tree.node(node).kind {
        NodeKind::Call { callee, arguments } => {
            let NodeKind::Field { receiver, name, .. } = tree.node(callee).kind else {
                return;
            };

            let arguments = arguments_list(tree, arguments);

            let Some((first, rest)) = arguments.split_first() else {
                return;
            };

            if context.bindings().is_free(tree, receiver, "string") {
                library(context, tree.text(name), *first, rest);
            } else if context.bindings().is_free(tree, receiver, "os")
                && tree.text(name) == b"date"
                && let Some(text) = string(tree, *first)
                && let Some(error) = date(&text)
            {
                context.emit(
                    *first,
                    "FormatString",
                    &format!("Invalid date format: {error}."),
                );
            }
        }

        NodeKind::MethodCall {
            receiver,
            method,
            arguments,
            ..
        } => {
            let receiver = match tree.node(receiver).kind {
                NodeKind::Group { expression, .. } => expression,
                _ => receiver,
            };

            if string(tree, receiver).is_some() {
                library(
                    context,
                    tree.text(method),
                    receiver,
                    &arguments_list(tree, arguments),
                );
            }
        }

        _ => {}
    }
}

fn library(context: &mut Context<'_, '_>, name: &[u8], target: NodeIndex, arguments: &[NodeIndex]) {
    let tree = context.tree;
    let literal = |node: NodeIndex| string(tree, node);

    let report = |context: &mut Context<'_, '_>, node, kind: &str, error: &str| {
        context.emit(node, "FormatString", &format!("Invalid {kind}: {error}."));
    };

    match name {
        b"format" => {
            if let Some(error) = literal(target).and_then(|text| format(&text)) {
                report(context, target, "format string", error);
            }
        }

        b"pack" | b"packsize" | b"unpack" => {
            if let Some(error) = literal(target).and_then(|text| pack(&text, name == b"packsize")) {
                report(context, target, "pack format", error);
            }
        }

        b"match" | b"gmatch" | b"find" | b"gsub" => {
            let is_pattern = match (name, arguments.len()) {
                (_, 0) | (b"gsub", 1) => false,

                (b"find", 3..) => {
                    matches!(tree.node(arguments[2]).kind, NodeKind::Boolean { .. })
                        && tree.text(arguments[2]) == b"false"
                }

                _ => true,
            };

            if !is_pattern {
                return;
            }

            let mut captures = None;

            if let Some(text) = literal(arguments[0]) {
                match pattern(&text) {
                    Ok(count) => captures = Some(count),
                    Err(error) => report(context, arguments[0], "match pattern", error),
                }
            }

            if name == b"gsub"
                && let Some(error) =
                    literal(arguments[1]).and_then(|text| replacement(&text, captures))
            {
                report(context, arguments[1], "match replacement", error);
            }
        }

        _ => {}
    }
}

fn is_member(set: &[u8], byte: u8) -> bool {
    byte == 0 || set.contains(&byte)
}

fn is_digit(data: &[u8], index: usize) -> bool {
    data.get(index).is_some_and(u8::is_ascii_digit)
}

fn format(data: &[u8]) -> Option<&'static str> {
    let mut index = 0;

    while index < data.len() {
        if data[index] == b'%' {
            index += 1;

            if data.get(index) == Some(&b'%') {
                index += 1;

                continue;
            }

            while data
                .get(index)
                .is_some_and(|byte| is_member(b"-+ #0", *byte))
            {
                index += 1;
            }

            index += usize::from(is_digit(data, index));
            index += usize::from(is_digit(data, index));

            if data.get(index) == Some(&b'.') {
                index += 1;
                index += usize::from(is_digit(data, index));
                index += usize::from(is_digit(data, index));
            }

            match data.get(index) {
                None => return Some("unfinished format specifier"),

                Some(byte) if !is_member(b"cdiouxXeEfgGqs*", *byte) => {
                    return Some(
                        "invalid format specifier: must be a string format specifier or %",
                    );
                }

                Some(_) => {}
            }
        }

        index += 1;
    }

    None
}

fn pack(data: &[u8], is_fixed: bool) -> Option<&'static str> {
    let mut index = 0;

    while index < data.len() {
        let byte = data[index];

        if !is_member(b"<>=!bBhHlLjJTiIfdnczsxX ", byte) {
            return Some("unexpected character; must be a pack specifier or space");
        }

        if byte == b'c' && !is_digit(data, index + 1) {
            return Some("fixed-sized string format must specify the size");
        }

        if byte == b'X'
            && data
                .get(index + 1)
                .is_none_or(|next| is_member(b"<>=!zX ", *next))
        {
            return Some("X must be followed by a size specifier");
        }

        if is_fixed && matches!(byte, b'z' | b's') {
            return Some("pack specifier must be fixed-size");
        }

        if matches!(byte, b'!' | b'i' | b'I' | b'c' | b's') && is_digit(data, index + 1) {
            let mut size: u32 = 0;

            while is_digit(data, index + 1) && size <= (i32::MAX.unsigned_abs() - 9) / 10 {
                size = size * 10 + u32::from(data[index + 1] - b'0');
                index += 1;
            }

            if is_digit(data, index + 1) {
                return Some("size specifier is too large");
            }

            if byte != b'c' && !(1..=16).contains(&size) {
                return Some("integer size must be in range [1,16]");
            }
        }

        index += 1;
    }

    None
}

fn class(data: &[u8], index: usize) -> Option<&'static str> {
    let byte = data[index];

    if byte.is_ascii_alphabetic() {
        (!is_member(CLASSES, byte | b' '))
            .then_some("invalid character class, must refer to a defined class or its inverse")
    } else {
        (!is_member(MAGIC, byte)).then_some("expected a magic character after %")
    }
}

fn set(data: &[u8]) -> Option<&'static str> {
    let mut index = 0;

    while index < data.len() {
        if data[index] == b'%' {
            index += 1;

            if index == data.len() {
                return Some("unfinished character class");
            }

            if data[index].is_ascii_digit() {
                return Some("sets can not contain capture references");
            }

            if let Some(error) = class(data, index) {
                return Some(error);
            }

            if data.get(index + 1) == Some(&b'-') {
                return Some("character range can't include character sets");
            }
        } else if data[index] == b'-' && data.get(index + 1) == Some(&b'%') {
            return Some("character range can't include character sets");
        }

        index += 1;
    }

    None
}

fn pattern(data: &[u8]) -> Result<u8, &'static str> {
    let mut open = Vec::new();
    let mut total = 0;
    let mut index = 0;

    while index < data.len() {
        match data[index] {
            b'%' => {
                index += 1;

                let Some(&byte) = data.get(index) else {
                    return Err("unfinished character class");
                };

                if byte.is_ascii_digit() {
                    let capture = byte - b'0';

                    if capture == 0 {
                        return Err("invalid capture reference, must be 1-9");
                    }

                    if capture > total {
                        return Err("invalid capture reference, must refer to a valid capture");
                    }

                    if open.contains(&capture) {
                        return Err("invalid capture reference, must refer to a closed capture");
                    }
                } else if byte == b'b' {
                    if index + 2 >= data.len() {
                        return Err("missing brace characters for balanced match");
                    }

                    index += 2;
                } else if byte == b'f' {
                    if data.get(index + 1) != Some(&b'[') {
                        return Err("missing set after a frontier pattern");
                    }
                } else if let Some(error) = class(data, index) {
                    return Err(error);
                }
            }

            b'[' => {
                let mut end = index + 1;
                end += usize::from(data.get(end) == Some(&b'^'));
                end += usize::from(data.get(end) == Some(&b']'));

                while data.get(end).is_some_and(|byte| *byte != b']') {
                    end += usize::from(data[end] == b'%' && end + 1 < data.len());
                    end += 1;
                }

                if end >= data.len() {
                    return Err("expected ] at the end of the string to close a set");
                }

                if let Some(error) = set(&data[index + 1..end]) {
                    return Err(error);
                }

                index = end;
            }

            b'(' => {
                total = total.saturating_add(1);
                open.push(total);
            }

            b')' if open.pop().is_none() => {
                return Err("unexpected ) without a matching (");
            }

            _ => {}
        }

        index += 1;
    }

    if open.is_empty() {
        Ok(total)
    } else {
        Err("expected ) at the end of the string to close a capture")
    }
}

fn replacement(data: &[u8], captures: Option<u8>) -> Option<&'static str> {
    let mut index = 0;

    while index < data.len() {
        if data[index] == b'%' {
            index += 1;

            let Some(&byte) = data.get(index) else {
                return Some("unfinished replacement");
            };

            if byte != b'%' && !byte.is_ascii_digit() {
                return Some("unexpected replacement character; must be a digit or %");
            }

            if byte.is_ascii_digit() && captures.is_some_and(|count| byte - b'0' > count) {
                return Some("invalid capture index, must refer to pattern capture");
            }
        }

        index += 1;
    }

    None
}

fn date(data: &[u8]) -> Option<&'static str> {
    let mut index = 0;

    while index < data.len() {
        if data[index] == b'%' {
            index += 1;

            let Some(&byte) = data.get(index) else {
                return Some("unfinished replacement");
            };

            if byte != b'%' && !is_member(b"aAbBcdHIjmMpSUwWxXyYzZ", byte) {
                return Some(
                    "unexpected replacement character; must be a date format specifier or %",
                );
            }
        }

        if data[index] == 0 {
            return Some("date format can not contain null characters");
        }

        index += 1;
    }

    None
}
