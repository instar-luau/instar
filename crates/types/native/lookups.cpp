#include "lookups.hpp"

#include "Luau/Ast.h"
#include "Luau/BuiltinDefinitions.h"
#include "Luau/ConstraintSolver.h"
#include "Luau/Error.h"
#include "Luau/LValue.h"
#include "Luau/Scope.h"
#include "Luau/Type.h"
#include "Luau/TypeArena.h"
#include "Luau/TypePack.h"
#include "Luau/TypeUtils.h"
#include "selector.hpp"
#include "tree.hpp"

#include <algorithm>
#include <cstddef>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

LUAU_FASTFLAG(LuauCyclicRequireTypeInference)

namespace instar {
    namespace {
        using Call = Luau::MagicFunctionCallContext;
        using Result = std::optional<Luau::TypeId>;

        std::optional<std::string_view> text(const Luau::AstExprCall &call, std::size_t index = 0) {
            const auto *argument =
                index < call.args.size ? call.args.data[index]->as<Luau::AstExprConstantString>() : nullptr;

            return argument ? std::optional(std::string_view(argument->value.data, argument->value.size))
                            : std::nullopt;
        }

        Luau::TypeId optional(const Call &call, Luau::TypeId type) {
            return Luau::makeOption(call.solver->builtinTypes, *call.solver->arena, type);
        }

        Luau::TypeId reject(const Call &call, std::string message) {
            const auto &location = call.callSite->args.data[0]->location;
            Luau::GenericError error{std::move(message)};

            if (FFlag::LuauCyclicRequireTypeInference) {
                call.solver->reportError(std::move(error), location, *call.constraint->moduleName);
            } else {
                call.solver->DEPRECATED_reportError(std::move(error), location);
            }

            return call.solver->builtinTypes->errorType;
        }

        class Lookup : public Luau::MagicFunction {
        public:
            explicit Lookup(std::shared_ptr<const Catalog> catalog) : catalog(std::move(catalog)) {}

            std::optional<Luau::WithPredicate<Luau::TypePackId>> handleOldSolver(
                Luau::TypeChecker &, const Luau::ScopePtr &, const Luau::AstExprCall &,
                Luau::WithPredicate<Luau::TypePackId>
            ) final {
                return std::nullopt;
            }

            bool infer(const Call &call) final {
                const auto found = find(call);

                if (found) {
                    Luau::asMutable(call.result)
                        ->ty.emplace<Luau::BoundTypePack>(call.solver->arena->addTypePack({*found}));
                }

                return found.has_value();
            }

        protected:
            virtual Result find(const Call &call) const = 0;

            const Entry *entry(std::string_view name) const {
                const auto found = catalog->find(std::string(name));

                return found == catalog->end() ? nullptr : &found->second;
            }

        private:
            std::shared_ptr<const Catalog> catalog;
        };

        class Creation final : public Lookup {
        public:
            using Lookup::Lookup;

        private:
            Result find(const Call &call) const override {
                const auto name = text(*call.callSite);

                if (!name || call.callSite->args.size > 2) {
                    return std::nullopt;
                }

                const auto *found = entry(*name);

                if (!found) {
                    return reject(call, "Roblox has no class `" + std::string(*name) + "`.");
                }

                return found->is_creatable
                           ? found->type
                           : reject(call, "Scripts cannot create instances of `" + std::string(*name) + "`.");
            }
        };

        class Service final : public Lookup {
        public:
            using Lookup::Lookup;

        private:
            Result find(const Call &call) const override {
                const auto name = text(*call.callSite);

                if (!name || call.callSite->args.size != 1) {
                    return std::nullopt;
                }

                const auto *found = entry(*name);

                if (!found || !found->is_service) {
                    return reject(call, "Roblox has no service `" + std::string(*name) + "`.");
                }

                const auto game = Luau::first(call.arguments);

                return (game ? Tree::find(*game, Relation::Service, *name) : std::nullopt).value_or(found->type);
            }
        };

        class Search final : public Lookup {
        public:
            Search(std::shared_ptr<const Catalog> catalog, std::size_t limit)
                : Lookup(std::move(catalog)), limit(limit) {}

        private:
            Result find(const Call &call) const override {
                const auto name = text(*call.callSite);

                if (!name || call.callSite->args.size > limit) {
                    return std::nullopt;
                }

                const auto *found = entry(*name);

                return found ? optional(call, found->type)
                             : reject(call, "Roblox has no class `" + std::string(*name) + "`.");
            }

