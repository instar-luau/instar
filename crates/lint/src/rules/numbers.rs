use std::str;

use vermis::tree::NodeIndex;

use crate::{Rule, context::Context};

pub(crate) fn precision(context: &mut Context<'_>, node: NodeIndex) {
    let bytes = context.text(node);

    if bytes.len() < 16 || !context.is_enabled(Rule::IntegerParsing) {
        return;
    }

    let digits: Vec<_> = bytes.iter().copied().filter(|byte| *byte != b'_').collect();

    let is_exact = match digits.as_slice() {
        [b'0', b'x' | b'X', digits @ ..] => is_exact_integer(digits, 16),
        [b'0', b'b' | b'B', digits @ ..] => is_exact_integer(digits, 2),

        digits if digits.iter().all(u8::is_ascii_digit) => {
            let text = str::from_utf8(digits).unwrap_or_default();
            let text = text.trim_start_matches('0');

            text.parse::<f64>()
                .is_ok_and(|value| format!("{value:.0}") == text)
        }

        _ => true,
    };

    if !is_exact {
        context.report(
            Rule::IntegerParsing,
            node,
            "This number is too large to store exactly.",
        );
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "Luau detects lost digits by converting back"
)]
fn is_exact_integer(digits: &[u8], radix: u32) -> bool {
    str::from_utf8(digits)
        .ok()
        .and_then(|digits| u128::from_str_radix(digits, radix).ok())
        .is_some_and(|value| value <= u128::from(u64::MAX) && value as f64 as u128 == value)
}
