#include "program.hpp"

#include "Luau/BuiltinDefinitions.h"
#include "Luau/Instantiation2.h"
#include "Luau/RequireTracer.h"
#include "Luau/Scope.h"
#include "Luau/Type.h"
#include "catalog.hpp"
#include "enumerations.hpp"
#include "finding.hpp"
#include "flags.hpp"
#include "instar-types/src/bridge.rs.h"
#include "library.hpp"
#include "lookups.hpp"

#include <functional>
#include <stdexcept>
#include <utility>
#include <vector>

namespace instar {
    namespace {
        void unite_vectors(Luau::GlobalTypes &globals) {
            auto &scope = *globals.globalScope;
            const auto native = scope.lookupType("vector");
            const auto roblox = scope.lookupType("Vector3");
            const auto library = scope.lookupEx(Luau::AstName("vector"));

            if (!native || !roblox || !library) {
                throw std::invalid_argument("Roblox declarations need the type `Vector3`.");
            }

            auto &properties = Luau::getMutable<Luau::ExternType>(Luau::follow(roblox->type))->props;

            for (auto &[name, property] : properties) {
                property.writeTy.reset();
            }

            for (const auto &[name, property] : Luau::get<Luau::ExternType>(Luau::follow(native->type))->props) {
                properties.at(name).deprecated = false;
            }

            Luau::DenseHashMap<Luau::TypeId, Luau::TypeId> types;
            Luau::DenseHashMap<Luau::TypePackId, Luau::TypePackId> packs;
            types[Luau::follow(native->type)] = Luau::follow(roblox->type);

            Luau::Replacer replacer{Luau::NotNull{&globals.globalTypes}, Luau::NotNull{&types}, Luau::NotNull{&packs}};

            auto binding = *library->first;
            binding.typeId = replacer.substitute(binding.typeId).value_or(binding.typeId);

            scope.bindings.insert_or_assign(Luau::AstName("vector"), std::move(binding));
            scope.exportedTypeBindings.insert_or_assign("vector", *roblox);
        }

        Luau::Mode mode(Mode mode) {
            switch (mode) {
            case Mode::NoCheck:
                return Luau::Mode::NoCheck;

            case Mode::Strict:
                return Luau::Mode::Strict;

            default:
                return Luau::Mode::Nonstrict;
            }
        }

        std::string key(rust::Str environment, rust::Str tree) {
            return std::string(environment).append("/").append(std::string(tree));
        }
    }

    Program::Program(bool retains_types)
        : world(
              std::make_shared<World>(
                  static_cast<Luau::FileResolver *>(this), static_cast<Luau::ConfigResolver *>(this)
              )
          ),
          frontend(world->frontend) {
        reset_flags();

        frontend.options.retainFullTypeGraphs = retains_types;
        frontend.options.runLintChecks = true;

        frontend.prepareModuleScope = [this](const Luau::ModuleName &name, const Luau::ScopePtr &scope, bool) {
            const auto found = entries.find(name);

            if (found == entries.end()) {
                return;
            }

            if (found->second.tree) {
                found->second.tree->bind(*scope, found->second.instance);
            }

            for (const auto *global : found->second.globals) {
                scope->bindings[Luau::AstName(global)].typeId = frontend.builtinTypes->anyType;
            }
        };

        frontend.options.customModuleCheck = [this](const Luau::SourceModule &source, const Luau::Module &module) {
            if (const auto found = entries.find(module.name); found != entries.end()) {
                found->second.misuses = review_sides(source, module, found->second.runtime);
            }
        };

        Luau::registerBuiltinGlobals(frontend, frontend.globals);
    }

    std::unique_ptr<Program> program(bool retains_types) {
        return std::make_unique<Program>(retains_types);
    }

