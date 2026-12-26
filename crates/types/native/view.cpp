#include "view.hpp"

#include "Luau/AstQuery.h"
#include "Luau/Lexer.h"
#include "Luau/Scope.h"
#include "Luau/TypePack.h"
#include "Luau/TypeUtils.h"
#include "instar-types/src/bridge.rs.h"
#include "outline.hpp"
#include "vendor/luau/Analysis/src/AutocompleteCore.h"
#include "writer.hpp"

#include <algorithm>
#include <new>
#include <string_view>
#include <utility>
#include <vector>

namespace instar {
    namespace {
        Point point(Luau::Position position) {
            return {position.line, position.column};
        }

        Luau::Position position(const Place &place) {
            return {place.line, place.column};
        }

        Declaration declaration(const Origin &origin) {
            return {origin.module, point(origin.location.begin), point(origin.location.end)};
        }

        std::string documentation(Luau::TypeId type) {
            return type ? Luau::follow(type)->documentationSymbol.value_or("") : "";
        }

        bool has_names(Luau::TypeId type) {
            const auto candidates = functions(type);

            return std::any_of(candidates.begin(), candidates.end(), [](Luau::TypeId candidate) {
                const auto &names = Luau::get<Luau::FunctionType>(candidate)->argNames;

                return std::any_of(names.begin(), names.end(), [](const auto &name) { return name.has_value(); });
            });
        }

        std::string owner(Luau::TypeId type) {
            type = Luau::follow(type);

            if (const auto *external = Luau::get<Luau::ExternType>(type)) {
                return external->name;
            }

            const auto *table = Luau::get<Luau::TableType>(type);

            return table ? table->name.value_or("") : "";
        }

        std::string
        documentation(const Luau::ScopePtr &scope, const std::string &name, const Luau::AstExpr *expression) {
            const auto *global = expression ? expression->as<Luau::AstExprGlobal>() : nullptr;

            const auto found =
                scope && global ? scope->lookupEx(Luau::Symbol(Luau::AstName(name.c_str()))) : std::nullopt;

            return found ? found->first->documentationSymbol.value_or("") : "";
        }

        Luau::TypeId callee(const Scene &scene, const Luau::AstExprCall &call) {
            const auto *type = scene.module->astOriginalCallTypes.find(&call);

            return type ? *type : scene.type(call.func);
        }

        void restore_imports(Luau::Scope &scope) {
            for (auto &[name, types] : scope.importedTypeBindings) {
                for (auto outer = scope.parent; outer; outer = outer->parent) {
                    const auto known = outer->importedTypeBindings.find(name);

                    if (known != outer->importedTypeBindings.end()) {
                        types.insert(known->second.begin(), known->second.end());

                        break;
                    }
                }
            }
        }

        SuggestionKind kind(const Luau::AutocompleteEntry &entry) {
            switch (entry.kind) {
            case Luau::AutocompleteEntryKind::Property:
                return SuggestionKind::Property;

            case Luau::AutocompleteEntryKind::Binding:
                return SuggestionKind::Binding;

            case Luau::AutocompleteEntryKind::Keyword:
                return SuggestionKind::Keyword;

            case Luau::AutocompleteEntryKind::Type:
                return SuggestionKind::Type;

            case Luau::AutocompleteEntryKind::Module:
                return SuggestionKind::Module;

            case Luau::AutocompleteEntryKind::GeneratedFunction:
                return SuggestionKind::Generated;

            case Luau::AutocompleteEntryKind::HotComment:
                return SuggestionKind::Directive;

            case Luau::AutocompleteEntryKind::String:

            case Luau::AutocompleteEntryKind::RequirePath:
                break;
            }

            return SuggestionKind::Text;
        }

        bool is_item(const std::vector<Luau::AstNode *> &ancestry) {
            if (ancestry.back()->is<Luau::AstExprTable>()) {
                return true;
            }

            const auto *table = ancestry.size() < 2 ? nullptr : ancestry[ancestry.size() - 2]->as<Luau::AstExprTable>();

            return table && std::any_of(table->items.begin(), table->items.end(), [&](const auto &item) {
                return !item.key && item.value == ancestry.back();
            });
        }

