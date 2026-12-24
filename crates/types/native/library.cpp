#include "library.hpp"

#include "Luau/ConstraintGenerator.h"
#include "Luau/ConstraintGraph.h"
#include "Luau/ConstraintSolver.h"
#include "Luau/DataFlowGraph.h"
#include "Luau/ModuleResolver.h"
#include "Luau/Normalize.h"
#include "Luau/Parser.h"
#include "Luau/Scope.h"
#include "Luau/Subtyping.h"
#include "Luau/Type.h"
#include "Luau/TypeFunction.h"
#include "Luau/UnifierSharedState.h"
#include "Luau/VisitType.h"

#include <stdexcept>
#include <utility>

namespace instar {
    namespace {
        [[noreturn]] void reject(const Luau::Location &location, const std::string &reason) {
            throw std::invalid_argument(
                "Roblox declarations are invalid on line " + std::to_string(location.begin.line + 1) + ". " + reason
            );
        }

        void solve(Luau::Frontend &frontend, const Luau::ModulePtr &module) {
            Luau::InternalErrorReporter reporter;
            Luau::NullModuleResolver resolver;
            Luau::TypeCheckLimits limits;

            const Luau::NotNull reporting{&reporter};
            const Luau::NotNull<Luau::ModuleResolver> imports{&resolver};
            const Luau::NotNull arena{module->internalTypes.get()};
            const Luau::NotNull builtins = frontend.builtinTypes;

            Luau::UnifierSharedState unification{reporting};
            Luau::Normalizer normalizer{arena, builtins, Luau::NotNull{&unification}, Luau::SolverMode::New};
            Luau::TypeFunctionRuntime runtime{reporting, Luau::NotNull{&limits}};
            Luau::ConstraintGraph graph{builtins};

            Luau::Subtyping subtyping{builtins, arena, Luau::NotNull{&normalizer}, Luau::NotNull{&runtime}, reporting};

            auto flow = Luau::DataFlowGraphBuilder::build(
                module->root,
                Luau::NotNull{&module->defArena},
                Luau::NotNull{&module->keyArena},
                reporting
            );

            Luau::ConstraintGenerator generator{module,
                Luau::NotNull{&normalizer},
                Luau::NotNull{&runtime},
                imports,
                builtins,
                reporting,
                frontend.globals.globalScope,
                frontend.globals.globalTypeFunctionScope,
                {},
                nullptr,
                Luau::NotNull{&flow},
                {},
                Luau::NotNull{&graph}};

            auto constraints = generator.run(module->root);
            module->errors = std::move(constraints.errors);

            Luau::ConstraintSolver solver{Luau::NotNull{&normalizer},
                Luau::NotNull{&runtime},
                module,
                imports,
                {},
                nullptr,
                Luau::NotNull{&flow},
                limits,
                std::move(constraints),
                Luau::NotNull{&graph},
                Luau::NotNull{&subtyping}};

            solver.run();
            module->errors.insert(module->errors.end(), solver.errors.begin(), solver.errors.end());
            module->scopes = std::move(generator.scopes);
        }

        void document(Luau::TypeId type, const std::string &symbol) {
            const auto describe = [&](auto *owner) {
                for (auto &[name, property] : owner->props) {
                    property.documentationSymbol = std::string(symbol).append(".").append(name);
                }
            };

            Luau::asMutable(type)->documentationSymbol = symbol;

            if (auto *table = Luau::getMutable<Luau::TableType>(type)) {
                describe(table);
            } else if (auto *external = Luau::getMutable<Luau::ExternType>(type)) {
                describe(external);
            }
        }

        class Namer final : public Luau::TypeOnceVisitor {
        public:
            Namer(const Luau::Module &module, const std::string &name)
                : Luau::TypeOnceVisitor("Namer", true), package(module.name), name(name) {}

            bool visit(Luau::TypeId type, const Luau::TableType &table) override {
                if (table.definitionModuleName == package) {
                    Luau::getMutable<Luau::TableType>(type)->definitionModuleName = name;
                }

                return true;
            }

            bool visit(Luau::TypeId type, const Luau::ExternType &external) override {
                if (external.definitionModuleName != package) {
                    return false;
                }

                Luau::getMutable<Luau::ExternType>(type)->definitionModuleName = name;

                return true;
            }

            bool visit(Luau::TypeId type, const Luau::FunctionType &function) override {
                if (function.definition && function.definition->definitionModuleName == package) {
                    auto definition = *function.definition;
                    definition.definitionModuleName = name;
                    Luau::getMutable<Luau::FunctionType>(type)->definition = std::move(definition);
                }

                return true;
            }

        private:
            const std::string &package;
            const std::string &name;
        };
    }

    Luau::ModulePtr
    load_library(Luau::Frontend &frontend, const std::string &package, const std::string &name, rust::Str text) {
        Luau::ParseOptions options;
        options.allowDeclarationSyntax = true;

        auto module = std::make_shared<Luau::Module>(std::make_shared<Luau::TypeArena>());
        module->name = name;
        module->humanReadableName = package;
        module->mode = Luau::Mode::Definition;
        module->checkedInNewSolver = true;
        module->internalTypes->owningModule = module.get();
        module->interfaceTypes.owningModule = module.get();
        module->allocator = std::make_shared<Luau::Allocator>();
        module->names = std::make_shared<Luau::AstNameTable>(*module->allocator);

        const auto parsed = Luau::Parser::parse(text.data(), text.size(), *module->names, *module->allocator, options);

        if (!parsed.errors.empty()) {
            reject(parsed.errors.front().getLocation(), parsed.errors.front().what());
        }

        module->root = parsed.root;
        solve(frontend, module);

        if (!module->errors.empty()) {
            reject(module->errors.front().location, Luau::toString(module->errors.front()));
        }

        auto &globals = frontend.globals;
        std::vector<Luau::TypeId> declared;

        for (const auto &[name, global] : module->declaredGlobals) {
            const auto type = Luau::follow(global);
            const auto symbol = std::string(package).append("/global/").append(name);

            if (!type->persistent) {
                document(type, symbol);
            }

            globals.globalScope->bindings[globals.globalNames.names->getOrAdd(name.c_str())] =
                Luau::Binding{type, {}, false, {}, symbol};

            declared.push_back(type);
        }

        for (auto [name, exported] : module->getModuleScope()->exportedTypeBindings) {
            exported.type = Luau::follow(exported.type);

            if (!exported.type->persistent) {
                document(exported.type, std::string(package).append("/globaltype/").append(name));
            }

            declared.push_back(exported.type);
            globals.globalScope->exportedTypeBindings.insert_or_assign(name, std::move(exported));
        }

        for (const auto type : declared) {
            Luau::persist(type);
        }

        return module;
    }

    void name_library(const Luau::Module &module, const Luau::Scope &scope, const std::string &name) {
        Namer namer(module, name);

        for (const auto &[declared, type] : module.declaredGlobals) {
            if (const auto binding = scope.linearSearchForBinding(declared, false)) {
                namer.traverse(binding->typeId);
            }
        }

        for (const auto &[declared, type] : module.exportedTypeBindings) {
            if (const auto found = scope.exportedTypeBindings.find(declared);
                found != scope.exportedTypeBindings.end()) {
                namer.traverse(found->second.type);
            }
        }
    }
}
