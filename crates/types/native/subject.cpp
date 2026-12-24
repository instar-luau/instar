#include "subject.hpp"

#include "Luau/AstQuery.h"
#include "Luau/Scope.h"
#include "Luau/Type.h"
#include "Luau/TypeUtils.h"

#include <algorithm>
#include <unordered_set>
#include <utility>

namespace instar {
    namespace {
        constexpr unsigned maximum_depth = 32;

        class Finder final : public Luau::AstVisitor {
        public:
            using Luau::AstVisitor::visit;

            Finder(const Scene &scene, Luau::Position position) : scene(scene), position(position) {}

            bool visit(Luau::AstNode *node) override {
                return node->location.containsClosed(position);
            }

            bool visit(Luau::AstType *node) override {
                return visit(static_cast<Luau::AstNode *>(node));
            }

            bool visit(Luau::AstTypePack *node) override {
                return visit(static_cast<Luau::AstNode *>(node));
            }

            bool visit(Luau::AstExprLocal *node) override {
                accept(node->location, node->local->name.value, scene.type(node), node);

                if (found && found->expression == node && !found->type) {
                    found->type = scene.type(node->local);
                }

                return false;
            }

            bool visit(Luau::AstExprGlobal *node) override {
                accept(node->location, node->name.value, scene.type(node), node);

                return false;
            }

            bool visit(Luau::AstExprConstantNil *node) override {
                return constant(node);
            }

            bool visit(Luau::AstExprConstantBool *node) override {
                return constant(node);
            }

            bool visit(Luau::AstExprConstantNumber *node) override {
                return constant(node);
            }

            bool visit(Luau::AstExprConstantString *node) override {
                return constant(node);
            }

            bool visit(Luau::AstExprVarargs *node) override {
                const auto *pack = scene.module->astTypePacks.find(node);
                accept(node->location, "...", scene.type(node), node);

                if (found && found->expression == node && pack) {
                    found->type = nullptr;
                    found->pack = *pack;
                }

                return false;
            }

            bool visit(Luau::AstExprIndexName *node) override {
                if (contains(node->indexLocation)) {
                    member(scene.type(node->expr), node->indexLocation, node->index.value, scene.type(node), node);

                    return false;
                }

                return visit(static_cast<Luau::AstNode *>(node));
            }

            bool visit(Luau::AstExprIndexExpr *node) override {
                const auto *key = node->index->as<Luau::AstExprConstantString>();

                if (key && contains(key->location)) {
                    member(scene.type(node->expr), key->location, text(key), scene.type(node), node);

                    return false;
                }

                return visit(static_cast<Luau::AstNode *>(node));
            }

            bool visit(Luau::AstExprTable *node) override {
                for (const auto &item : node->items) {
                    const auto *key = item.key ? item.key->as<Luau::AstExprConstantString>() : nullptr;

                    if (key && contains(key->location)) {
                        member(owner(node, text(key)), key->location, text(key), scene.type(item.value), nullptr);

                        return false;
                    }
                }

                return visit(static_cast<Luau::AstNode *>(node));
            }

            bool visit(Luau::AstExprCall *node) override {
                if (!visit(static_cast<Luau::AstNode *>(node))) {
                    return false;
                }

                for (const auto &argument : node->typeArguments) {
                    if (argument.type) {
                        argument.type->visit(this);
                    } else {
                        argument.typePack->visit(this);
                    }
                }

                return true;
            }

            bool visit(Luau::AstExprFunction *node) override {
                if (!visit(static_cast<Luau::AstNode *>(node))) {
                    return false;
                }

                for (auto *argument : node->args) {
                    local(argument);
                }

                generics(node, node->generics, node->genericPacks);

                return true;
            }

            bool visit(Luau::AstStatLocal *node) override {
                if (!visit(static_cast<Luau::AstNode *>(node))) {
                    return false;
                }

                for (auto *variable : node->vars) {
                    local(variable);
                }

                return true;
            }

            bool visit(Luau::AstStatFor *node) override {
                if (!visit(static_cast<Luau::AstNode *>(node))) {
                    return false;
                }

                local(node->var);

                return true;
            }

            bool visit(Luau::AstStatForIn *node) override {
                if (!visit(static_cast<Luau::AstNode *>(node))) {
                    return false;
                }

                for (auto *variable : node->vars) {
                    local(variable);
                }

                return true;
            }