        Context context(const Luau::AutocompleteResult &found) {
            switch (found.context) {
            case Luau::AutocompleteContext::Expression:
                return Context::Expression;

            case Luau::AutocompleteContext::Statement:
                return Context::Statement;

            case Luau::AutocompleteContext::Property:
                return is_item(found.ancestry) ? Context::Expression : Context::Property;

            case Luau::AutocompleteContext::Type:
                return Context::Type;

            case Luau::AutocompleteContext::Keyword:
                return Context::Keyword;

            case Luau::AutocompleteContext::String:
                return Context::Text;

            case Luau::AutocompleteContext::HotComment:
                return Context::Directive;

            case Luau::AutocompleteContext::Unknown:
                break;
            }

            return Context::Unknown;
        }

        Parentheses parentheses(const Luau::AutocompleteEntry &entry) {
            if (entry.insertText) {
                return Parentheses::None;
            }

            switch (entry.parens) {
            case Luau::ParenthesesRecommendation::CursorAfter:
                return Parentheses::After;

            case Luau::ParenthesesRecommendation::CursorInside:
                return Parentheses::Inside;

            case Luau::ParenthesesRecommendation::None:
                break;
            }

            return Parentheses::None;
        }

        rust::Vec<rust::String> parameters(Luau::TypeId type, bool has_receiver) {
            const auto *function = Luau::get<Luau::FunctionType>(Luau::follow(type));
            rust::Vec<rust::String> names;

            if (!function) {
                return names;
            }

            auto types = Luau::flatten(function->argTypes).first;

            while (!types.empty() && Luau::isOptional(types.back())) {
                types.pop_back();
            }

            for (std::size_t index = has_receiver ? 1 : 0; index < types.size(); ++index) {
                const auto name = index < function->argNames.size() ? function->argNames[index] : std::nullopt;

                if (!name) {
                    return {};
                }

                names.push_back(rust::String::lossy(name->name));
            }

            return names;
        }

        const Luau::AstLocal *find_local(const Luau::ScopePtr &scope, const std::string &name) {
            const auto found = scope ? scope->linearSearchForBindingPair(name, true) : std::nullopt;

            return found ? found->first.local : nullptr;
        }

        Luau::AutocompleteEntryMap texts(const std::vector<std::string> &names) {
            Luau::AutocompleteEntryMap entries;

            for (const auto &name : names) {
                entries[name].kind = Luau::AutocompleteEntryKind::String;
            }

            return entries;
        }

        bool is_value(Luau::TypeId type) {
            type = Luau::follow(type);
            const auto *table = Luau::get<Luau::TableType>(type);

            const bool is_event =
                table && (table->name == "RBXScriptSignal" || table->syntheticName == "RBXScriptSignal");

            return !is_event && !Luau::get<Luau::FunctionType>(type) && !Luau::get<Luau::IntersectionType>(type);
        }

        std::vector<std::string> properties(const Luau::ExternType &type) {
            const auto children = Tree::names(type, Relation::Child);
            std::vector<std::string> names;

            for (const auto *current = &type; current;
                current = current->parent ? Luau::get<Luau::ExternType>(Luau::follow(*current->parent)) : nullptr) {
                for (const auto &[name, property] : current->props) {
                    if (property.readTy && is_value(*property.readTy) &&
                        std::find(children.begin(), children.end(), name) == children.end()) {
                        names.push_back(name);
                    }
                }
            }

            return names;
        }

        void share_builtins(Luau::Frontend &frontend, Luau::NotNull<Luau::BuiltinTypes> builtins) {
            new (const_cast<void *>(static_cast<const void *>(&frontend.builtinTypes)))
                Luau::NotNull<Luau::BuiltinTypes>(builtins);

            frontend.globals.builtinTypes = builtins;
        }

