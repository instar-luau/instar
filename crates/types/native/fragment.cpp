#include "fragment.hpp"

#include "Luau/AstQuery.h"
#include "Luau/FragmentAutocomplete.h"
#include "Luau/Parser.h"
#include "Luau/Scope.h"

#include <algorithm>
#include <cstddef>
#include <iterator>
#include <memory>
#include <string_view>
#include <unordered_set>
#include <utility>
#include <vector>

namespace Luau {
    FragmentTypeCheckResult typecheckFragment_(
        Frontend &frontend, AstStatBlock *root, const ModulePtr &stale, const ScopePtr &closestScope,
        const Position &cursorPos, std::unique_ptr<Allocator> astAllocator, const FrontendOptions &opts,
        IFragmentAutocompleteReporter *reporter
    );
}

namespace instar {
    namespace {
        class Globals final : public Luau::AstVisitor {
        public:
            using Luau::AstVisitor::visit;

            std::unordered_set<std::string_view> names;

            bool visit(Luau::AstStatAssign *node) override {
                for (const auto *variable : node->vars) {
                    define(variable);
                }

                return true;
            }

            bool visit(Luau::AstStatFunction *node) override {
                define(node->name);

                return true;
            }

        private:
            void define(const Luau::AstExpr *name) {
                if (const auto *global = name->as<Luau::AstExprGlobal>()) {
                    names.insert(global->name.value);
                }
            }
        };

        std::size_t offset(std::string_view text, Luau::Position position) {
            std::size_t start = 0;

            for (unsigned int line = 0; line < position.line; ++line) {
                start = text.find('\n', start) + 1;
            }

            return start + position.column;
        }

        bool has_header(const Luau::AstNode *owner) {
            if (const auto *function = owner->as<Luau::AstExprFunction>()) {
                return function->argLocation.has_value();
            }

            if (const auto *branch = owner->as<Luau::AstStatIf>()) {
                return branch->thenLocation.has_value();
            }

            if (const auto *loop = owner->as<Luau::AstStatWhile>()) {
                return loop->hasDo;
            }

            if (const auto *range = owner->as<Luau::AstStatFor>()) {
                return range->hasDo;
            }

            const auto *each = owner->as<Luau::AstStatForIn>();

            return !each || each->hasDo;
        }

        class Openings final : public Luau::AstVisitor {
        public:
            using Luau::AstVisitor::visit;

            explicit Openings(Luau::Position cursor) : cursor(cursor) {}

            bool visit(Luau::AstNode *node) override {
                if (node->location.containsClosed(cursor)) {
                    nodes.push_back(node);
                }

                const auto *block = node->as<Luau::AstStatBlock>();

                if (block && !block->hasEnd && block->location.begin < cursor && cursor <= block->location.end) {
                    size = nodes.size();
                }

                return has_header(node);
            }

            std::vector<Luau::AstNode *> path() && {
                nodes.resize(size);

                return std::move(nodes);
            }

        private:
            Luau::Position cursor;
            std::size_t size = 0;
            std::vector<Luau::AstNode *> nodes;
        };

        std::vector<Luau::AstNode *> find_ancestry(Luau::AstStatBlock *root, Luau::Position cursor) {
            auto ancestry = Luau::findAncestryAtPositionForAutocomplete(root, cursor);
            Openings openings(cursor);
            root->visit(&openings);
            auto path = std::move(openings).path();

            if (path.empty() || std::find(ancestry.begin(), ancestry.end(), path.back()) != ancestry.end()) {
                return ancestry;
            }

            const auto inner =
                Luau::findAncestryAtPositionForAutocomplete(path.back()->as<Luau::AstStatBlock>(), cursor);

            path.insert(path.end(), std::next(inner.begin()), inner.end());

            if (path.front() != root) {
                path.insert(path.begin(), root);
            }

            return path;
        }

        const Luau::AstStatBlock *find_block(const std::vector<Luau::AstNode *> &ancestry, Luau::Position changed) {
            const auto *found = ancestry.front()->as<Luau::AstStatBlock>();

            for (std::size_t index = 1; index < ancestry.size(); ++index) {
                const auto *block = ancestry[index]->as<Luau::AstStatBlock>();

                if (!block) {
                    continue;
                }

                if (block->location.begin > changed || !has_header(ancestry[index - 1])) {
                    break;
                }

                found = block;
            }

            return found;
        }