            std::size_t limit;
        };

        class Test final : public Lookup {
        public:
            using Lookup::Lookup;

            void refine(const Luau::MagicRefinementContext &context) override {
                const auto &call = *context.callSite;
                const auto *method = call.func->as<Luau::AstExprIndexName>();
                const auto name = text(call);
                const auto *found = name && call.args.size == 1 ? entry(*name) : nullptr;

                if (!method || !found || !Luau::tryGetLValue(*method->expr) || context.discriminantTypes.empty()) {
                    return;
                }

                const auto refined = context.discriminantTypes.front();

                if (refined && Luau::get<Luau::BlockedType>(*refined)) {
                    Luau::asMutable(*refined)->ty.emplace<Luau::BoundType>(found->type);
                }
            }

        private:
            Result find(const Call &call) const override {
                const auto name = text(*call.callSite);

                if (!name || call.callSite->args.size != 1 || entry(*name)) {
                    return std::nullopt;
                }

                return reject(call, "Roblox has no class `" + std::string(*name) + "`.");
            }
        };

        class Relative final : public Lookup {
        public:
            Relative(std::shared_ptr<const Catalog> catalog, Relation relation, bool is_awaited)
                : Lookup(std::move(catalog)), relation(relation), is_awaited(is_awaited) {}

        private:
            Result find(const Call &call) const override {
                const auto &site = *call.callSite;
                const std::size_t position = site.self ? 0 : 1;
                const auto count = site.args.size - std::min(position, site.args.size);
                const auto origin = Luau::first(call.arguments);

                if (!origin || count == 0 || count > (relation == Relation::Ancestor ? 1 : 2)) {
                    return std::nullopt;
                }

                const auto *option =
                    count == 2 ? site.args.data[position + 1]->as<Luau::AstExprConstantBool>() : nullptr;

                const bool is_recursive = !is_awaited && option && option->value;
                const auto name = text(site, position);

                auto found =
                    name ? Tree::find(*origin, is_recursive ? Relation::Descendant : relation, *name) : std::nullopt;

                if (!found && is_awaited) {
                    found = entry("Instance")->type;
                }

                return found && (!is_awaited || count == 2) ? optional(call, *found) : found;
            }

            Relation relation;
            bool is_awaited;
        };

        class Query final : public Lookup {
        public:
            using Lookup::Lookup;

        private:
            Result find(const Call &call) const override {
                const auto selector = text(*call.callSite);
                const auto alternatives = selector ? read_selector(*selector) : std::nullopt;

                if (!call.callSite->self || call.callSite->args.size != 1 || !alternatives || alternatives->empty()) {
                    return std::nullopt;
                }

                std::vector<Luau::TypeId> types;

                for (const auto &classes : *alternatives) {
                    const auto type = narrowest(classes);

                    if (!type) {
                        return std::nullopt;
                    }

                    if (std::find(types.begin(), types.end(), *type) == types.end()) {
                        types.push_back(*type);
                    }
                }

                auto &arena = *call.solver->arena;
                const auto item = types.size() == 1 ? types.front() : arena.addType(Luau::UnionType{std::move(types)});

                return arena.addType(
                    Luau::TableType{{},
                        Luau::TableIndexer{call.solver->builtinTypes->numberType, item},
                        {},
                        Luau::TableState::Sealed}
                );
            }

            Result narrowest(const std::vector<std::string_view> &classes) const {
                Result result;

                for (const auto name : classes) {
                    const auto *found = entry(name);

                    if (!found) {
                        return std::nullopt;
                    }

                    const auto *current = result ? Luau::get<Luau::ExternType>(*result) : nullptr;
                    const auto *candidate = Luau::get<Luau::ExternType>(found->type);

                    if (!current || Luau::isSubclass(candidate, current)) {
                        result = found->type;
                    } else if (!Luau::isSubclass(current, candidate)) {
                        return std::nullopt;
                    }
                }

                return result;
            }
        };