            bool visit(Luau::AstStatLocalFunction *node) override {
                if (!visit(static_cast<Luau::AstNode *>(node))) {
                    return false;
                }

                local(node->name);

                return true;
            }

            bool visit(Luau::AstStatFunction *node) override {
                if (contains(node->name->location)) {
                    node->name->visit(this);

                    if (found && found->expression == node->name) {
                        found->type = scene.type(node->func);
                    }

                    return false;
                }

                return visit(static_cast<Luau::AstNode *>(node));
            }

            bool visit(Luau::AstStatTypeAlias *node) override {
                if (!visit(static_cast<Luau::AstNode *>(node))) {
                    return false;
                }

                generics(node, node->generics, node->genericPacks);

                if (contains(node->nameLocation)) {
                    const auto scope = scene.scope(position);
                    const auto alias = scope ? scope->lookupType(node->name.value) : std::nullopt;
                    Subject subject{node->nameLocation, alias ? alias->type : nullptr};
                    subject.name = node->name.value;
                    subject.is_alias = true;

                    if (alias) {
                        for (const auto &parameter : alias->typeParams) {
                            subject.types.push_back(parameter.ty);
                        }

                        for (const auto &parameter : alias->typePackParams) {
                            subject.packs.push_back(parameter.tp);
                        }
                    }

                    found = std::move(subject);

                    return false;
                }

                return true;
            }

            bool visit(Luau::AstTypeReference *node) override {
                if (contains(node->nameLocation)) {
                    const auto scope = scene.scope(position);

                    const auto alias = !scope         ? std::nullopt
                                       : node->prefix ? scope->lookupImportedType(node->prefix->value, node->name.value)
                                                      : scope->lookupType(node->name.value);

                    Subject subject{node->nameLocation, resolved(node)};
                    subject.name = node->name.value;
                    subject.is_alias = alias && alias->definitionLocation;

                    for (const auto &parameter : node->parameters) {
                        if (parameter.type) {
                            subject.types.push_back(resolved(parameter.type));
                        } else {
                            subject.packs.push_back(resolved(parameter.typePack));
                        }
                    }

                    found = std::move(subject);

                    return false;
                }

                if (node->prefix && node->prefixLocation && contains(*node->prefixLocation)) {
                    const std::string prefix = node->prefix->value;
                    auto type = node->prefixLocal ? scene.type(node->prefixLocal) : nullptr;

                    if (!type) {
                        const auto scope = scene.scope(position);
                        const auto binding = scope ? scope->linearSearchForBinding(prefix) : std::nullopt;
                        type = binding ? binding->typeId : nullptr;
                    }

                    accept(*node->prefixLocation, prefix, type);

                    return false;
                }

                return visit(static_cast<Luau::AstNode *>(node));
            }

            bool visit(Luau::AstTypeTable *node) override {
                for (const auto &property : node->props) {
                    if (contains(property.location)) {
                        member(
                            resolved(node),
                            property.location,
                            property.name.value,
                            resolved(property.type),
                            nullptr
                        );

                        return false;
                    }
                }

                return visit(static_cast<Luau::AstNode *>(node));
            }

            bool visit(Luau::AstTypeFunction *node) override {
                if (!visit(static_cast<Luau::AstNode *>(node))) {
                    return false;
                }

                generics(node, node->generics, node->genericPacks);

                for (std::size_t index = 0; index < node->argNames.size && index < node->argTypes.types.size; ++index) {
                    if (const auto &name = node->argNames.data[index]) {
                        accept(name->second, name->first.value, resolved(node->argTypes.types.data[index]));
                    }
                }

                return true;
            }

            bool visit(Luau::AstTypeSingletonBool *node) override {
                accept(node->location, "", resolved(node));

                return false;
            }

            bool visit(Luau::AstTypeSingletonString *node) override {
                accept(node->location, "", resolved(node));

                return false;
            }

            bool visit(Luau::AstTypePackGeneric *node) override {
                if (contains(node->location)) {
                    found = Subject{node->location, nullptr, resolved(node)};
                    found->name = node->genericName.value;
                }

                return false;
            }

            std::optional<Subject> found;

