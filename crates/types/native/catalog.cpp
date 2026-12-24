#include "catalog.hpp"

#include "Luau/BuiltinDefinitions.h"
#include "Luau/Scope.h"
#include "Luau/Type.h"
#include "Luau/TypeUtils.h"
#include "instar-types/src/bridge.rs.h"

#include <stdexcept>

namespace instar {
    namespace {
        Luau::ExternType *external(const Luau::GlobalTypes &globals, const std::string &name) {
            const auto found = globals.globalScope->lookupType(name);

            return found ? Luau::getMutable<Luau::ExternType>(Luau::follow(found->type)) : nullptr;
        }

        void permit(Luau::ExternType &type, const Class &permissions) {
            for (const auto &access : permissions.properties) {
                const std::string name(access.name);
                const auto property = type.props.find(name);

                if (property == type.props.end()) {
                    throw std::invalid_argument("Roblox class `" + type.name + "` has no property `" + name + "`.");
                }

                if (!access.can_read && !access.can_write) {
                    type.tags.emplace_back("instar.property." + name);
                    type.props.erase(property);
                } else if (!access.can_read) {
                    property->second.readTy.reset();
                } else if (!access.can_write) {
                    property->second.writeTy.reset();
                }
            }
        }
    }

    std::shared_ptr<const Catalog> permit(Luau::GlobalTypes &globals, rust::Slice<const Class> classes) {
        const auto *base = external(globals, "Object");
        const auto *instance = external(globals, "Instance");

        if (!base || !instance) {
            throw std::invalid_argument("Roblox declarations need the classes `Object` and `Instance`.");
        }

        auto catalog = std::make_shared<Catalog>();

        for (const auto &[name, binding] : globals.globalScope->exportedTypeBindings) {
            const auto type = Luau::follow(binding.type);
            auto *declared = Luau::getMutable<Luau::ExternType>(type);

            if (!declared || !Luau::isSubclass(declared, base)) {
                continue;
            }

            declared->tags.emplace_back("instar.class");

            if (Luau::isSubclass(declared, instance)) {
                declared->metatable = instance->metatable;
            }

            catalog->emplace(name, Entry{type, false, false});
        }

        for (const auto &permissions : classes) {
            const std::string name(permissions.name);
            const auto found = catalog->find(name);

            if (found == catalog->end()) {
                throw std::invalid_argument("Nothing declares the Roblox class `" + name + "`.");
            }

            found->second.is_service = permissions.is_service;
            found->second.is_creatable = permissions.is_creatable;
            permit(*Luau::getMutable<Luau::ExternType>(found->second.type), permissions);
        }

        return catalog;
    }

    void deprecate(Luau::GlobalTypes &globals, rust::Slice<const Deprecation> deprecations) {
        for (const auto &deprecation : deprecations) {
            const std::string owner(deprecation.owner);
            const std::string member(deprecation.member);
            auto *type = external(globals, owner);

            if (!type || type->props.count(member) == 0) {
                throw std::invalid_argument(
                    std::string("Roblox class `").append(owner).append("` has no member `").append(member).append("`.")
                );
            }

            auto &property = type->props.at(member);
            property.deprecated = true;
            property.deprecatedSuggestion = std::string(deprecation.replacement);
        }
    }
}