        void attach(std::optional<Luau::TypeId> given, const std::shared_ptr<Lookup> &lookup, const char *tag) {
            if (!given) {
                return;
            }

            const auto type = Luau::follow(*given);

            if (auto *function = Luau::getMutable<Luau::FunctionType>(type)) {
                if (lookup) {
                    function->magic = lookup;
                }

                function->tags.emplace_back(tag);
            } else if (const auto *overloads = Luau::get<Luau::IntersectionType>(type)) {
                for (const auto part : overloads->parts) {
                    attach(part, lookup, tag);
                }
            }
        }

        struct Method {
            const char *owner;
            const char *name;
        };

        Luau::Property *member(Luau::TypeId type, const char *name) {
            type = Luau::follow(type);

            const auto find = [&](auto *owner) {
                const auto found = owner->props.find(name);

                return found == owner->props.end() ? nullptr : &found->second;
            };

            if (auto *table = Luau::getMutable<Luau::TableType>(type)) {
                return find(table);
            }

            auto *external = Luau::getMutable<Luau::ExternType>(type);

            return external ? find(external) : nullptr;
        }

        void merge_overloads(Luau::GlobalTypes &globals, Luau::Property &property) {
            if (!property.readTy) {
                return;
            }

            const auto original = Luau::follow(*property.readTy);
            const auto *overloads = Luau::get<Luau::IntersectionType>(original);

            if (!overloads) {
                return;
            }

            for (const auto part : overloads->parts) {
                const auto *function = Luau::get<Luau::FunctionType>(Luau::follow(part));

                if (!function) {
                    continue;
                }

                auto [parameters, tail] = Luau::flatten(function->argTypes);

                if (parameters.size() != 3) {
                    continue;
                }

                parameters.back() = globals.builtinTypes->optionalNumberType;

                auto merged = *function;
                merged.argTypes = globals.globalTypes.addTypePack(std::move(parameters), tail);

                const auto type = globals.globalTypes.addType(std::move(merged));
                Luau::asMutable(type)->documentationSymbol = original->documentationSymbol;
                property.readTy = type;

                return;
            }
        }
    }

    void type_lookups(Luau::GlobalTypes &globals, const std::shared_ptr<const Catalog> &catalog) {
        const auto attach_method = [&](const Method &described,
                                       const std::shared_ptr<Lookup> &lookup,
                                       const char *tag) {
            const auto found = catalog->find(described.owner);

            if (const auto *method = found == catalog->end() ? nullptr : member(found->second.type, described.name)) {
                attach(method->readTy, lookup, tag);
            }
        };

        if (const auto library = Luau::tryGetGlobalBinding(globals, "Instance")) {
            if (const auto *function = member(library->typeId, "new")) {
                attach(function->readTy, std::make_shared<Creation>(catalog), "instar.creatable");
            }
        }

        if (const auto library = Luau::tryGetGlobalBinding(globals, "BrickColor")) {
            if (const auto *function = member(library->typeId, "new")) {
                attach(function->readTy, nullptr, "instar.palette");
            }
        }

        if (auto *wait = member(catalog->at("Instance").type, "WaitForChild")) {
            merge_overloads(globals, *wait);
        }

        const auto direct = std::make_shared<Search>(catalog, 1);
        const auto recursive = std::make_shared<Search>(catalog, 2);

        const auto relative = [&](Relation relation, bool is_awaited) {
            return std::make_shared<Relative>(catalog, relation, is_awaited);
        };

        attach_method({"ServiceProvider", "GetService"}, std::make_shared<Service>(catalog), "instar.service");
        attach_method({"Object", "IsA"}, std::make_shared<Test>(catalog), "instar.class");
        attach_method({"Object", "GetPropertyChangedSignal"}, nullptr, "instar.property");
        attach_method({"Instance", "FindFirstChildOfClass"}, direct, "instar.class");
        attach_method({"Instance", "FindFirstChildWhichIsA"}, recursive, "instar.class");
        attach_method({"Instance", "FindFirstAncestorOfClass"}, direct, "instar.class");
        attach_method({"Instance", "FindFirstAncestorWhichIsA"}, direct, "instar.class");
        attach_method({"Instance", "FindFirstChild"}, relative(Relation::Child, false), "instar.child");
        attach_method({"Instance", "WaitForChild"}, relative(Relation::Child, true), "instar.child");
        attach_method({"Instance", "FindFirstAncestor"}, relative(Relation::Ancestor, false), "instar.ancestor");
        attach_method({"Instance", "QueryDescendants"}, std::make_shared<Query>(catalog), "instar.selector");
    }
}