        const Luau::AstStatBlock *find_body(Luau::AstNode *owner) {
            if (const auto *closure = owner->as<Luau::AstExprFunction>()) {
                return closure->body;
            }

            if (const auto *function = owner->as<Luau::AstStatFunction>()) {
                return function->func->body;
            }

            if (const auto *local = owner->as<Luau::AstStatLocalFunction>()) {
                return local->func->body;
            }

            if (const auto *loop = owner->as<Luau::AstStatWhile>()) {
                return loop->body;
            }

            if (const auto *range = owner->as<Luau::AstStatFor>()) {
                return range->body;
            }

            if (const auto *each = owner->as<Luau::AstStatForIn>()) {
                return each->body;
            }

            const auto *branch = owner->as<Luau::AstStatIf>();

            return branch ? branch->thenbody : nullptr;
        }

        bool is_closed(Luau::AstNode *node) {
            if (const auto *block = node->as<Luau::AstStatBlock>()) {
                return block->hasEnd;
            }

            if (const auto *branch = node->as<Luau::AstStatIf>(); branch && branch->elsebody) {
                return is_closed(branch->elsebody);
            }

            const auto *body = find_body(node);

            return body && body->hasEnd;
        }

        bool is_complete(Luau::AstNode &node) {
            return node.asExpr() || node.asType() || node.is<Luau::AstAttr>() || node.is<Luau::AstTypePackExplicit>() ||
                   node.is<Luau::AstTypePackVariadic>() || node.is<Luau::AstTypePackGeneric>() ||
                   node.is<Luau::AstStatLocal>() || node.is<Luau::AstStatAssign>() ||
                   node.is<Luau::AstStatCompoundAssign>() || node.is<Luau::AstStatExpr>() ||
                   node.is<Luau::AstStatReturn>() || node.is<Luau::AstStatTypeAlias>();
        }

        bool is_missing_argument(const std::vector<Luau::AstNode *> &ancestry, Luau::Position position) {
            const auto *call = find_call(ancestry, position);

            return call && call->args.size > 0 && position < call->argLocation.end &&
                   std::none_of(
                       call->args.begin(),
                       call->args.end(),
                       [&](const auto *argument) { return argument->location.containsClosed(position); }
                   );
        }

        Luau::Position find_start(const Luau::AstStatBlock &block, const Region &region) {
            const auto first = std::min(region.changed, region.cursor);

            const auto next = std::find_if(block.body.begin(), block.body.end(), [&](const auto *statement) {
                return statement->location.begin > first;
            });

            auto start = block.location.begin;

            for (auto *const *statement = block.body.begin(); statement != next; ++statement) {
                const bool is_finished = (*statement)->location.end < first && is_closed(*statement);

                if (std::next(statement) != next || is_finished) {
                    start = (*statement)->location.end;
                }
            }

            return start;
        }

        struct Visibility {
            Luau::ScopePtr shared;
            Luau::Position end;
            Globals removed;

            bool includes(const Luau::Symbol &symbol) const {
                if (symbol.local) {
                    return symbol.local->location.begin < end;
                }

                return removed.names.count(symbol.c_str()) == 0;
            }

            Luau::ScopePtr copy(const Luau::ScopePtr &scope) const {
                if (scope == shared || !scope->parent) {
                    return scope;
                }

                auto visible = std::make_shared<Luau::Scope>(*scope);
                visible->parent = copy(scope->parent);

                for (auto binding = visible->bindings.begin(); binding != visible->bindings.end();) {
                    binding = includes(binding->first) ? std::next(binding) : visible->bindings.erase(binding);
                }

                return visible;
            }
        };

        std::vector<Luau::AstLocal *> find_locals(const Luau::Scope &scope) {
            std::vector<Luau::AstLocal *> locals;

            for (const auto *outer = &scope; outer; outer = outer->parent.get()) {
                for (const auto &[symbol, binding] : outer->bindings) {
                    if (symbol.local) {
                        locals.push_back(symbol.local);
                    }
                }
            }

            std::sort(locals.begin(), locals.end(), [](const auto *left, const auto *right) {
                return left->location.begin < right->location.begin;
            });

            return locals;
        }

        bool is_block(Luau::AstNode *node) {
            return node->is<Luau::AstStatBlock>();
        }

        std::vector<Luau::AstNode *> join(
            std::vector<Luau::AstNode *> outer, const std::vector<Luau::AstNode *> &inner, const Luau::AstNode *block,
            const Luau::AstNode *last
        ) {
            auto joint = std::find(outer.begin(), outer.end(), block);
            auto first = inner.begin();

            while (*joint != last) {
                const auto outer_next = std::find_if(std::next(joint), outer.end(), is_block);
                const auto inner_next = std::find_if(std::next(first), inner.end(), is_block);

                if (inner_next == inner.end()) {
                    break;
                }

                joint = outer_next;
                first = inner_next;
            }

            (*first)->as<Luau::AstStatBlock>()->hasEnd = (*joint)->as<Luau::AstStatBlock>()->hasEnd;

            outer.erase(joint, outer.end());
            outer.insert(outer.end(), first, inner.end());

            return outer;
        }