        class Hints final : public Luau::AstVisitor {
        public:
            using Luau::AstVisitor::visit;

            Hints(const Scene &scene, rust::Vec<Hint> &hints) : scene(scene), hints(hints) {}

            bool visit(Luau::AstStatLocal *node) override {
                for (std::size_t index = 0; index < node->vars.size; ++index) {
                    local(node->vars.data[index]);
                }

                return true;
            }

            bool visit(Luau::AstStatFor *node) override {
                local(node->var);

                return true;
            }

            bool visit(Luau::AstStatForIn *node) override {
                for (auto *variable : node->vars) {
                    local(variable);
                }

                return true;
            }

            bool visit(Luau::AstExprFunction *node) override {
                for (auto *argument : node->args) {
                    local(argument);
                }

                const auto type = scene.type(node);
                const auto *function = type ? Luau::get<Luau::FunctionType>(Luau::follow(type)) : nullptr;

                if (!node->returnAnnotation && node->argLocation && function) {
                    const auto end = node->argLocation->end;

                    hints.push_back(
                        {HintKind::Return, point(end), "", Writer(scene.scope(end)).returns(function->retTypes)}
                    );
                }

                return true;
            }

            bool visit(Luau::AstExprCall *node) override {
                const auto *chosen = scene.module->astOverloadResolvedTypes.find(node);
                const auto candidates = functions(chosen ? *chosen : callee(scene, *node));

                if (candidates.size() == 1) {
                    const auto &names = Luau::get<Luau::FunctionType>(candidates.front())->argNames;
                    const std::size_t skipped = node->self ? 1 : 0;

                    for (std::size_t index = 0; index < node->args.size && index + skipped < names.size(); ++index) {
                        if (const auto &name = names[index + skipped]) {
                            const auto start = node->args.data[index]->location.begin;
                            hints.push_back({HintKind::Parameter, point(start), rust::String::lossy(name->name), ""});
                        }
                    }
                }

                return true;
            }

        private:
            void local(Luau::AstLocal *variable) {
                const auto type = variable->annotation ? nullptr : scene.type(variable);

                if (type) {
                    const auto end = variable->location.end;
                    hints.push_back({HintKind::Type, point(end), "", Writer(scene.scope(end)).type(type)});
                }
            }

            const Scene &scene;
            rust::Vec<Hint> &hints;
        };
    }

    View::View(std::shared_ptr<World> shared, Reflections reflections, std::vector<std::shared_ptr<Tree>> trees)
        : world(std::move(shared)), reflections(std::move(reflections)), trees(std::move(trees)),
          frontend(Luau::SolverMode::New, this, this) {
        share_builtins(frontend, world->frontend.builtinTypes);

        frontend.globals.globalScope = world->frontend.globals.globalScope;
        frontend.globals.globalTypeFunctionScope = world->frontend.globals.globalTypeFunctionScope;
        frontend.options.retainFullTypeGraphs = true;
        frontend.options.moduleTimeLimitSec = 1.0;

        for (const auto &[name, source] : world->frontend.sourceModules) {
            const auto module =
                world->frontend.isDirty(name) ? nullptr : world->frontend.moduleResolver.getModule(name);

            if (module) {
                auto node = std::make_shared<Luau::SourceNode>();
                node->name = name;
                node->invalidModuleDependency = false;
                frontend.sourceNodes.emplace(name, std::move(node));
                frontend.sourceModules.emplace(name, source);
                frontend.moduleResolver.setModule(name, module);
                aliases.add(*module);
            }
        }
    }

