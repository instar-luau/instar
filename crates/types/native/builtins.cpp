#include "builtins.hpp"

#include "Luau/BuiltinDefinitions.h"
#include "Luau/ConfigResolver.h"
#include "Luau/FileResolver.h"
#include "Luau/Frontend.h"
#include "Luau/Scope.h"
#include "Luau/Type.h"
#include "instar-types/src/bridge.rs.h"

#include <string>

namespace instar {
    namespace {
        void collect(rust::Vec<Builtin> &found, const Builtin &symbol, Luau::TypeId type) {
            found.push_back(symbol);
            type = Luau::follow(type);

            const auto collect_members = [&](const auto &members) {
                for (const auto &[name, member] : members) {
                    found.push_back(
                        {std::string(symbol.name).append(".").append(name),
                            member.documentationSymbol.value_or(""),
                            symbol.is_type,
                            true,
                            symbol.is_type_function}
                    );
                }
            };

            if (const auto *table = Luau::get<Luau::TableType>(type)) {
                collect_members(table->props);
            } else if (const auto *external = Luau::get<Luau::ExternType>(type)) {
                collect_members(external->props);
            }
        }

        void collect(rust::Vec<Builtin> &found, const Luau::Scope &scope, bool is_type_function) {
            for (const auto &[name, binding] : scope.bindings) {
                const auto documentation = binding.documentationSymbol.value_or("");
                collect(found, {name.c_str(), documentation, false, false, is_type_function}, binding.typeId);
            }

            for (const auto &[name, binding] : scope.exportedTypeBindings) {
                const auto type = Luau::follow(binding.type);
                const auto documentation = type->documentationSymbol.value_or("");
                collect(found, {name, documentation, true, false, is_type_function}, type);
            }
        }
    }

    rust::Vec<Builtin> builtins() {
        Luau::NullFileResolver files;
        Luau::NullConfigResolver settings;
        Luau::Frontend frontend(Luau::SolverMode::New, &files, &settings);
        Luau::registerBuiltinGlobals(frontend, frontend.globals);

        rust::Vec<Builtin> found;
        collect(found, *frontend.globals.globalScope, false);
        collect(found, *frontend.globals.globalTypeFunctionScope, true);

        return found;
    }
}
