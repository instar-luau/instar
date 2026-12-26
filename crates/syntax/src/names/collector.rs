use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
    iter, mem,
};

use vermis::tree::{ListEntry, NodeIndex, NodeKind, NodeList, Tag, TokenIndex, Tree};

use super::{
    Access, Binding, BindingIndex, BindingKind, Global, GlobalIndex, Names, Scope, ScopeIndex,
    Space, Target, Use,
};

type Table<'tree, Value> = HashMap<&'tree [u8], Value, BuildHasherDefault<Fold>>;

#[derive(Default)]
struct Fold(u64);

impl Hasher for Fold {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(*byte)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }

    fn write_usize(&mut self, _length: usize) {}
}

#[derive(Default)]
struct Visible<'tree> {
    names: Table<'tree, BindingIndex>,
    globals: Table<'tree, GlobalIndex>,

    declared: Vec<BindingIndex>,
}

pub(crate) struct Collector<'tree> {
    tree: &'tree Tree<'tree>,
    bindings: Vec<Binding>,
    globals: Vec<Global>,
    scopes: Vec<Scope>,
    uses: Vec<Use>,
    targets: Vec<Option<Target>>,
    values: Visible<'tree>,
    types: Visible<'tree>,
    scope: ScopeIndex,
    is_inspecting: bool,

    pending: Vec<NodeIndex>,
}

impl<'tree> Collector<'tree> {
    pub(crate) fn new(tree: &'tree Tree<'tree>) -> Self {
        Self {
            tree,
            bindings: Vec::new(),
            globals: Vec::new(),
            scopes: vec![Scope {
                parent: None,
                node: tree.root(),
                function: tree.root(),
                is_type_function: false,
            }],
            uses: Vec::new(),
            targets: vec![None; tree.nodes().len()],
            values: Visible::default(),
            types: Visible::default(),
            scope: ScopeIndex::new(0),
            is_inspecting: false,
            pending: Vec::new(),
        }
    }

    pub(crate) fn collect(mut self) -> Names {
        if let NodeKind::Root { block, .. } = self.tree.node(self.tree.root()).kind() {
            self.statements(block);
        }

        Names::group(
            self.bindings,
            self.globals,
            self.scopes,
            &self.uses,
            self.targets,
        )
    }