    rust::Vec<Report> Program::declare(const Environment &environment) {
        auto &globals = frontend.globals;
        const auto shared = std::exchange(globals.globalScope, std::make_shared<Luau::Scope>(globals.globalScope));

        struct Restore {
            Luau::GlobalTypes &globals;
            Luau::ScopePtr scope;

            ~Restore() {
                globals.globalScope = std::move(scope);
            }
        } const restore{globals, shared};

        globals.globalScope->builtinTypeNames = shared->builtinTypeNames;

        rust::Vec<Report> reports;

        if (environment.is_roblox) {
            instar::declare(globals, environment.enumerations);

            world->libraries.push_back(load_library(
                frontend,
                "@roblox",
                std::string("@roblox/").append(std::string(environment.name)),
                environment.roblox
            ));

            deprecate(globals, environment.deprecations);
            restrict_sides(globals, environment.restrictions);
            unite_vectors(globals);
        }

        for (const auto &[package, declared_path, text] : environment.declarations) {
            const std::string path(declared_path);

            const auto loaded = frontend.loadDefinitionFile(
                globals,
                globals.globalScope,
                std::string_view(text.data(), text.size()),
                std::string(package),
                false
            );

            for (const auto &error : loaded.parseResult.errors) {
                reports.push_back(report({error.getLocation(), Luau::SyntaxError{error.what()}}, path, *this));
            }

            if (loaded.success) {
                name_library(*loaded.module, *globals.globalScope, path);
            }

            if (loaded.module) {
                for (const auto &error : loaded.module->errors) {
                    reports.push_back(report(error, path, *this));
                }
            }
        }

        if (environment.is_roblox) {
            const auto catalog = permit(globals, environment.classes);
            type_lookups(globals, catalog);

            reflections.emplace(
                std::string(environment.name),
                Reflection{catalog,
                    std::make_shared<const std::vector<std::string>>(
                        environment.palette.begin(),
                        environment.palette.end()
                    )}
            );
        }

        frontend.addEnvironment(std::string(environment.name))->builtinTypeNames = shared->builtinTypeNames;

        return reports;
    }

    void Program::plant(rust::Str environment, rust::Str tree, rust::Slice<const Instance> instances) {
        const auto scope = frontend.getEnvironmentScope(std::string(environment));

        trees.insert_or_assign(
            key(environment, tree),
            std::make_shared<Tree>(instances, *scope, *frontend.builtinTypes)
        );
    }

    void Program::insert(const Module &module, const std::shared_ptr<Source> &source) {
        const std::string name(module.name);
        const std::string label(module.label);

        Entry entry{std::string(module.path),
            label,
            {},
            {},
            module.tree.empty() ? nullptr : trees.at(key(module.environment, module.tree)),
            module.instance,
            module.runtime,
            {},
            {}};

        entry.configuration.mode = mode(module.mode);
        entry.configuration.typeErrors = module.has_type_errors;
        entry.configuration.enabledLint = {};

        for (const auto &lint : module.lints) {
            entry.configuration.enabledLint.enableWarning(Luau::LintWarning::parseName(std::string(lint).c_str()));
        }

        for (const auto &global : module.globals) {
            entry.globals.push_back(world->globals.emplace(global).first->c_str());
        }

        auto parsed = std::make_shared<Luau::SourceModule>(source->module);
        parsed->name = name;
        parsed->humanReadableName = label;
        parsed->type = module.is_script ? Luau::SourceCode::Script : Luau::SourceCode::Module;
        parsed->environmentName = std::string(module.environment);

        Luau::RequireTraceResult trace;
        auto import = module.imports.begin();

        for (const auto &call : source->calls) {
            while (import != module.imports.end() && import->argument < call.argument) {
                ++import;
            }

            const bool is_known = import != module.imports.end() && import->argument == call.argument;

            if (!is_known || import->module.empty()) {
                trace.exprs[call.expression] = {};
                continue;
            }

            const auto &argument = *call.expression->args.data[0];

            if (import->is_absent && argument.is<Luau::AstExprConstantString>()) {
                entry.absences.push_back(reject_side("This module", SERVER, argument.location, name));
            }

            const Luau::ModuleInfo target{std::string(import->module)};
            trace.exprs[call.expression->args.data[0]] = target;
            trace.exprs[call.expression] = target;
            trace.requireList.emplace_back(target.name, call.expression->location);
        }

        entries.insert_or_assign(name, std::move(entry));

        auto &node = frontend.sourceNodes[name];

        if (node) {
            invalidate(name);
            detach(*node);
        } else {
            node = std::make_shared<Luau::SourceNode>();
        }

        node->name = name;
        node->humanReadableName = label;
        node->requireLocations = trace.requireList;
        node->dirtySourceModule = false;

        for (const auto &[target, location] : trace.requireList) {
            node->requireSet.insert(target);
        }

        frontend.sourceModules[name] = std::move(parsed);
        frontend.requireTrace[name] = std::move(trace);
    }