        Luau::ScopePtr find_scope(
            const Luau::FragmentTypeCheckResult &checked, const std::vector<Luau::AstNode *> &ancestry,
            Luau::Position cursor
        ) {
            const auto &module = *checked.incrementalModule;

            for (auto node = ancestry.rbegin(); node != ancestry.rend(); ++node) {
                const auto *found = module.astScopes.find(*node);

                if (!found || (!is_block(*node) && (*node)->location.end == cursor && is_closed(*node))) {
                    continue;
                }

                const auto scope = std::find_if(module.scopes.begin(), module.scopes.end(), [&](const auto &entry) {
                    return entry.second.get() == *found;
                });

                if (scope != module.scopes.end()) {
                    return scope->second;
                }
            }

            return checked.freshScope;
        }
    }

    std::optional<Fragment>
    check_fragment(Luau::Frontend &frontend, const Luau::ModulePtr &stale, const Source &source, const Region &region) {
        if (Luau::isWithinComment(source.module, region.cursor) || !frontend.allModuleDependenciesValid(stale->name)) {
            return std::nullopt;
        }

        auto ancestry = Luau::findAncestryAtPositionForAutocomplete(source.module.root, region.cursor);
        const auto *block = find_block(ancestry, region.changed);
        const auto *last = find_block(ancestry, region.cursor);
        const auto start = find_start(*block, region);

        const auto scope = block == source.module.root ? stale->getModuleScope()
                                                       : Luau::findScopeAtPosition(*stale, block->location.begin);

        Visibility visibility{stale->getModuleScope()->parent, std::min(start, region.changed), {}};
        Globals current;
        source.module.root->visit(&current);
        stale->root->visit(&visibility.removed);

        for (const auto name : current.names) {
            visibility.removed.names.erase(name);
        }

        const auto visible = visibility.copy(scope);

        Luau::FragmentParseResumeSettings outside{{}, find_locals(*visible), start};

        for (auto *local : outside.localStack) {
            outside.localMap[local->name] = local;
        }

        Luau::ParseOptions options;
        options.parseFragment = std::move(outside);

        const auto from = offset(region.text, start);
        const auto text = region.text.substr(from, offset(region.text, region.end) - from);
        auto allocator = std::make_unique<Luau::Allocator>();

        const auto parsed =
            Luau::Parser::parse(text.data(), text.size(), *stale->names, *allocator, std::move(options));

        if (!parsed.root) {
            return std::nullopt;
        }

        const auto checked = Luau::typecheckFragment_(
            frontend,
            parsed.root,
            stale,
            visible,
            region.cursor,
            std::move(allocator),
            frontend.options,
            nullptr
        );

        const auto inner = find_ancestry(parsed.root, region.cursor);
        const auto found = find_scope(checked, inner, region.cursor);

        return Fragment{
            checked.incrementalModule,
            checked.freshScope,
            found,
            join(std::move(ancestry), inner, block, last),
        };
    }

    Luau::AstExprCall *find_call(const std::vector<Luau::AstNode *> &ancestry, Luau::Position position) {
        Luau::AstExprCall *found = nullptr;

        for (auto *node : ancestry) {
            auto *call = node->as<Luau::AstExprCall>();

            if (call && call->func->location.end <= position && call->argLocation.containsClosed(position)) {
                found = call;
            }
        }

        return found;
    }

    Luau::Position find_end(const std::vector<Luau::AstNode *> &ancestry, Luau::Position cursor) {
        if (is_missing_argument(ancestry, cursor)) {
            return cursor;
        }

        const auto last =
            std::find_if_not(ancestry.rbegin(), ancestry.rend(), [](auto *node) { return is_complete(*node); });

        const auto outer = last == ancestry.rend() ? last : std::next(last);
        const bool is_open = outer != ancestry.rend() && is_block(*last) && !has_header(*outer);
        const auto owner = is_open ? outer : last;
        const auto *body = owner == ancestry.rend() ? nullptr : find_body(*owner);

        const bool is_function = last != ancestry.rbegin() && (*std::prev(last))->is<Luau::AstExprFunction>();

        if (body && !is_function && body->location.begin >= cursor) {
            return body->location.begin;
        }

        if (last != ancestry.rbegin()) {
            return (*std::prev(last))->location.end;
        }

        const auto *loop = outer == ancestry.rend() ? nullptr : (*outer)->as<Luau::AstStatRepeat>();

        return loop ? loop->location.end : cursor;
    }
}