    void View::describe_type(Description &result, Luau::TypeId type, const Luau::ScopePtr &scope) const {
        Writer writer(scope);
        const auto candidates = functions(type);
        const auto followed = Luau::follow(type);

        const bool is_function = !candidates.empty() && (Luau::get<Luau::FunctionType>(followed) ||
                                                            Luau::get<Luau::IntersectionType>(followed));

        result.is_found = true;
        result.is_namespace = Luau::get<Luau::TableType>(followed) || Luau::hasTag(followed, "instar.namespace");

        if (is_function) {
            const auto &function = *Luau::get<Luau::FunctionType>(candidates.front());
            result.is_function = true;
            result.is_method = function.hasSelf;
            result.text = writer.function(function);
            result.signature = signature(candidates.front());
        } else {
            result.text = writer.type(type);
        }

        if (result.documentation.empty()) {
            result.documentation = documentation(type);
        }

        if (result.declaration.module.empty()) {
            if (const auto origin = find_origin(is_function ? candidates.front() : type, aliases)) {
                result.declaration = declaration(*origin);
            }
        }
    }

    void View::describe_member(Description &result, const std::optional<Member> &member) const {
        if (!member) {
            return;
        }

        result.owner = owner(member->owner);
        result.documentation = member->property->documentationSymbol.value_or("");

        if (const auto origin = find_origin(*member, aliases)) {
            result.declaration = declaration(*origin);
        }
    }

    Description View::describe(const Place &place, const std::shared_ptr<Source> &source) const {
        const std::lock_guard<std::mutex> lock(world->mutex);
        Description result{};
        const auto scene = this->scene(place, source, true);
        const auto subject = scene ? find_subject(*scene, position(place)) : std::nullopt;

        if (!subject) {
            return result;
        }

        const auto scope = scene->scope(position(place));
        result.start = point(subject->location.begin);
        result.end = point(subject->location.end);

        if (subject->pack) {
            result.is_found = true;
            result.text = Writer(scope).pack(subject->pack);

            return result;
        }

        auto type = subject->type;

        if (subject->receiver) {
            describe_member(result, find_member(subject->receiver, subject->name));
        } else {
            result.documentation = documentation(scope, subject->name, subject->expression);
        }

        if (subject->is_alias) {
            Writer writer(scope);

            for (const auto argument : subject->types) {
                result.arguments.push_back(argument ? writer.type(argument) : rust::String("any"));
            }

            for (const auto argument : subject->packs) {
                result.arguments.push_back(argument ? writer.pack(argument) : rust::String("...any"));
            }

            describe_type(result, type, scope);
            result.is_function = false;
            result.text = writer.definition(type);

            return result;
        }

        for (const auto *node : scene->ancestry) {
            const auto *call = node->as<Luau::AstExprCall>();

            const auto *chosen = call && call->func == subject->expression
                                     ? scene->module->astOverloadResolvedTypes.find(call)
                                     : nullptr;

            if (chosen && !functions(*chosen).empty()) {
                if (result.documentation.empty()) {
                    result.documentation = documentation(type);
                }

                type = has_names(*chosen) || !has_names(type) ? *chosen : type;
            }
        }

        describe_type(result, type, scope);

        return result;
    }

    Suggestions View::suggest(const Place &place, const std::shared_ptr<Source> &source) const {
        const std::lock_guard<std::mutex> lock(world->mutex);
        const auto completed = complete(place, source);
        const auto &found = completed.acResults;
        Suggestions result{context(found), {}};
        result.entries.reserve(found.entryMap.size());

        for (const auto &[label, entry] : found.entryMap) {
            if (entry.wrongIndexType) {
                continue;
            }

            const auto candidates = entry.type ? functions(*entry.type) : std::vector<Luau::TypeId>();

            const bool is_method = !candidates.empty() && entry.indexedWithSelf;

            result.entries.push_back(
                {rust::String::lossy(label),
                    kind(entry),
                    rust::String::lossy(entry.insertText.value_or("")),
                    parentheses(entry),
                    candidates.size() == 1 ? parameters(candidates.front(), is_method || entry.replaceDotWithColon)
                                           : rust::Vec<rust::String>(),
                    entry.typeCorrect == Luau::TypeCorrectKind::Correct                 ? Fit::Value
                    : entry.typeCorrect == Luau::TypeCorrectKind::CorrectFunctionResult ? Fit::Result
                                                                                        : Fit::None,
                    !candidates.empty(),
                    is_method,
                    entry.deprecated,
                    entry.replaceDotWithColon}
            );
        }

        return result;
    }

