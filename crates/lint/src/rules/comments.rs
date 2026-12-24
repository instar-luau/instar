use vermis::tree::{NodeKind, Tag};

use crate::{Rule, context::Context, suppression, symbols::attribute};

pub(crate) fn check(context: &mut Context<'_>) {
    let tree = context.tree;
    let code = tree.tokens[0].span().start;
    let mut has_mode = false;

    for comment in &tree.comments {
        let range = context.file.range(comment.span());

        let Some(directive) = context.file.text()[range.clone()].strip_prefix("--!") else {
            continue;
        };

        if directive.is_empty() || directive.starts_with([' ', '\t', '\r', '\n']) {
            continue;
        }

        let words: Vec<_> = directive.split_whitespace().collect();

        let message = match words.as_slice() {
            _ if comment.span().start >= code => Some("Move this above the first line of code."),

            ["strict" | "nonstrict" | "nocheck"] if has_mode => {
                Some("An earlier comment already chose the type checking mode.")
            }

            ["strict" | "nonstrict" | "nocheck"] => {
                has_mode = true;

                None
            }

            ["nolint", ..] => suppression::luau(&directive["nolint".len()..])
                .any(|rule| rule.is_none())
                .then_some("There is no lint rule with this name."),

            ["native"] | ["optimize", "0" | "1" | "2"] => None,

            ["optimize", ..] => Some("Choose optimization level `0`, `1`, or `2`."),

            ["strict" | "nonstrict" | "nocheck" | "native", ..] => {
                Some("Remove the text after the first word.")
            }

            _ => Some("Luau does not know this directive."),
        };

        if let Some(message) = message {
            context.report_range(Rule::CommentDirective, tree.root(), range, message);
        }
    }

    if context.is_enabled(Rule::RedundantNativeAttribute)
        && context.file.headers().any(|header| header == "native")
    {
        native_attributes(context);
    }
}

fn native_attributes(context: &mut Context<'_>) {
    for node in context.tree.nodes() {
        if context.tree.node(node).tag() == Tag::Function
            && let NodeKind::Function { attributes, .. } = context.kind(node)
            && let Some((attribute, _)) = attribute(context.tree, attributes, b"native")
        {
            context.report(
                Rule::RedundantNativeAttribute,
                attribute,
                "`--!native` already covers the whole file.",
            );
        }
    }
}
