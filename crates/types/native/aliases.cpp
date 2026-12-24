#include "aliases.hpp"

#include "Luau/Scope.h"

#include <algorithm>

namespace instar {
    namespace {
        bool is_instance(const Luau::TableType &table) {
            return !table.instantiatedTypeParams.empty() || !table.instantiatedTypePackParams.empty();
        }

        bool is_declared(const Luau::TableType &table) {
            return std::all_of(table.props.begin(), table.props.end(), [&](const auto &member) {
                const auto &place = member.second.typeLocation;

                return !place || table.definitionLocation.encloses(*place);
            });
        }

        bool has_same_places(const Luau::TableType &left, const Luau::TableType &right) {
            return std::equal(
                left.props.begin(),
                left.props.end(),
                right.props.begin(),
                right.props.end(),
                [](const auto &first, const auto &second) {
                    return first.first == second.first && first.second.location == second.second.location &&
                           first.second.typeLocation == second.second.typeLocation;
                }
            );
        }
    }

    void Aliases::add(const Luau::Module &module) {
        if (module.scopes.empty()) {
            return;
        }

        const auto scope = module.getModuleScope();

        for (const auto *aliases : {&scope->exportedTypeBindings, &scope->privateTypeBindings}) {
            for (const auto &[name, alias] : *aliases) {
                if (alias.typeParams.empty() && alias.typePackParams.empty()) {
                    continue;
                }

                const auto *table = Luau::get<Luau::TableType>(Luau::follow(alias.type));

                if (table && table->name && is_declared(*table)) {
                    tables.emplace(*table->name, table);
                }
            }
        }
    }

    const Luau::TableType *Aliases::find_declared(const Luau::TableType &table) const {
        if (!is_instance(table)) {
            return &table;
        }

        const Luau::TableType *result = nullptr;
        const auto [begin, end] = tables.equal_range(table.name.value_or(""));

        for (auto entry = begin; entry != end; ++entry) {
            const auto *candidate = entry->second;

            if (has_same_places(*candidate, table) &&
                (!result || candidate->definitionModuleName < result->definitionModuleName)) {
                result = candidate;
            }
        }

        return result || !is_declared(table) ? result : &table;
    }
}
