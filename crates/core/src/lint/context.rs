use std::{cell::OnceCell, iter, ops::Range};

use vermis::tree::{NodeIndex, Tree};

use crate::{
    analysis::{Analysis, analyze},
    lint::{Finding, Fix, Prepared, Symbols},
    settings::{check::Mode, lint::Severity},
    syntax::bindings::Bindings,
};

pub(super) struct Context<'tree, 'source> {
    pub(super) tree: &'tree Tree<'source>,
    pub(super) source: &'source str,
    pub(super) settings: &'tree Prepared,
    pub(super) mode: Mode,
    pub(super) symbols: &'tree Symbols,
    pub(super) bindings: &'tree OnceCell<Bindings>,
    pub(super) findings: Vec<Finding>,
    pub(super) lines: &'tree OnceCell<Vec<usize>>,
    pub(super) analysis: &'tree OnceCell<Analysis>,
}

impl<'tree> Context<'tree, '_> {
    pub(super) fn enabled(&self, rule: &str) -> Option<Severity> {
        let is_filtered = match rule {
            "UnknownGlobal" => self.mode != Mode::NoCheck,
            "ImplicitReturn" => self.mode == Mode::Strict,
            _ => false,
        };

        self.settings.enabled(rule).filter(|_| !is_filtered)
    }

    pub(super) fn is_active(&self, rules: &[&str]) -> bool {
        rules.iter().any(|rule| self.enabled(rule).is_some())
    }

    pub(super) fn bindings(&self) -> &'tree Bindings {
        self.bindings.get_or_init(|| Bindings::new(self.tree))
    }

    pub(super) fn analysis(&self) -> &'tree Analysis {
        self.analysis.get_or_init(|| analyze(self.source))
    }

    pub(super) fn lines(&self) -> &'tree [usize] {
        self.lines.get_or_init(|| {
            iter::once(0)
                .chain(
                    self.source
                        .match_indices('\n')
                        .map(|(offset, _)| offset + 1),
                )
                .collect()
        })
    }

    pub(super) fn emit_with_fixes(
        &mut self,
        node: NodeIndex,
        rule: &str,
        message: &str,
        fixes: Vec<Fix>,
    ) {
        let span = self.tree.node(node).span;

        self.emit_range(span.start..span.end, rule, message, fixes);
    }

    pub(super) fn emit_range(
        &mut self,
        range: Range<usize>,
        rule: &str,
        message: &str,
        fixes: Vec<Fix>,
    ) {
        if let Some(severity) = self.enabled(rule) {
            self.findings.push(Finding {
                rule: rule.to_owned(),
                severity,
                range,
                message: message.to_owned(),
                fixes,
            });
        }
    }

    pub(super) fn emit(&mut self, node: NodeIndex, rule: &str, message: &str) {
        self.emit_with_fixes(node, rule, message, Vec::new());
    }
}
