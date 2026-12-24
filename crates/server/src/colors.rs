use std::ops::Range;

use gen_lsp_types::{
    Color, ColorInformation, ColorPresentation, ColorPresentationParams, DocumentColorParams,
    TextEdit,
};

use instar_syntax::{File, Target, arithmetic, string, unwrap};
use vermis::tree::{NodeIndex, NodeKind};

use super::{Result, Snapshot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Constructor {
    New,
    Bytes,
    Hue,
    Hexadecimal,
}

pub(crate) fn colors(
    snapshot: &Snapshot,
    parameters: &DocumentColorParams,
) -> Result<Vec<ColorInformation>> {
    let path = snapshot.path(&parameters.text_document.uri)?;

    if !snapshot.project.is_roblox(&path)? {
        return Ok(Vec::new());
    }

    let file = snapshot.project.file(&path)?;

    Ok(file
        .tree()
        .nodes()
        .filter_map(|node| {
            let (_, [red, green, blue]) = color(&file, node)?;

            Some(ColorInformation {
                range: snapshot.range(&file, &file.node(node)),
                color: Color {
                    red: red as f32,
                    green: green as f32,
                    blue: blue as f32,
                    alpha: 1.0,
                },
            })
        })
        .collect())
}

pub(crate) fn presentations(
    snapshot: &Snapshot,
    parameters: &ColorPresentationParams,
) -> Result<Vec<ColorPresentation>> {
    let path = snapshot.path(&parameters.text_document.uri)?;

    let Color {
        red,
        green,
        blue,
        alpha,
    } = parameters.color;

    let is_valid = [red, green, blue]
        .iter()
        .all(|value| (0.0..=1.0).contains(value));

    if !is_valid || alpha < 1.0 || !snapshot.project.is_roblox(&path)? {
        return Ok(Vec::new());
    }

    let file = snapshot.project.file(&path)?;
    let range = snapshot.bytes(&file, parameters.range);

    let Some((used, _)) = file
        .tree()
        .nodes()
        .filter(|node| file.node(*node) == range)
        .find_map(|node| color(&file, node))
        .filter(|_| !has_comments(&file, &range))
    else {
        return Ok(Vec::new());
    };

    let [first, second, third] = [red, green, blue].map(|value| {
        (0..u8::MAX)
            .find(|byte| value * 255.0 < f32::from(*byte) + 0.5)
            .unwrap_or(u8::MAX)
    });

    let mut texts = vec![
        (
            Constructor::New,
            format!("Color3.new({red}, {green}, {blue})"),
        ),
        (
            Constructor::Bytes,
            format!("Color3.fromRGB({first}, {second}, {third})"),
        ),
        (
            Constructor::Hexadecimal,
            format!("Color3.fromHex(\"#{first:02x}{second:02x}{third:02x}\")"),
        ),
    ];

    texts.sort_by_key(|(constructor, _)| *constructor != used);

    Ok(texts
        .into_iter()
        .map(|(_, text)| ColorPresentation {
            label: text.clone(),
            text_edit: Some(TextEdit {
                range: parameters.range,
                new_text: text,
            }),
            additional_text_edits: None,
        })
        .collect())
}

fn has_comments(file: &File, range: &Range<usize>) -> bool {
    file.tree()
        .comments
        .iter()
        .any(|comment| range.contains(&file.range(comment.span()).start))
}

fn color(file: &File, node: NodeIndex) -> Option<(Constructor, [f64; 3])> {
    let tree = file.tree();

    let NodeKind::Call { callee, arguments } = tree.node(node).kind() else {
        return None;
    };

    let NodeKind::Field { receiver, name, .. } = tree.node(unwrap(tree, callee)).kind() else {
        return None;
    };

    if tree.text(receiver) != b"Color3"
        || !matches!(file.names().target(receiver), Some(Target::Global(_)))
    {
        return None;
    }

    let NodeKind::Arguments {
        opening,
        values,
        closing,
    } = tree.node(arguments).kind()
    else {
        return None;
    };

    if opening.is_some() && closing.is_none() {
        return None;
    }

    let constructor = match tree.text(name) {
        b"new" => Constructor::New,
        b"fromRGB" => Constructor::Bytes,
        b"fromHSV" => Constructor::Hue,
        b"fromHex" => Constructor::Hexadecimal,
        _ => return None,
    };

    let values = tree.list(values);

    if constructor == Constructor::Hexadecimal {
        let [value] = values else {
            return None;
        };

        let text = string(tree, value.node)?;

        return Some((constructor, hexadecimal(str::from_utf8(&text).ok()?)?));
    }

    if constructor == Constructor::New && values.is_empty() {
        return Some((constructor, [0.0; 3]));
    }

    let [first, second, third] = values else {
        return None;
    };

    let limit = if constructor == Constructor::Bytes {
        255.0
    } else {
        1.0
    };

    let read = |node| arithmetic(tree, node).filter(|value| (0.0..=limit).contains(value));
    let values = [read(first.node)?, read(second.node)?, read(third.node)?];

    let color = match constructor {
        Constructor::Bytes => values.map(|value| value / limit),
        Constructor::Hue => hue(values),
        Constructor::New | Constructor::Hexadecimal => values,
    };

    Some((constructor, color))
}

fn hexadecimal(text: &str) -> Option<[f64; 3]> {
    let text = text.strip_prefix('#').unwrap_or(text);

    let digits: Vec<_> = text
        .chars()
        .map(|digit| digit.to_digit(16).map(f64::from))
        .collect::<Option<_>>()?;

    match digits[..] {
        [red, green, blue] => Some([red, green, blue].map(|digit| digit / 15.0)),

        [first, second, third, fourth, fifth, sixth] => Some(
            [(first, second), (third, fourth), (fifth, sixth)]
                .map(|(high, low)| high.mul_add(16.0, low) / 255.0),
        ),

        _ => None,
    }
}

fn hue([hue, saturation, value]: [f64; 3]) -> [f64; 3] {
    [5.0, 3.0, 1.0].map(|shift| {
        let distance = hue.mul_add(6.0, shift).rem_euclid(6.0);
        let amount = distance.min(4.0 - distance).clamp(0.0, 1.0);

        (value * saturation).mul_add(-amount, value)
    })
}