        private:
            static std::string text(const Luau::AstExprConstantString *key) {
                return {key->value.data, key->value.size};
            }

            Luau::TypeId owner(const Luau::AstExprTable *table, const std::string &name) const {
                const auto *expected = scene.module->astExpectedTypes.find(table);

                return expected && find_member(*expected, name) ? *expected : scene.type(table);
            }

            bool contains(const Luau::Location &location) const {
                return location.contains(position);
            }

            Luau::TypeId resolved(const Luau::AstType *node) const {
                const auto *type = scene.module->astResolvedTypes.find(node);

                return type ? *type : nullptr;
            }

            Luau::TypePackId resolved(const Luau::AstTypePack *node) const {
                const auto *pack = scene.module->astResolvedTypePacks.find(node);

                return pack ? *pack : nullptr;
            }

            void accept(
                const Luau::Location &location, std::string name, Luau::TypeId type,
                const Luau::AstExpr *expression = nullptr
            ) {
                if (contains(location)) {
                    found = Subject{location, type};
                    found->name = std::move(name);
                    found->expression = expression;
                }
            }

            void member(
                Luau::TypeId receiver, const Luau::Location &location, std::string name, Luau::TypeId type,
                const Luau::AstExpr *expression
            ) {
                Subject subject{location, type};
                subject.receiver = receiver;
                subject.name = std::move(name);
                subject.expression = expression;
                found = std::move(subject);
            }

            bool constant(const Luau::AstExpr *node) {
                accept(node->location, "", scene.type(node), node);

                return false;
            }

            void local(Luau::AstLocal *variable) {
                accept(variable->location, variable->name.value, scene.type(variable));
            }

            void generics(
                Luau::AstNode *owner, Luau::AstArray<Luau::AstGenericType *> types,
                Luau::AstArray<Luau::AstGenericTypePack *> packs
            ) {
                const auto *scope = scene.module->astScopes.find(owner);

                for (const auto *generic : types) {
                    const auto type = scope ? (*scope)->lookupType(generic->name.value) : std::nullopt;
                    accept(generic->location, generic->name.value, type ? type->type : nullptr);
                }

                for (const auto *generic : packs) {
                    if (contains(generic->location)) {
                        const auto pack = scope ? (*scope)->lookupPack(generic->name.value) : std::nullopt;
                        found = Subject{generic->location, nullptr, pack.value_or(nullptr)};
                        found->name = generic->name.value;
                    }
                }
            }

            const Scene &scene;
            Luau::Position position;
        };

        std::optional<Luau::Location> location(const Luau::Property &property) {
            return property.location ? property.location : property.typeLocation;
        }
    }

    Luau::ScopePtr Scene::scope(Luau::Position position) const {
        return Luau::findScopeAtPosition(*module, position);
    }

    Luau::TypeId Scene::type(const Luau::AstExpr *expression) const {
        const auto *type = module->astTypes.find(expression);

        return type ? *type : nullptr;
    }

    Luau::TypeId Scene::type(Luau::AstLocal *local) const {
        for (const auto &[location, scope] : module->scopes) {
            if (const auto found = scope->bindings.find(Luau::Symbol{local}); found != scope->bindings.end()) {
                return found->second.typeId;
            }
        }

        return nullptr;
    }

    std::optional<Subject> find_subject(const Scene &scene, Luau::Position position) {
        Finder finder(scene, position);
        scene.root->visit(&finder);

        if (finder.found && !finder.found->type && !finder.found->pack) {
            return std::nullopt;
        }

        return std::move(finder.found);
    }

