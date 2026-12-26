use instar_syntax::{Error, File};
use vermis::tree::Tag;

use super::{
    Finding, Options, Symbols,
    context::Context,
    rules::{
        assignments, branches, calls, comments, conditions, deprecations, flow, formats, functions,
        globals, layout, locals, loops, numbers, operators, roblox, strings, tables,
    },
    suppression,
};

/// Finds code that breaks enabled rules, in source order.
///
/// A file with syntax errors has no findings.
///
/// # Errors
/// An `-- instar-lint` comment is misplaced or names an unknown rule.
pub fn check(file: &File, options: &Options, symbols: &Symbols) -> Result<Vec<Finding>, Error> {
    if file.errors().len() > 0 {
        return Ok(Vec::new());
    }

    let mut context = Context::new(file, options, symbols);
    let mut repeats = loops::Repeats::default();

    for node in context.tree.nodes() {
        match context.tree.node(node).tag() {
            Tag::Field => deprecations::member(&mut context, node),

            Tag::Block => {
                let statements = context.statements(node);
                layout::continuations(&mut context, statements);
                flow::unreachable(&mut context, statements);
                functions::duplicates(&mut context, statements);
                assignments::swaps(&mut context, statements);
            }

            Tag::String => strings::escapes(&mut context, node),
            Tag::Number => numbers::precision(&mut context, node),

            Tag::Table => {
                tables::mixed(&mut context, node);
                tables::duplicates(&mut context, node);
            }

            Tag::TypeTable => tables::duplicates(&mut context, node),

            Tag::Call => {
                calls::call(&mut context, node);
                tables::operations(&mut context, node);
                formats::call(&mut context, node);
                deprecations::environments(&mut context, node);
                roblox::constructors(&mut context, node);
                repeats.call(&context, node);
            }

            Tag::MethodCall => {
                formats::method(&mut context, node);
                roblox::players(&mut context, node);
            }

            Tag::CallStatement => calls::discarded(&mut context, node),
            Tag::Binary => operators::binary(&mut context, node),

            Tag::Assignment | Tag::CompoundAssignment | Tag::Local | Tag::Constant => {
                assignments::check(&mut context, node);
                repeats.assignment(&context, node);
            }

            Tag::If => branches::check(&mut context, node),

            Tag::Branch | Tag::Conditional => conditions::check(&mut context, node),

            Tag::While | Tag::Repeat | Tag::NumericFor | Tag::GenericFor => {
                conditions::check(&mut context, node);
                loops::check(&mut context, node);
                repeats.leave_loop(&mut context, node);
            }

            Tag::Class | Tag::Declaration => context.define(node),

            Tag::Function => {
                context.define(node);
                functions::returns(&mut context, node);
                repeats.leave_function(&context, node);
            }

            _ => {}
        }
    }

    layout::same_line(&mut context);
    conditions::repeated(&mut context);
    deprecations::functions(&mut context);
    locals::check(&mut context);
    globals::check(&mut context);
    comments::check(&mut context);

    let mut findings = context.findings;

    findings.sort_by(|left, right| {
        (left.range.start, left.range.end, left.rule).cmp(&(
            right.range.start,
            right.range.end,
            right.rule,
        ))
    });

    findings.dedup_by(|left, right| left.rule == right.rule && left.range == right.range);
    suppression::apply(file, &mut findings)?;

    Ok(findings)
}