    Description View::detail(const Place &place, const std::shared_ptr<Source> &source, rust::Str label) const {
        const std::lock_guard<std::mutex> lock(world->mutex);
        Description result{};
        const auto name = std::string(label);
        const auto scene = this->scene(place, source, false);
        const auto completed = complete(place, source);
        const auto &found = completed.acResults;
        const auto entry = found.entryMap.find(name);

        if (!scene || entry == found.entryMap.end()) {
            return result;
        }

        const auto scope = scene->scope(position(place));

        for (const auto *node : scene->ancestry) {
            const auto *index = node->as<Luau::AstExprIndexName>();

            if (index && index->location.containsClosed(position(place))) {
                describe_member(result, find_member(scene->type(index->expr), name));
            }
        }

        if (entry->second.documentationSymbol) {
            result.documentation = *entry->second.documentationSymbol;
        }

        if (entry->second.kind == Luau::AutocompleteEntryKind::Binding) {
            if (const auto *local = find_local(scope, name)) {
                result.declaration = declaration({std::string(place.module), local->location});
            }
        }

        if (entry->second.type) {
            describe_type(result, *entry->second.type, scope);
        }

        return result;
    }

    rust::Vec<Signature> View::signatures(const Place &place, const std::shared_ptr<Source> &source) const {
        const std::lock_guard<std::mutex> lock(world->mutex);
        rust::Vec<Signature> result;
        const auto scene = this->scene(place, source, false);

        if (!scene) {
            return result;
        }

        const auto *call = find_call(scene->ancestry, position(place));

        if (!call) {
            return result;
        }

        const auto type = callee(*scene, *call);
        const auto *chosen = scene->module->astOverloadResolvedTypes.find(call);
        const auto scope = scene->scope(position(place));
        const auto *index = call->func->as<Luau::AstExprIndexName>();
        const auto *global = call->func->as<Luau::AstExprGlobal>();
        Description described{};

        if (index) {
            describe_member(described, find_member(scene->type(index->expr), index->index.value));
        } else if (global) {
            described.documentation = documentation(scope, global->name.value, global);
        }

        if (described.documentation.empty()) {
            described.documentation = documentation(type);
        }

        for (const auto candidate : functions(type)) {
            const auto &function = *Luau::get<Luau::FunctionType>(candidate);
            const auto origin = find_origin(candidate, aliases);
            Writer writer(scope);
            Signature signature{};
            signature.start = point(call->func->location.begin);
            signature.documentation = described.documentation;
            signature.key = instar::signature(candidate);
            signature.is_chosen = chosen && Luau::follow(*chosen) == candidate;
            const auto [results, rest] = Luau::flatten(function.retTypes);
            signature.is_single = results.size() == 1 && !rest;
            signature.returns = writer.returns(function.retTypes);

            if (origin) {
                signature.declaration = declaration(*origin);
            } else {
                signature.declaration = described.declaration;
            }

            for (const auto generic : function.generics) {
                signature.generics.push_back(writer.type(generic));
            }

            for (const auto generic : function.genericPacks) {
                signature.generics.push_back(writer.pack(generic));
            }

            const auto [parameters, tail] = Luau::flatten(function.argTypes);

            for (std::size_t position = call->self ? 1 : 0; position < parameters.size(); ++position) {
                const auto &name = position < function.argNames.size() ? function.argNames[position] : std::nullopt;

                signature.parameters.push_back(
                    {name ? rust::String::lossy(name->name) : rust::String(), writer.type(parameters[position])}
                );
            }

            const auto *variadic = tail ? Luau::get<Luau::VariadicTypePack>(Luau::follow(*tail)) : nullptr;

            if (tail && (!variadic || !variadic->hidden)) {
                signature.parameters.push_back({"...", variadic ? writer.type(variadic->ty) : writer.pack(*tail)});
            }

            result.push_back(std::move(signature));
        }

        return result;
    }