    std::optional<Member> find_member(Luau::TypeId type, const std::string &name, unsigned depth) {
        if (!type || depth > maximum_depth) {
            return std::nullopt;
        }

        type = Luau::follow(type);

        const auto inherited = [&](Luau::TypeId metatable) -> std::optional<Member> {
            const auto index = find_member(metatable, "__index", depth + 1);

            return index && index->property->readTy ? find_member(*index->property->readTy, name, depth + 1)
                                                    : std::nullopt;
        };

        if (const auto *table = Luau::get<Luau::TableType>(type)) {
            const auto found = table->props.find(name);

            return found == table->props.end() ? std::nullopt : std::optional(Member{&found->second, type});
        }

        if (const auto *external = Luau::get<Luau::ExternType>(type)) {
            const auto found = external->props.find(name);

            if (found != external->props.end()) {
                return Member{&found->second, type};
            }

            return external->parent ? find_member(*external->parent, name, depth + 1) : std::nullopt;
        }

        if (const auto *metatable = Luau::get<Luau::MetatableType>(type)) {
            const auto found = find_member(metatable->table, name, depth + 1);

            return found ? found : inherited(metatable->metatable);
        }

        if (const auto *primitive = Luau::get<Luau::PrimitiveType>(type)) {
            return primitive->metatable ? inherited(*primitive->metatable) : std::nullopt;
        }

        if (const auto *intersection = Luau::get<Luau::IntersectionType>(type)) {
            for (const auto part : intersection->parts) {
                if (const auto found = find_member(part, name, depth + 1)) {
                    return found;
                }
            }
        } else if (const auto *options = Luau::get<Luau::UnionType>(type)) {
            std::optional<Member> result;

            for (const auto option : options->options) {
                if (Luau::isNil(option)) {
                    continue;
                }

                const auto found = find_member(option, name, depth + 1);

                if (!found || (result && location(*result->property) != location(*found->property))) {
                    return std::nullopt;
                }

                result = found;
            }

            return result;
        }

        return std::nullopt;
    }

    std::optional<Origin> find_origin(const Member &member, const Aliases &aliases) {
        const auto owner = Luau::follow(member.owner);
        const auto *used = Luau::get<Luau::TableType>(owner);
        const auto *table = used ? aliases.find_declared(*used) : nullptr;
        const auto *external = Luau::get<Luau::ExternType>(owner);

        const auto module = table      ? table->definitionModuleName
                            : external ? external->definitionModuleName
                                       : Luau::ModuleName();

        if (const auto declared = location(*member.property); declared && !module.empty()) {
            return Origin{module, *declared};
        }

        const auto type = member.property->readTy ? member.property->readTy : member.property->writeTy;

        return type && Luau::get<Luau::FunctionType>(Luau::follow(*type)) ? find_origin(*type, aliases) : std::nullopt;
    }

    std::optional<Origin> find_origin(Luau::TypeId type, const Aliases &aliases) {
        if (!type) {
            return std::nullopt;
        }

        type = Luau::follow(type);

        while (const auto *metatable = Luau::get<Luau::MetatableType>(type)) {
            type = Luau::follow(metatable->table);
        }

        if (const auto *function = Luau::get<Luau::FunctionType>(type)) {
            if (function->definition && function->definition->definitionModuleName) {
                const auto &definition = *function->definition;
                const bool is_named = definition.originalNameLocation.begin != definition.originalNameLocation.end;

                return Origin{*definition.definitionModuleName,
                    is_named ? definition.originalNameLocation : definition.definitionLocation};
            }
        } else if (const auto *table = Luau::get<Luau::TableType>(type)) {
            const auto *declared = aliases.find_declared(*table);

            if (declared && !declared->definitionModuleName.empty()) {
                return Origin{declared->definitionModuleName, declared->definitionLocation};
            }
        } else if (const auto *external = Luau::get<Luau::ExternType>(type)) {
            if (!external->definitionModuleName.empty() && external->definitionLocation) {
                return Origin{external->definitionModuleName, *external->definitionLocation};
            }
        }

        return std::nullopt;
    }

    std::vector<Luau::TypeId> functions(Luau::TypeId type) {
        std::vector<Luau::TypeId> result;
        std::vector<Luau::TypeId> pending;
        std::unordered_set<Luau::TypeId> seen;

        if (type) {
            pending.push_back(type);
        }

        while (!pending.empty()) {
            const auto current = Luau::follow(pending.back());
            pending.pop_back();

            if (!seen.insert(current).second) {
                continue;
            }

            if (Luau::get<Luau::FunctionType>(current)) {
                result.push_back(current);
            } else if (const auto *intersection = Luau::get<Luau::IntersectionType>(current)) {
                pending.insert(pending.end(), intersection->parts.rbegin(), intersection->parts.rend());
            } else if (const auto *options = Luau::get<Luau::UnionType>(current)) {
                pending.insert(pending.end(), options->options.rbegin(), options->options.rend());
            }
        }

        return result;
    }
}
