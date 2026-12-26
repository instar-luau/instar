#include "catalog.hpp"

#include "Luau/BuiltinDefinitions.h"
#include "Luau/Scope.h"
#include "Luau/Type.h"
#include "Luau/TypeUtils.h"
#include "instar-types/src/bridge.rs.h"
#include "sides.hpp"

#include <stdexcept>

namespace instar {
    namespace {
        Luau::ExternType *external(const Luau::GlobalTypes &globals, const std::string &name) {
            const auto found = globals.globalScope->lookupType(name);

            return found ? Luau::getMutable<Luau::ExternType>(Luau::follow(found->type)) : nullptr;
        }

        Luau::ExternType &declared(const Luau::GlobalTypes &globals, const rust::String &name) {
            auto *type = external(globals, std::string(name));

            if (!type) {
                throw std::invalid_argument("Nothing declares the Roblox class `" + std::string(name) + "`.");
            }

            return *type;
        }

        Luau::Property &member(Luau::ExternType &type, const rust::String &name) {
            const auto found = type.props.find(std::string(name));

            if (found == type.props.end()) {
                throw std::invalid_argument(
                    "Roblox class `" + type.name + "` has no member `" + std::string(name) + "`."
                );
            }

            return found->second;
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
            auto &property = member(declared(globals, deprecation.owner), deprecation.member);
            property.deprecated = true;
            property.deprecatedSuggestion = std::string(deprecation.replacement);
        }
    }

    void restrict_sides(Luau::GlobalTypes &globals, rust::Slice<const Restriction> restrictions) {
        for (const auto &restriction : restrictions) {
            auto &type = declared(globals, restriction.owner);
            const auto *tag = restriction.is_client ? CLIENT : SERVER;
            auto &tags = restriction.member.empty() ? type.tags : member(type, restriction.member).tags;
            tags.emplace_back(tag);
        }
    }
}
