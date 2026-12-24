#include "outline.hpp"

#include "Luau/Type.h"
#include "Luau/TypePack.h"
#include "Luau/TypeUtils.h"
#include "Luau/VisitType.h"

#include <algorithm>
#include <optional>
#include <string>
#include <utility>

namespace instar {
    namespace {

        constexpr std::size_t maximum_size = 256;
        constexpr unsigned maximum_depth = 32;

        struct Size final : Luau::TypeOnceVisitor {
            Size() : Luau::TypeOnceVisitor("Size", true) {}

            bool visit(Luau::TypeId) override {
                return ++count <= maximum_size;
            }

            bool visit(Luau::TypeId, const Luau::ExternType &) override {
                return false;
            }

            std::size_t count = 0;
        };

        bool is_large(Luau::TypeId type) {
            Size size;
            size.traverse(type);

            return size.count > maximum_size;
        }

        bool is_opaque(Luau::TypeId type) {
            return Luau::get<Luau::AnyType>(type) || Luau::get<Luau::UnknownType>(type) ||
                   Luau::get<Luau::GenericType>(type) || Luau::get<Luau::FreeType>(type) ||
                   Luau::get<Luau::ErrorType>(type);
        }

        Members inherited(Luau::TypeId metatable, unsigned depth) {
            const auto declared = members(metatable, depth + 1);
            const auto index = declared.find("__index");

            const auto readable = index == declared.end() ? std::nullopt : index->second.readTy;

            if (!readable) {
                return {};
            }

            const auto type = Luau::follow(*readable);
            const auto *function = Luau::get<Luau::FunctionType>(type);
            const auto result = function ? Luau::first(function->retTypes) : type;

            return result ? members(*result, depth + 1) : Members();
        }

        bool accepts(Luau::TypeId parameter, Luau::TypeId value, const Members &known) {
            parameter = Luau::follow(parameter);

            if (parameter == value || is_opaque(parameter)) {
                return true;
            }

            if (const auto *options = Luau::get<Luau::UnionType>(parameter)) {
                return std::any_of(options->options.begin(), options->options.end(), [&](Luau::TypeId option) {
                    return accepts(option, value, known);
                });
            }

            if (!Luau::get<Luau::TableType>(parameter) && !Luau::get<Luau::MetatableType>(parameter)) {
                return false;
            }

            const auto required = members(parameter);

            return std::all_of(required.begin(), required.end(), [&](const auto &member) {
                return known.count(member.first) != 0 ||
                       (member.second.readTy && Luau::isOptional(*member.second.readTy));
            });
        }

        class Outline {
        public:
            Outline(Luau::TypeArena &arena, Luau::TypeId value) : arena(arena), value(Luau::follow(value)) {}

            Luau::TypeId make(bool is_method) {
                const auto known = members(value);
                auto declared = known;

                for (auto &[name, property] : declared) {
                    if (is_method && property.readTy) {
                        property.readTy = method(*property.readTy, known);
                    }
                }

                return arena.addType(Luau::ExternType{"", std::move(declared), {}, {}, {}, {}, "", {}});
            }

        private:
            Luau::TypeId method(Luau::TypeId type, const Members &known) {
                type = Luau::follow(type);

                if (const auto *function = Luau::get<Luau::FunctionType>(type)) {
                    const auto first = Luau::first(function->argTypes);

                    if (function->hasSelf || !first || !accepts(*first, value, known)) {
                        return type;
                    }

                    auto marked = *function;
                    marked.hasSelf = true;

                    return add(type, std::move(marked));
                }

                if (const auto *intersection = Luau::get<Luau::IntersectionType>(type)) {
                    auto marked = *intersection;

                    for (auto &part : marked.parts) {
                        part = method(part, known);
                    }

                    return add(type, std::move(marked));
                }

                return type;
            }

            template <typename Value> Luau::TypeId add(Luau::TypeId original, Value marked) {
                const auto type = arena.addType(std::move(marked));
                Luau::asMutable(type)->documentationSymbol = original->documentationSymbol;

                return type;
            }

            Luau::TypeArena &arena;
            Luau::TypeId value;
        };
    }

    Members members(Luau::TypeId type, unsigned depth) {
        type = Luau::follow(type);

        if (depth > maximum_depth) {
            return {};
        }

        if (const auto *table = Luau::get<Luau::TableType>(type)) {
            return {table->props.begin(), table->props.end()};
        }

        if (const auto *external = Luau::get<Luau::ExternType>(type)) {
            auto found = external->props;

            if (external->parent) {
                found.merge(members(*external->parent, depth + 1));
            }

            return found;
        }

        if (const auto *metatable = Luau::get<Luau::MetatableType>(type)) {
            auto found = members(metatable->table, depth + 1);
            found.merge(inherited(metatable->metatable, depth));

            return found;
        }

        if (const auto *primitive = Luau::get<Luau::PrimitiveType>(type)) {
            return primitive->metatable ? inherited(*primitive->metatable, depth) : Members();
        }

        if (const auto *intersection = Luau::get<Luau::IntersectionType>(type)) {
            Members found;

            for (const auto part : intersection->parts) {
                found.merge(members(part, depth + 1));
            }

            return found;
        }

        std::optional<Members> found;

        if (const auto *options = Luau::get<Luau::UnionType>(type)) {
            for (const auto option : options->options) {
                const auto value = Luau::follow(option);

                if (Luau::isNil(value) || Luau::get<Luau::ErrorType>(value) || Luau::get<Luau::NeverType>(value)) {
                    continue;
                }

                auto other = members(value, depth + 1);

                if (!found) {
                    found = std::move(other);
                    continue;
                }

                for (auto member = found->begin(); member != found->end();) {
                    member = other.count(member->first) == 0 ? found->erase(member) : std::next(member);
                }
            }
        }

        return found.value_or(Members());
    }

    void
    outline(Luau::Module &module, const std::vector<Luau::AstNode *> &ancestry, const Luau::BuiltinTypes &builtins) {
        for (auto *node : ancestry) {
            const auto *expression = node->asExpr();
            auto *expected = expression ? module.astExpectedTypes.find(expression) : nullptr;

            if (expected && is_large(*expected)) {
                *expected = builtins.neverType;
            }

            const auto *call = node->as<Luau::AstExprCall>();
            const auto *resolved = call ? module.astOverloadResolvedTypes.find(call) : nullptr;
            const auto *called = resolved ? resolved : call ? module.astTypes.find(call->func) : nullptr;

            if (called && is_large(*called)) {
                module.astOverloadResolvedTypes[call] = builtins.neverType;
            }
        }

        const auto *index = ancestry.empty() ? nullptr : ancestry.back()->as<Luau::AstExprIndexName>();
        auto *type = index ? module.astTypes.find(index->expr) : nullptr;

        if (type && is_large(*type) && !Luau::get<Luau::ExternType>(Luau::follow(*type))) {
            *type = Outline(*module.internalTypes, *type).make(index->op == ':');
        }
    }
}