    void Program::remove(rust::Str module) {
        const std::string name(module);

        if (const auto found = frontend.sourceNodes.find(name); found != frontend.sourceNodes.end()) {
            invalidate(name);
            detach(*found->second);
            frontend.sourceNodes.erase(found);
        }

        frontend.sourceModules.erase(name);
        frontend.requireTrace.erase(name);
        frontend.moduleResolver.eraseModule(name);
        entries.erase(name);
    }

    void Program::invalidate(const Luau::ModuleName &name) {
        frontend.traverseDependents(name, [](Luau::SourceNode &node) {
            return !std::exchange(node.dirtyModule, true);
        });
    }

    void Program::detach(Luau::SourceNode &node) {
        for (const auto &target : node.requireSet) {
            if (const auto found = frontend.sourceNodes.find(target); found != frontend.sourceNodes.end()) {
                found->second->dependents.erase(node.name);
            }
        }

        node.requireSet.clear();
    }

    void Program::check(rust::Slice<const rust::String> names, const Queue &queue, const Monitor &monitor) {
        frontend.options.cancellationToken = monitor.cancellation();
        frontend.moduleQueue.clear();

        for (const auto &name : names) {
            frontend.queueModuleCheck(std::string(name));
        }

        frontend.checkQueuedModules(
            {},
            [&](std::vector<std::function<void()>> tasks) { queue.push(std::move(tasks)); },
            [&](std::size_t completed, std::size_t total) {
                monitor.advance(completed, total);

                return !monitor.is_cancelled();
            }
        );
    }

    bool Program::is_outdated(rust::Str name) const {
        return frontend.isDirty(std::string(name));
    }

    rust::Vec<Report> Program::reports(rust::Slice<const rust::String> names) {
        rust::Vec<Report> reports;

        for (const auto &name : names) {
            const std::string module(name);
            const auto checked = frontend.isDirty(module) ? nullptr : frontend.moduleResolver.getModule(module);

            if (!checked) {
                continue;
            }

            const auto &own = entries.at(module);

            for (const auto &error : checked->errors) {
                const auto origin = entries.find(error.moduleName.empty() ? module : error.moduleName);

                if (origin == entries.end()) {
                    continue;
                }

                const auto &entry = origin->second;

                if (entry.configuration.typeErrors || Luau::get<Luau::SyntaxError>(error)) {
                    reports.push_back(report(error, entry.path, *this));
                }
            }

            if (own.configuration.typeErrors && checked->mode != Luau::Mode::NoCheck) {
                for (const auto *errors : {&own.absences, &own.misuses}) {
                    for (const auto &error : *errors) {
                        reports.push_back(report(error, own.path, *this));
                    }
                }
            }

            for (const auto &warning : checked->lintResult.warnings) {
                reports.push_back(report(warning, own.path));
            }
        }

        return reports;
    }

    std::shared_ptr<View> Program::view() const {
        std::vector<std::shared_ptr<Tree>> used;
        used.reserve(trees.size());

        for (const auto &[name, tree] : trees) {
            used.push_back(tree);
        }

        return std::make_shared<View>(world, reflections, std::move(used));
    }

    void Program::prune() {
        for (auto tree = trees.begin(); tree != trees.end();) {
            tree = tree->second.use_count() == 1 ? trees.erase(tree) : std::next(tree);
        }
    }

    std::optional<Luau::SourceCode> Program::readSource(const Luau::ModuleName &) {
        return std::nullopt;
    }

    std::string Program::getHumanReadableModuleName(const Luau::ModuleName &name) const {
        const auto found = entries.find(name);

        return found == entries.end() ? name : found->second.label;
    }

    const Luau::Config &Program::getConfig(const Luau::ModuleName &name, const Luau::TypeCheckLimits &) const {
        const auto found = entries.find(name);

        return found == entries.end() ? fallback : found->second.configuration;
    }
}
