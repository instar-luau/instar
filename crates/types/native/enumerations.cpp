#include "enumerations.hpp"

#include "Luau/BuiltinDefinitions.h"
#include "Luau/Scope.h"
#include "Luau/Type.h"
#include "Luau/TypeArena.h"
#include "instar-types/src/bridge.rs.h"

#include <initializer_list>
#include <optional>
#include <string>
#include <utility>

namespace instar {
    namespace {
        constexpr const char *GLOBAL = "@roblox/global/Enum";

        std::string type_symbol(const char *name) {
            return std::string("@roblox/globaltype/").append(name);
        }

        class Builder {
        public:
            explicit Builder(Luau::GlobalTypes &globals)
                : globals(globals), arena(globals.globalTypes), builtins(*globals.builtinTypes) {}

            void build(rust::Slice<const Enumeration> enumerations) {
                const auto base_metatable = metatable();
                const auto item_metatable = metatable();
                const auto base = external("Enum", builtins.externType, base_metatable, type_symbol("Enum"));
                const auto item = external("EnumItem", builtins.externType, item_metatable, type_symbol("EnumItem"));
                const auto root = external("Enumerations", builtins.externType, metatable(), GLOBAL);

                auto &methods = members(base);
                methods.emplace("GetEnumItems", method(base, {}, {}, array(builtins.anyType)));
                methods.emplace("FromName", method(base, {builtins.stringType}, {"Name"}, builtins.anyType));
                methods.emplace("FromValue", method(base, {builtins.numberType}, {"Number"}, builtins.anyType));
                Luau::assignPropDocumentationSymbols(methods, type_symbol("Enum"));

                auto &fields = members(item);
                fields.emplace("Name", Luau::Property::rw(builtins.stringType));
                fields.emplace("Value", Luau::Property::rw(builtins.numberType));
                fields.emplace("EnumType", Luau::Property::rw(base));
                fields.emplace("IsA", method(item, {builtins.stringType}, {"enumName"}, builtins.booleanType));
                Luau::assignPropDocumentationSymbols(fields, type_symbol("EnumItem"));

                auto &collections = members(root);
                collections.emplace("GetEnums", method(root, {}, {}, array(base)));
                Luau::assignPropDocumentationSymbols(collections, type_symbol("Enums"));

                Luau::getMutable<Luau::ExternType>(root)->indexer = Luau::TableIndexer{builtins.stringType, base};
                Luau::attachTag(root, "instar.namespace");

                auto &types = globals.globalScope->importedTypeBindings["Enum"];

                for (const auto &enumeration : enumerations) {
                    const std::string name(enumeration.name);
                    const auto symbol = std::string(GLOBAL).append(".").append(name);
                    const auto member = external("Enum." + name, item, item_metatable, symbol);
                    const auto collection = external("typeof(Enum." + name + ")", base, base_metatable, symbol);

                    fill(collection, member, enumeration);

                    for (const char *inherited : {"GetEnumItems", "FromName", "FromValue"}) {
                        members(collection).at(inherited).documentationSymbol =
                            methods.at(inherited).documentationSymbol;
                    }

                    auto property = Luau::Property::rw(collection);
                    property.documentationSymbol = symbol;
                    collections.emplace(name, std::move(property));
                    types.emplace(name, Luau::TypeFun{member});
                }

                auto &exported = globals.globalScope->exportedTypeBindings;
                exported.emplace("Enum", Luau::TypeFun{base});
                exported.emplace("EnumItem", Luau::TypeFun{item});
                exported.emplace("Enumerations", Luau::TypeFun{root});
                Luau::addGlobalBinding(globals, "Enum", root, "@roblox");

                for (const auto type : {base, item, root}) {
                    Luau::persist(type);
                }
            }

        private:
            void fill(Luau::TypeId collection, Luau::TypeId member, const Enumeration &enumeration) {
                Luau::attachTag(collection, "instar.namespace");

                auto &properties = members(collection);
                const auto optional = Luau::makeOption(Luau::NotNull{&builtins}, arena, member);

                for (const auto &item : enumeration.items) {
                    const std::string name(item);
                    auto property = Luau::Property::rw(member);

                    property.documentationSymbol =
                        std::string("@roblox/enum/").append(std::string(enumeration.name)).append(".").append(name);

                    properties.emplace(name, std::move(property));
                }

                properties.emplace("GetEnumItems", method(collection, {}, {}, array(member)));
                properties.emplace("FromName", method(collection, {builtins.stringType}, {"name"}, optional));
                properties.emplace("FromValue", method(collection, {builtins.numberType}, {"value"}, optional));
            }

            Luau::TypeId metatable() {
                return arena.addType(Luau::TableType{Luau::TableState::Sealed, {}});
            }

            Luau::TypeId array(Luau::TypeId item) {
                return arena.addType(
                    Luau::TableType{{}, Luau::TableIndexer{builtins.numberType, item}, {}, Luau::TableState::Sealed}
                );
            }

            Luau::TypeId
            external(const std::string &name, Luau::TypeId parent, Luau::TypeId metatable, const std::string &symbol) {
                const auto type =
                    arena.addType(Luau::ExternType{name, {}, parent, metatable, {}, {}, "@roblox", std::nullopt});

                Luau::asMutable(type)->documentationSymbol = symbol;

                return type;
            }

            Luau::Property method(
                Luau::TypeId receiver, std::initializer_list<Luau::TypeId> parameters,
                std::initializer_list<std::string> names, Luau::TypeId result
            ) {
                return Luau::Property::rw(Luau::makeFunction(arena, receiver, parameters, names, {result}));
            }

            static Luau::ExternType::Props &members(Luau::TypeId type) {
                return Luau::getMutable<Luau::ExternType>(type)->props;
            }

            Luau::GlobalTypes &globals;
            Luau::TypeArena &arena;
            Luau::BuiltinTypes &builtins;
        };
    }

    void declare(Luau::GlobalTypes &globals, rust::Slice<const Enumeration> enumerations) {
        Builder(globals).build(enumerations);
    }
}