    fn list(&self, list: NodeList) -> &'tree [ListEntry] {
        self.tree.list(list)
    }

    fn token(&self, token: Option<TokenIndex>) -> &'tree [u8] {
        token.map_or(&[], |token| self.tree.token(token).bytes(self.tree.source))
    }

    fn enter(&mut self, node: NodeIndex) {
        self.scopes.push(Scope {
            parent: Some(self.scope),
            node,
            ..self.scopes[self.scope.get()]
        });

        self.scope = ScopeIndex::new(self.scopes.len() - 1);
    }

    fn leave(&mut self) {
        for visible in [&mut self.values, &mut self.types] {
            while let Some(index) = visible
                .declared
                .pop_if(|index| self.bindings[index.get()].scope == self.scope)
            {
                let binding = &self.bindings[index.get()];

                let name = binding
                    .name
                    .map_or(b"self".as_slice(), |name| self.tree.text(name));

                if let Some(outer) = binding.shadows {
                    visible.names.insert(name, outer);
                } else {
                    visible.names.remove(name);
                }
            }
        }

        if let Some(parent) = self.scopes[self.scope.get()].parent {
            self.scope = parent;
        }
    }

    fn declare(&mut self, mut binding: Binding) {
        let name = match binding.name {
            Some(node) if self.tree.node(node).tag() == Tag::Name => self.tree.text(node),
            Some(_) => return,
            None => b"self",
        };

        let index = BindingIndex::new(self.bindings.len());

        let visible = match binding.kind {
            BindingKind::Variable
            | BindingKind::Function
            | BindingKind::Class
            | BindingKind::Parameter
            | BindingKind::Loop
            | BindingKind::Receiver => &mut self.values,

            BindingKind::Alias
            | BindingKind::TypeFunction
            | BindingKind::Extern
            | BindingKind::Generic
            | BindingKind::Pack => &mut self.types,
        };

        binding.shadows = visible.names.insert(name, index);
        visible.declared.push(index);
        self.bindings.push(binding);

        if let Some(node) = binding.name {
            self.targets[node.get()] = Some(Target::Binding(index));
        }
    }

    fn binding(&self, name: NodeIndex, declaration: NodeIndex, kind: BindingKind) -> Binding {
        Binding {
            name: Some(self.name(name)),
            declaration,
            kind,
            scope: self.scope,
            value: None,
            shadows: None,
            is_constant: false,
            is_exported: false,
        }
    }

    fn name(&self, node: NodeIndex) -> NodeIndex {
        match self.tree.node(node).kind() {
            NodeKind::Binding { name, .. } => name,
            _ => node,
        }
    }

    fn refer(&mut self, node: NodeIndex, space: Space, access: Access) {
        if self.tree.node(node).tag() != Tag::Name {
            return;
        }

        let name = self.tree.text(node);
        let value = self.values.names.get(name).copied();
        let alias = self.types.names.get(name).copied();
        let is_kind = |index: &BindingIndex, kind| self.bindings[index.get()].kind == kind;

        let binding = match space {
            Space::Type => {
                alias.or_else(|| value.filter(|index| is_kind(index, BindingKind::Class)))
            }

            Space::Value
                if access != Access::Write && self.scopes[self.scope.get()].is_type_function =>
            {
                value.or_else(|| alias.filter(|index| is_kind(index, BindingKind::TypeFunction)))
            }

            Space::Value => value,
        };

        let target = binding.map_or_else(
            || {
                let visible = match space {
                    Space::Value => &mut self.values,
                    Space::Type => &mut self.types,
                };

                Target::Global(*visible.globals.entry(name).or_insert_with(|| {
                    self.globals.push(Global { name: node, space });

                    GlobalIndex::new(self.globals.len() - 1)
                }))
            },
            Target::Binding,
        );

        self.record(node, target, access);
    }

    fn record(&mut self, node: NodeIndex, target: Target, access: Access) {
        self.targets[node.get()] = Some(target);

        self.uses.push(Use {
            node,
            target,
            access,
            scope: self.scope,
        });
    }

    fn block(&mut self, block: NodeIndex) {
        self.enter(block);
        self.statements(block);
        self.leave();
    }

    fn statements(&mut self, block: NodeIndex) {
        let NodeKind::Block { statements } = self.tree.node(block).kind() else {
            return;
        };

        let statements = self.list(statements);

        for entry in statements {
            self.hoist(entry.node, false);
        }

        for entry in statements {
            self.statement(entry.node, false);
        }
    }

    fn hoist(&mut self, statement: NodeIndex, is_exported: bool) {
        let (name, kind) = match self.tree.node(statement).kind() {
            NodeKind::Export { declaration, .. } => return self.hoist(declaration, true),
            NodeKind::TypeAlias { name, .. } => (name, BindingKind::Alias),

            NodeKind::Function {
                name: Some(name),
                prefix,
                ..
            } if self.token(prefix) == b"type" => (name, BindingKind::TypeFunction),

            NodeKind::Declaration { declaration, .. } => {
                let NodeKind::Class { name, .. } = self.tree.node(declaration).kind() else {
                    return;
                };

                (name, BindingKind::Extern)
            }

            _ => return,
        };

        self.declare(Binding {
            is_exported,
            ..self.binding(name, statement, kind)
        });
    }

    fn statement(&mut self, node: NodeIndex, is_exported: bool) {
        match self.tree.node(node).kind() {
            NodeKind::Export { declaration, .. } => self.statement(declaration, true),

            NodeKind::Local {
                bindings, values, ..
            } => self.variables(node, bindings, values, false, is_exported),

            NodeKind::Constant {
                bindings, values, ..
            } => self.variables(node, bindings, values, true, is_exported),

            NodeKind::Assignment {
                targets, values, ..
            } => {
                for entry in self.list(targets) {
                    self.assign(entry.node, Access::Write);
                }

                self.expressions(values);
            }

            NodeKind::CompoundAssignment { target, value, .. } => {
                self.assign(target, Access::Update);
                self.expression(value);
            }

            NodeKind::Function { name, prefix, .. } => {
                self.function_statement(node, name, prefix, is_exported);
            }

            NodeKind::Class { .. } => self.class(node, is_exported),

            NodeKind::If {
                branches,
                otherwise,
                ..
            } => {
                for entry in self.list(branches) {
                    if let NodeKind::Branch {
                        condition, body, ..
                    } = self.tree.node(entry.node).kind()
                    {
                        self.conditional(entry.node, condition, body);
                    }
                }

                if let Some(otherwise) = otherwise
                    && let NodeKind::Else { body, .. } = self.tree.node(otherwise).kind()
                {
                    self.block(body);
                }
            }

            NodeKind::While {
                condition, body, ..
            } => self.conditional(node, condition, body),

            NodeKind::Repeat {
                body, condition, ..
            } => {
                self.enter(body);
                self.statements(body);
                self.expression(condition);
                self.leave();
            }

            NodeKind::NumericFor {
                binding,
                start,
                end,
                step,
                body,
                ..
            } => {
                self.expression(binding);
                self.expression(start);
                self.expression(end);

                if let Some(step) = step {
                    self.expression(step);
                }

                self.enter(node);
                self.declare(self.binding(binding, node, BindingKind::Loop));
                self.block(body);
                self.leave();
            }

            NodeKind::GenericFor {
                bindings,
                values,
                body,
                ..
            } => {
                self.expressions(bindings);
                self.expressions(values);
                self.enter(node);

                for entry in self.list(bindings) {
                    self.declare(self.binding(entry.node, node, BindingKind::Loop));
                }

                self.block(body);
                self.leave();
            }

            NodeKind::Do { body, .. } => self.block(body),
            NodeKind::Return { values, .. } => self.expressions(values),

            NodeKind::TypeAlias {
                generics,
                annotation,
                ..
            } => {
                self.enter(node);
                self.generics(generics);
                self.expression(annotation);
                self.leave();
            }

            NodeKind::Declaration { declaration, .. } => self.ambient(declaration),
            _ => self.expression(node),
        }
    }

    fn is_declaration(&self, condition: NodeIndex) -> bool {
        matches!(self.tree.node(condition).tag(), Tag::Local | Tag::Constant)
    }

    fn conditional(&mut self, node: NodeIndex, condition: NodeIndex, body: NodeIndex) {
        self.enter(node);

        if self.is_declaration(condition) {
            self.statement(condition, false);
        } else {
            self.expression(condition);
        }

        self.block(body);
        self.leave();
    }

    fn variables(
        &mut self,
        node: NodeIndex,
        bindings: NodeList,
        values: NodeList,
        is_constant: bool,
        is_exported: bool,
    ) {
        self.expressions(bindings);
        self.expressions(values);

        for (position, entry) in self.list(bindings).iter().enumerate() {
            self.declare(Binding {
                value: self.list(values).get(position).map(|value| value.node),
                is_constant,
                is_exported,
                ..self.binding(entry.node, node, BindingKind::Variable)
            });
        }
    }

    fn assign(&mut self, target: NodeIndex, access: Access) {
        if self.tree.node(target).tag() == Tag::Name {
            self.refer(target, Space::Value, access);
        } else {
            self.expression(target);
        }
    }

    fn function_statement(
        &mut self,
        node: NodeIndex,
        name: Option<NodeIndex>,
        prefix: Option<TokenIndex>,
        is_exported: bool,
    ) {
        let Some(name) = name else {
            return self.function(node, None, false);
        };

        if let NodeKind::FunctionName { path, method, .. } = self.tree.node(name).kind() {
            let path = self.list(path);

            let access = if path.len() == 1 && method.is_none() {
                Access::Write
            } else {
                Access::Read
            };

            self.refer(path[0].node, Space::Value, access);

            return self.function(node, None, method.is_some());
        }

        match self.token(prefix) {
            b"declare" => {
                self.refer(name, Space::Value, Access::Write);
                self.function(node, None, false);
            }

            b"type" => {
                self.enter(node);
                self.scopes[self.scope.get()].is_type_function = true;
                self.function(node, None, false);
                self.leave();
            }

            prefix => {
                let binding = Binding {
                    is_constant: is_exported || prefix == b"const",
                    is_exported,
                    ..self.binding(name, node, BindingKind::Function)
                };

                self.function(node, Some(binding), false);
            }
        }
    }

    fn function(&mut self, node: NodeIndex, own: Option<Binding>, is_method: bool) {
        let NodeKind::Function {
            generics,
            parameters,
            returns,
            body,
            ..
        } = self.tree.node(node).kind()
        else {
            return;
        };

        self.enter(node);
        self.scopes[self.scope.get()].function = node;
        self.generics(generics);
        self.expression(parameters);

        if let Some(returns) = returns {
            self.expression(returns);
        }

        if let Some(own) = own {
            self.declare(own);
        }

        if let Some(body) = body {
            if is_method {
                self.declare(Binding {
                    name: None,
                    ..self.binding(node, node, BindingKind::Receiver)
                });
            }

            if let NodeKind::Parameters { parameters, .. } = self.tree.node(parameters).kind() {
                for entry in self.list(parameters) {
                    if self.tree.node(entry.node).tag() == Tag::Binding {
                        self.declare(self.binding(entry.node, node, BindingKind::Parameter));
                    }
                }
            }

            let is_inspecting = mem::replace(&mut self.is_inspecting, false);
            self.block(body);
            self.is_inspecting = is_inspecting;
        }

        self.leave();
    }

    fn generics(&mut self, generics: Option<NodeIndex>) {
        let Some(generics) = generics else {
            return;
        };

        let NodeKind::Generics { parameters, .. } = self.tree.node(generics).kind() else {
            return;
        };

        for entry in self.list(parameters) {
            let NodeKind::Generic {
                name,
                ellipsis,
                default,
                ..
            } = self.tree.node(entry.node).kind()
            else {
                continue;
            };

            if let Some(default) = default {
                self.expression(default);
            }

            let kind = if ellipsis.is_some() {
                BindingKind::Pack
            } else {
                BindingKind::Generic
            };

            self.declare(self.binding(name, entry.node, kind));
        }
    }

    fn class(&mut self, node: NodeIndex, is_exported: bool) {
        let NodeKind::Class {
            prefix,
            name,
            extends,
            members,
            ..
        } = self.tree.node(node).kind()
        else {
            return;
        };

        if let Some(extends) = extends {
            self.expression(extends);
        }

        if prefix.is_some() || is_exported {
            self.declare(Binding {
                is_constant: is_exported || self.token(prefix) == b"const",
                is_exported,
                ..self.binding(name, node, BindingKind::Class)
            });
        } else {
            self.refer(name, Space::Value, Access::Write);
        }

        self.members(members);
    }

    fn members(&mut self, members: NodeList) {
        for entry in self.list(members) {
            self.expression(entry.node);
        }
    }

    fn ambient(&mut self, declaration: NodeIndex) {
        match self.tree.node(declaration).kind() {
            NodeKind::Binding { name, .. } => {
                self.refer(name, Space::Value, Access::Write);
                self.expression(declaration);
            }

            NodeKind::Class {
                extends, members, ..
            } => {
                if let Some(extends) = extends
                    && let NodeKind::Extends { superclass, .. } = self.tree.node(extends).kind()
                {
                    self.refer(superclass, Space::Type, Access::Inspect);
                }

                self.members(members);
            }

            _ => {}
        }
    }

    fn expressions(&mut self, list: NodeList) {
        for entry in self.list(list) {
            self.expression(entry.node);
        }
    }

    fn expression(&mut self, node: NodeIndex) {
        let base = self.pending.len();
        self.pending.push(node);

        while self.pending.len() > base {
            if let Some(node) = self.pending.pop() {
                self.visit(node);
            }
        }
    }

    fn visit(&mut self, node: NodeIndex) {
        let syntax = self.tree.node(node);

        match syntax.kind() {
            NodeKind::Name { .. } => {
                let access = if self.is_inspecting {
                    Access::Inspect
                } else {
                    Access::Read
                };

                self.refer(node, Space::Value, access);
            }

            NodeKind::Field { receiver, .. } => self.pending.push(receiver),

            NodeKind::MethodCall {
                receiver,
                instantiation,
                arguments,
                ..
            } => {
                self.pending.push(arguments);
                self.pending.extend(instantiation);
                self.pending.push(receiver);
            }

            NodeKind::TableField {
                opening,
                key,
                value,
                ..
            } => {
                self.pending.push(value);
                self.pending.extend(key.filter(|_| opening.is_some()));
            }

            NodeKind::Conditional {
                condition,
                truthy,
                falsy,
                ..
            } if self.is_declaration(condition) => {
                self.enter(node);
                self.statement(condition, false);
                self.expression(truthy);
                self.leave();
                self.pending.push(falsy);
            }

            NodeKind::Function { .. } => self.function(node, None, false),

            NodeKind::Binding { annotation, .. } | NodeKind::Variadic { annotation, .. } => {
                self.pending.extend(annotation);
            }

            NodeKind::TypeField { annotation, .. } | NodeKind::TypeParameter { annotation, .. } => {
                self.pending.push(annotation);
            }

            NodeKind::TypeName {
                namespace,
                name,
                arguments,
                ..
            } => {
                self.type_name(namespace, name);
                self.pending.extend(arguments);
            }

            NodeKind::GenericPack { name, .. } => self.refer(name, Space::Type, Access::Inspect),

            NodeKind::TypeFunction {
                generics,
                parameters,
                returns,
                ..
            } => {
                self.enter(node);
                self.generics(generics);
                self.expression(parameters);
                self.expression(returns);
                self.leave();
            }

            NodeKind::TypeOf { expression, .. } => {
                let is_inspecting = mem::replace(&mut self.is_inspecting, true);
                self.expression(expression);
                self.is_inspecting = is_inspecting;
            }

            NodeKind::Attributes { .. } => {}

            _ => {
                let start = self.pending.len();
                self.pending.extend(syntax.children());
                self.pending[start..].reverse();
            }
        }
    }

    fn type_name(&mut self, namespace: Option<NodeIndex>, name: NodeIndex) {
        let Some(namespace) = namespace else {
            return self.refer(name, Space::Type, Access::Inspect);
        };

        let visible = self.values.names.get(self.tree.text(namespace)).copied();

        let import = iter::successors(visible, |index| self.bindings[index.get()].shadows)
            .find(|index| self.is_import(*index));

        match import {
            Some(index) => self.record(namespace, Target::Binding(index), Access::Inspect),
            None => self.refer(namespace, Space::Type, Access::Inspect),
        }
    }

    fn is_import(&self, index: BindingIndex) -> bool {
        let Some(value) = self.bindings[index.get()].value else {
            return false;
        };

        let NodeKind::Call { callee, arguments } = self.tree.node(value).kind() else {
            return false;
        };

        self.tree.text(callee) == b"require"
            && matches!(self.targets[callee.get()], Some(Target::Global(_)))
            && matches!(self.tree.node(arguments).kind(), NodeKind::Arguments { values, .. }
                if values.len() == 1)
    }
}
