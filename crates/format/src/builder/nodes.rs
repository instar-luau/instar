use vermis::tree::{Element, NodeIndex, NodeKind};

use super::cursor::Builder;
use crate::document::Layout;

impl Builder<'_> {
    pub(crate) fn node(&mut self, index: NodeIndex) {
        let tree = self.tree;
        let kind = tree.node(index).kind();

        match kind {
            NodeKind::Root { block, .. } => self.root(block),
            NodeKind::Block { statements } => self.statements(tree.list(statements)),

            NodeKind::Local {
                bindings, values, ..
            }
            | NodeKind::Constant {
                bindings, values, ..
            } => {
                self.token();
                self.space();
                self.assignment(tree.list(bindings), tree.list(values));
            }

            NodeKind::Assignment {
                targets, values, ..
            } => {
                self.assignment(tree.list(targets), tree.list(values));
            }

            NodeKind::CompoundAssignment { target, value, .. } => {
                self.node(target);
                self.space();
                self.token();
                self.value(|builder| builder.node(value));
            }

            NodeKind::Return { values, .. } => {
                self.token();
                self.returned(tree.list(values));
            }

            NodeKind::If {
                branches,
                otherwise,
                ..
            } => self.branches(tree.list(branches), otherwise),

            NodeKind::While {
                condition, body, ..
            } => {
                self.framed(|builder| builder.condition(condition));
                self.body(body);
                self.token();
            }

            NodeKind::Repeat {
                body, condition, ..
            } => self.repeat(body, condition),

            NodeKind::NumericFor { .. } | NodeKind::GenericFor { .. } => self.iteration(kind),

            NodeKind::Do { body, .. } => {
                self.token();
                self.body(body);
                self.token();
            }

            NodeKind::Function { .. } => self.function(kind),
            NodeKind::Class { members, .. } => self.class(kind, tree.list(members)),

            NodeKind::Export {
                attributes,
                declaration,
                ..
            } => {
                if let Some(attributes) = attributes {
                    self.attributes(attributes, false);
                }

                self.token();
                self.space();
                self.node(declaration);
            }

            NodeKind::TypeAlias {
                name,
                generics,
                annotation,
                ..
            } => {
                self.token();
                self.space();
                self.node(name);

                if let Some(generics) = generics {
                    self.node(generics);
                }

                self.space();
                self.token();
                self.space();
                self.node(annotation);
            }

            NodeKind::Declaration { .. } | NodeKind::Extends { .. } | NodeKind::Property { .. } => {
                self.words(index);
            }

            NodeKind::Attribute { name, arguments } => {
                self.node(name);

                if let Some(arguments) = arguments {
                    self.arguments(arguments);
                }
            }

            NodeKind::Attributes { .. } => self.attributes(index, true),

            NodeKind::Arguments {
                opening, values, ..
            } => {
                if opening.is_some() {
                    self.collection(Layout::Hug, tree.list(values));
                } else {
                    self.tight(index);
                }
            }

            NodeKind::Parameters {
                parameters: entries,
                ..
            }
            | NodeKind::AttributeGroup {
                attributes: entries,
                ..
            }
            | NodeKind::Generics {
                parameters: entries,
                ..
            }
            | NodeKind::TypeArguments {
                arguments: entries, ..
            }
            | NodeKind::TypePack { types: entries, .. } => {
                self.collection(Layout::Fit, tree.list(entries));
            }

            NodeKind::Binding {
                name, annotation, ..
            } => {
                self.node(name);
                self.typed(annotation);
            }

            NodeKind::Variadic { annotation, .. } => {
                self.token();
                self.typed(annotation);
            }

            NodeKind::TypeParameter {
                name, annotation, ..
            } => {
                self.node(name);
                self.typed(Some(annotation));
            }

            NodeKind::Returns { annotation, .. } => self.typed(Some(annotation)),

            NodeKind::Generic { default, .. } => self.generic(default),
            NodeKind::Unary { operand, .. } => self.unary(operand),

            NodeKind::Binary { .. } | NodeKind::Assertion { .. } => self.binary(index),

            NodeKind::Group {
                expression: inner, ..
            }
            | NodeKind::TypeGroup {
                annotation: inner, ..
            } => self.delimited(inner),

            NodeKind::TypeOf { expression, .. } => {
                self.token();
                self.delimited(expression);
            }

            NodeKind::Call { .. }
            | NodeKind::MethodCall { .. }
            | NodeKind::Field { .. }
            | NodeKind::Index { .. }
            | NodeKind::Instantiate { .. } => self.access(index),

            NodeKind::Conditional { .. } => self.selection(index),
            NodeKind::Interpolation { segments } => self.interpolation(tree.list(segments)),
            NodeKind::Table { fields, .. } => self.table(tree.list(fields), None),

            NodeKind::TableField {
                opening,
                key,
                value,
                ..
            } => self.field(opening.is_some(), key, value),

            NodeKind::TypeTable {
                fields, element, ..
            } => self.table(tree.list(fields), element),

            NodeKind::TypeField {
                access,
                opening,
                key,
                annotation,
                ..
            } => self.property(access.is_some(), opening.is_some(), key, annotation),

            NodeKind::TypeIndexer {
                access,
                key,
                annotation,
                ..
            } => self.property(access.is_some(), true, key, annotation),

            NodeKind::TypeFunction {
                attributes,
                generics,
                parameters,
                returns,
                ..
            } => self.signature(attributes, generics, parameters, returns),

            NodeKind::TypeUnion { .. } | NodeKind::TypeIntersection { .. } => self.union(index),

            NodeKind::Error
            | NodeKind::Missing
            | NodeKind::Name { .. }
            | NodeKind::Number { .. }
            | NodeKind::String { .. }
            | NodeKind::Boolean { .. }
            | NodeKind::Nil { .. }
            | NodeKind::CallStatement { .. }
            | NodeKind::FunctionName { .. }
            | NodeKind::Branch { .. }
            | NodeKind::Else { .. }
            | NodeKind::Break { .. }
            | NodeKind::Continue { .. }
            | NodeKind::InstantiationArguments { .. }
            | NodeKind::TypeName { .. }
            | NodeKind::GenericPack { .. }
            | NodeKind::VariadicType { .. }
            | NodeKind::TypeOptional { .. } => self.tight(index),
        }
    }

    fn tight(&mut self, index: NodeIndex) {
        for element in self.tree.node(index).elements() {
            match element {
                Element::Token(_) => self.token(),
                Element::Node(node) => self.node(node),
            }
        }
    }

    fn words(&mut self, index: NodeIndex) {
        for (position, element) in self.tree.node(index).elements().enumerate() {
            if position > 0 {
                self.space();
            }

            match element {
                Element::Token(_) => self.token(),
                Element::Node(node) => self.node(node),
            }
        }
    }
}