    rust::Vec<Declaration>
    View::origins(rust::Str name, rust::Slice<const Point> points, Aspect aspect, rust::Str member) const {
        const std::lock_guard<std::mutex> lock(world->mutex);
        rust::Vec<Declaration> result;
        const auto module = frontend.moduleResolver.getModule(std::string(name));

        if (!module || !module->root) {
            return result;
        }

        const Scene scene{module, module->root, {}};

        const auto origin = [&](const Subject &subject) -> std::optional<Origin> {
            if (aspect == Aspect::Member) {
                const auto found = find_member(subject.receiver, member.empty() ? subject.name : std::string(member));

                return found ? find_origin(*found, aliases) : std::nullopt;
            }

            const auto candidates = functions(subject.type);

            return find_origin(candidates.empty() ? subject.type : candidates.front(), aliases);
        };

        for (const auto &point : points) {
            const auto subject = find_subject(scene, {point.line, point.column});
            const auto found = subject ? origin(*subject) : std::nullopt;
            result.push_back(found ? declaration(*found) : Declaration{});
        }

        return result;
    }

    rust::Vec<Field> View::fields(rust::Str name) const {
        const std::lock_guard<std::mutex> lock(world->mutex);
        const auto module = frontend.moduleResolver.getModule(std::string(name));
        const auto returned = module && module->returnType ? Luau::first(module->returnType) : std::nullopt;
        rust::Vec<Field> result;

        if (returned) {
            for (const auto &[member, property] : members(*returned)) {
                const bool is_function = property.readTy && !functions(*property.readTy).empty();
                result.push_back({rust::String::lossy(member), is_function});
            }
        }

        return result;
    }

    rust::Vec<Hint> View::hints(rust::Str name) const {
        const std::lock_guard<std::mutex> lock(world->mutex);
        rust::Vec<Hint> result;

        if (const auto module = frontend.moduleResolver.getModule(std::string(name)); module && module->root) {
            const Scene scene{module, module->root, {}};
            Hints visitor(scene, result);
            scene.root->visit(&visitor);
        }

        return result;
    }

    std::optional<Scene> View::scene(const Place &place, const std::shared_ptr<Source> &source, bool is_whole) const {
        const std::string name(place.module);
        const auto module = frontend.moduleResolver.getModule(name);

        if (!module || !module->root) {
            return std::nullopt;
        }

        const auto cursor = position(place);

        if (!source) {
            return Scene{module, module->root, Luau::findAstAncestryOfPosition(module->root, cursor)};
        }

        const auto ancestry = Luau::findAncestryAtPositionForAutocomplete(source->module.root, cursor);

        const auto statement = std::find_if(ancestry.rbegin(), ancestry.rend(), [](Luau::AstNode *node) {
            return node->asStat() && !node->is<Luau::AstStatBlock>();
        });

        const auto end = is_whole && statement != ancestry.rend() ? (*statement)->location.end : cursor;

        const auto fragment = check(place, module, *source, end);

        if (!fragment) {
            return std::nullopt;
        }

        const auto &checked = fragment->ancestry;

        const auto [first, unchecked] = std::mismatch(checked.begin(), checked.end(), ancestry.begin(), ancestry.end());

        return first == checked.end() ? std::nullopt
                                      : std::optional(Scene{fragment->module, *first, {first, checked.end()}});
    }

    std::optional<Fragment>
    View::check(const Place &place, const Luau::ModulePtr &stale, const Source &source, Luau::Position end) const {
        imports.clear();
        auto import = place.imports.begin();

        for (const auto &call : source.calls) {
            while (import != place.imports.end() && import->argument < call.argument) {
                ++import;
            }

            if (import != place.imports.end() && import->argument == call.argument && !import->module.empty()) {
                imports.emplace_back(call.expression->args.data[0]->location.begin, std::string(import->module));
            }
        }

        const std::string_view text(place.text.data(), place.text.size());

        const Region region{
            source.text.empty() ? text : source.text,
            {place.changed.line, place.changed.column},
            position(place),
            end,
        };

        return check_fragment(frontend, stale, source, region);
    }

    Luau::FragmentAutocompleteResult View::complete(const Place &place, const std::shared_ptr<Source> &source) const {
        const std::string name(place.module);
        const auto stale = frontend.moduleResolver.getModule(name);

        if (!stale || !stale->root) {
            return {};
        }

        const auto callback = [&](const std::string &tag,
                                  std::optional<const Luau::ExternType *>
                                      receiver,
                                  const std::optional<std::string> &) {
            return strings(name, receiver.value_or(nullptr), tag);
        };

        if (Luau::isWithinHotComment(source->module, position(place))) {
            std::vector<Luau::AstNode *> ancestry;

            auto directives = Luau::autocomplete_(
                stale,
                frontend.builtinTypes,
                nullptr,
                ancestry,
                nullptr,
                nullptr,
                position(place),
                nullptr,
                callback,
                true
            );

            return {stale, nullptr, std::move(directives)};
        }

        const auto around = Luau::findAncestryAtPositionForAutocomplete(source->module.root, position(place));
        auto fragment = check(place, stale, *source, find_end(around, position(place)));

        if (!fragment) {
            return {};
        }

        const auto &module = fragment->module;
        Luau::unfreeze(*module->internalTypes);
        outline(*module, fragment->ancestry, *frontend.builtinTypes);
        restore_imports(*fragment->root);

        auto found = Luau::autocomplete_(
            module,
            frontend.builtinTypes,
            module->internalTypes.get(),
            fragment->ancestry,
            frontend.globals.globalScope.get(),
            fragment->scope,
            position(place),
            frontend.fileResolver,
            callback,
            false
        );

        return {module, fragment->root.get(), std::move(found)};
    }

    std::optional<Luau::AutocompleteEntryMap>
    View::strings(const std::string &module, const Luau::ExternType *receiver, const std::string &tag) const {
        if (receiver && tag == "instar.child") {
            return texts(Tree::names(*receiver, Relation::Child));
        }

        if (receiver && tag == "instar.ancestor") {
            return texts(Tree::names(*receiver, Relation::Ancestor));
        }

        if (receiver && tag == "instar.property") {
            return texts(properties(*receiver));
        }

        const auto source = frontend.sourceModules.find(module);

        const auto environment =
            source == frontend.sourceModules.end() ? std::nullopt : source->second->environmentName;

        const auto found = environment ? reflections.find(*environment) : reflections.end();

        if (found == reflections.end()) {
            return std::nullopt;
        }

        if (tag == "instar.palette") {
            return texts(*found->second.palette);
        }

        const bool is_service = tag == "instar.service";
        const bool is_creatable = tag == "instar.creatable";

        if (!is_service && !is_creatable && tag != "instar.class") {
            return std::nullopt;
        }

        Luau::AutocompleteEntryMap entries;

        for (const auto &[name, entry] : *found->second.catalog) {
            if ((is_service && !entry.is_service) || (is_creatable && !entry.is_creatable)) {
                continue;
            }

            auto &suggestion = entries[name];
            suggestion.kind = Luau::AutocompleteEntryKind::String;
            suggestion.type = entry.type;
            suggestion.documentationSymbol = entry.type->documentationSymbol;
        }

        return entries;
    }

    std::optional<Luau::SourceCode> View::readSource(const Luau::ModuleName &) {
        return std::nullopt;
    }

    std::optional<Luau::ModuleInfo>
    View::resolveModule(const Luau::ModuleInfo *, Luau::AstExpr *expression, const Luau::TypeCheckLimits &) {
        for (const auto &[position, name] : imports) {
            if (position == expression->location.begin) {
                return Luau::ModuleInfo{name};
            }
        }

        return std::nullopt;
    }

    const Luau::Config &View::getConfig(const Luau::ModuleName &, const Luau::TypeCheckLimits &) const {
        return configuration;
    }
}
