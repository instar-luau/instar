#include "frontend.hpp"

#include "Luau/AstQuery.h"
#include "Luau/BuiltinDefinitions.h"
#include "Luau/Common.h"
#include "Luau/RequireTracer.h"
#include "Luau/TypePack.h"
#include "diagnostic.hpp"
#include "environment.hpp"
#include "exports.hpp"
#include "hover.hpp"
#include "index.hpp"
#include "instar-bridge/src/bridge.rs.h"
#include "query.hpp"
#include "types.hpp"

#include <algorithm>
#include <atomic>
#include <functional>
#include <future>
#include <set>
#include <stdexcept>
#include <thread>
#include <utility>
#include <vector>

LUAU_FASTFLAG(DebugLuauLogSolverToJson)

namespace instar::luau {
    namespace {
        struct CheckedModule {
            Luau::ModulePtr module;
            const Luau::SourceModule &source;
        };

        bool has_scalar_interface(Luau::Frontend &frontend, const std::string &identity) {
            if (frontend.isDirty(identity)) {
                return false;
            }

            const auto module = frontend.moduleResolver.getModule(identity);

            if (!module || !module->returnType || module->constraintGenerationDidNotComplete ||
                !module->declaredGlobals.empty() || !module->exportedTypeBindings.empty()) {
                return false;
            }

            const auto result = Luau::first(module->returnType);

            return result && Luau::get<Luau::PrimitiveType>(Luau::follow(*result));
        }

        class Calls final : public Luau::AstVisitor {
        public:
            Calls(
                const Luau::Module &module, const Host &host, const std::string &target, Luau::Position position,
                rust::Vec<SourceLocation> &result
            )
                : module(module), host(host), target(target), position(position), result(result) {}

            bool visit(Luau::AstExprCall *call) override {
                const auto *type = module.astTypes.find(call->func);
                const auto declaration = type ? definition(*type) : std::nullopt;

                if (declaration && declaration->location.begin == position &&
                    host.getHumanReadableModuleName(declaration->identity) == target) {
                    const auto *field = call->func->as<Luau::AstExprIndexName>();

                    result.push_back(
                        query::locate(host, module.name, field ? field->indexLocation : call->func->location)
                    );
                }

                return true;
            }

        private:
            const Luau::Module &module;
            const Host &host;
            const std::string &target;
            Luau::Position position;
            rust::Vec<SourceLocation> &result;
        };

        class Checking {
        public:
            explicit Checking(Luau::Frontend &frontend)
                : frontend(frontend), prepare(frontend.prepareModuleScope), pending(frontend.moduleQueue) {
                frontend.prepareModuleScope = [this](const Luau::ModuleName &name, const Luau::ScopePtr &scope, bool) {
                    for (const auto &[symbol, binding] : std::as_const(scopes).at(name)->bindings) {
                        scope->bindings.insert_or_assign(symbol, binding);
                    }
                };
            }

            ~Checking() {
                frontend.prepareModuleScope = std::move(prepare);
            }

            Checking(const Checking &) = delete;
            Checking &operator=(const Checking &) = delete;

            void execute(std::vector<std::function<void()>> tasks) {
                while (!pending.empty()) {
                    auto name = std::move(pending.back());
                    pending.pop_back();

                    if (scopes.count(name) || !frontend.isDirty(name)) {
                        continue;
                    }

                    const auto source = frontend.sourceNodes.find(name);

                    if (source == frontend.sourceNodes.end()) {
                        continue;
                    }

                    auto scope = std::make_shared<Luau::Scope>(nullptr);
                    prepare(name, scope, false);
                    scopes.emplace(name, std::move(scope));
                    pending.insert(pending.end(), source->second->requireSet.begin(), source->second->requireSet.end());
                }

                const auto count =
                    !FFlag::DebugLuauLogSolverToJson
                        ? std::min<std::size_t>(tasks.size(), std::max(1u, std::thread::hardware_concurrency()))
                        : 1;

                std::atomic<std::size_t> next{0};

                auto perform = [&] {
                    while (true) {
                        const auto position = next.fetch_add(1, std::memory_order_relaxed);

                        if (position >= tasks.size()) {
                            return;
                        }

                        tasks[position]();
                    }
                };

                std::vector<std::future<void>> workers;
                workers.reserve(count);

                for (std::size_t index = 1; index < count; ++index) {
                    workers.push_back(std::async(std::launch::async, perform));
                }

                perform();

                for (auto &worker : workers) {
                    worker.get();
                }
            }

            const std::unordered_map<std::string, Luau::ScopePtr> &modules() const {
                return scopes;
            }

        private:
            Luau::Frontend &frontend;
            decltype(Luau::Frontend::prepareModuleScope) prepare;
            std::vector<std::string> pending;
            std::unordered_map<std::string, Luau::ScopePtr> scopes;
        };

        CheckedModule checked_module(Luau::Frontend &frontend, const std::string &name) {
            const auto module = frontend.moduleResolver.getModule(name);
            const auto *source = frontend.getSourceModule(name);

            return {module, *source};
        }
    }

    const std::string &Frontend::semantic_text(const std::string &name) {
        auto module = host.getHumanReadableModuleName(name);

        if (module != text_module) {
            auto text = host.readSource(name);

            if (!text) {
                throw std::runtime_error("Source is unavailable for the semantic query.");
            }

            text_source = std::move(text->source);
            text_module = std::move(module);
        }

        return text_source;
    }

    Frontend::Frontend(const Context &context, rust::Slice<const Flag> settings, const Luau::FrontendOptions &options)
        : callbacks(context), flags(settings), host(context, flags, *this), options(options) {
        initialize();
    }

    Frontend::~Frontend() = default;

    rust::Vec<Diagnostic> Frontend::check(rust::Str module) {
        std::vector<std::string> names;

        return analyze(module, names, true);
    }

    rust::Vec<Diagnostic> Frontend::analyze(rust::Str module, std::vector<std::string> &names, bool should_diagnose) {
        try {
            names = host.modules(std::string(module));

            if (options.cancellationToken->requested()) {
                frontend->moduleQueue.clear();
                throw Interrupted();
            }

            if (!should_diagnose &&
                std::none_of(names.begin(), names.end(), [&](const auto &name) { return frontend->isDirty(name); })) {
                return {};
            }

            frontend->queueModuleCheck(names);
            bool is_interrupted = false;

            Checking checking(*frontend);

            const auto checked_names = frontend->checkQueuedModules(
                {},
                [&](std::vector<std::function<void()>> tasks) { checking.execute(std::move(tasks)); },
                [&](std::size_t completed, std::size_t total) {
                    is_interrupted = !callbacks.advance(completed, total);
                    return !is_interrupted;
                }
            );

            for (const auto &[name, scope] : checking.modules()) {
                if (const auto checked = frontend->moduleResolver.getModule(name)) {
                    attribute(*checked);
                }
            }

            if (is_interrupted || options.cancellationToken->requested()) {
                throw Interrupted();
            }

            for (const std::string &checked_name : checked_names) {
                if (!callbacks.progress(host.getHumanReadableModuleName(checked_name), true)) {
                    throw Interrupted();
                }
            }

            if (!should_diagnose) {
                return {};
            }

            rust::Vec<Diagnostic> diagnostics;

            for (const std::string &name : names) {
                const auto result = frontend->getCheckResult(name, true);

                if (!result) {
                    throw std::runtime_error(
                        "Analysis result is unavailable for module `" + host.getHumanReadableModuleName(name) + "`."
                    );
                }

                if (!result->timeoutHits.empty()) {
                    throw std::runtime_error(
                        "Analysis timed out for `" + host.getHumanReadableModuleName(result->timeoutHits.front()) + "`."
                    );
                }

                for (const Luau::TypeError &error : result->errors) {
                    if (host.getConfig(error.moduleName, {}).typeErrors || Luau::get<Luau::SyntaxError>(error)) {
                        diagnostics.push_back(diagnose(error, host));
                    }
                }
            }

            return diagnostics;
        } catch (const DeclarationFailure &failure) {
            return failure.diagnostics;
        } catch (const Interrupted &) {
            throw;
        } catch (...) {
            clear();
            throw;
        }
    }

    void Frontend::queue(rust::Str module) {
        try {
            frontend->queueModuleCheck(host.modules(std::string(module)));
        } catch (...) {
            clear();
            throw;
        }
    }

    std::size_t Frontend::checks() const {
        return frontend->stats.filesStrict + frontend->stats.filesNonstrict;
    }

    void Frontend::invalidate(rust::Str module) {
        const std::string name(module);

        for (const std::string &identity : host.contexts(name)) {
            dirty(identity);
        }

        dirty(name);
    }

    void Frontend::refresh() {
        frontend->moduleQueue.clear();
        std::vector<std::string> changed;

        for (const auto &[name, previous] : frontend->requireTrace) {
            if (previous.exprs.size() == 0 || frontend->sourceNodes.at(name)->hasDirtySourceModule()) {
                continue;
            }

            const auto *source = frontend->getSourceModule(name);

            if (!source || !source->root) {
                continue;
            }

            const auto current = Luau::traceRequires(&host, source->root, name, {});

            if (current.requireList != previous.requireList) {
                changed.push_back(name);
            }
        }

        for (const auto &name : changed) {
            dirty(name);
        }
    }

    void Frontend::clear() {
        initialize();
        environments.clear();
        host.clear();
        indexes.clear();
        keys.clear();
        text_module.clear();
        text_source.clear();
    }

    void Frontend::environment(const std::string &name) {
        auto found = environments.find(name);

        if (found == environments.end()) {
            auto diagnostics = instar::luau::prepare(*frontend, name, host.environment(name));
            found = environments.emplace(name, std::move(diagnostics)).first;
        }

        if (!found->second.empty()) {
            throw DeclarationFailure{found->second};
        }
    }

    const Instances *Frontend::hierarchy(const std::string &name) {
        return host.instances(*frontend, name);
    }

    rust::Vec<NativeHover> Frontend::hover(rust::Str module, std::uint32_t line, std::uint32_t column) {
        rust::Vec<NativeHover> result;
        PresentationBudget budget{options.cancellationToken};

        auto names = prepare(module);
        std::sort(names.begin(), names.end());

        for (const auto &name : names) {
            const auto [checked, source] = checked_module(*frontend, name);
            const auto &text = semantic_text(name);

            for (auto &value : query::hover(
                     *frontend,
                     host,
                     {*checked, source, text},
                     lookup(*checked, source, {line, column}, false),
                     {line, column},
                     budget
                 )) {
                result.push_back(std::move(value));
            }
        }

        budget.check();

        return result;
    }

    rust::Vec<NativeCompletion>
    Frontend::completion(rust::Str module, std::uint32_t line, std::uint32_t column, bool should_defer) {
        return complete(module, line, column, std::nullopt, should_defer);
    }

    rust::Vec<NativeCompletion>
    Frontend::completion_detail(rust::Str module, std::uint32_t line, std::uint32_t column, std::size_t index) {
        return complete(module, line, column, index, false);
    }

    rust::Vec<NativeSignature> Frontend::signatures(rust::Str module, std::uint32_t line, std::uint32_t column) {
        rust::Vec<NativeSignature> result;
        PresentationBudget budget{options.cancellationToken};

        auto names = prepare(module);
        std::sort(names.begin(), names.end());

        for (const auto &name : names) {
            const auto [checked, source] = checked_module(*frontend, name);
            const auto &text = semantic_text(name);

            for (auto &value : query::signatures(*frontend, host, {*checked, source, text}, {line, column}, budget)) {
                result.push_back(std::move(value));
            }
        }

        budget.check();

        return result;
    }

    rust::Vec<SourceLocation>
    Frontend::definitions(rust::Str module, std::uint32_t line, std::uint32_t column, bool should_resolve_types) {
        rust::Vec<SourceLocation> result;

        for (const auto &name : prepare(module)) {
            const auto [checked, source] = checked_module(*frontend, name);
            const auto &text = semantic_text(name);

            for (auto &value : query::definitions(
                     *frontend,
                     host,
                     {*checked, source, text},
                     lookup(*checked, source, {line, column}, should_resolve_types),
                     {line, column},
                     should_resolve_types
                 )) {
                result.push_back(std::move(value));
            }
        }

        return result;
    }

    std::optional<Declaration> Frontend::lookup(
        const Luau::Module &module, const Luau::SourceModule &source, Luau::Position position, bool should_resolve_types
    ) {
        const auto ancestry = Luau::findAstAncestryOfPosition(source, position, true);

        if (!ancestry.empty()) {
            const auto *node = ancestry.back();

            if (const auto *local = node->as<Luau::AstExprLocal>(); local && local->location.contains(position)) {
                if (should_resolve_types) {
                    return std::nullopt;
                }

                return Declaration{module.name, local->local->location};
            }

            if (const auto *field = node->as<Luau::AstExprIndexName>();
                field && field->indexLocation.contains(position)) {
                if (!should_resolve_types) {
                    if (const auto *owner = module.astTypes.find(field->expr)) {
                        return property_declaration(*owner, field->index.value);
                    }
                }

                return std::nullopt;
            }

            if (auto *reference = ancestry.back()->as<Luau::AstTypeReference>();
                reference && reference->prefix && reference->nameLocation.contains(position)) {
                return annotation_declaration(*frontend, module, reference);
            }
        }

        const auto *entry = at(indexed(module.name).entries, position);

        if (entry && (!should_resolve_types || entry->is_type_namespace)) {
            return entry->declaration;
        }

        return std::nullopt;
    }

    rust::Vec<Occurrence>
    Frontend::occurrences(rust::Str module, std::uint32_t line, std::uint32_t column, bool include_related) {
        rust::Vec<Occurrence> result;
        const std::string source(module);
        const auto names = host.contexts(source);
        std::vector<Entry> targets;

        for (const auto &name : names) {
            if (options.cancellationToken->requested()) {
                throw Interrupted();
            }

            const auto &entries = indexed(name).entries;

            if (host.getHumanReadableModuleName(name) != source) {
                continue;
            }

            for (const auto &entry : entries) {
                if (entry.location.containsClosed({line, column})) {
                    if (include_related) {
                        targets.push_back(entry);
                    } else {
                        result.push_back(query::occurrence(host, name, entry));
                    }
                }
            }
        }

        if (targets.empty()) {
            return result;
        }

        for (const auto &name : names) {
            if (options.cancellationToken->requested()) {
                throw Interrupted();
            }

            if (host.getHumanReadableModuleName(name) != source) {
                continue;
            }

            for (const auto &entry : indexed(name).entries) {
                if (std::any_of(targets.begin(), targets.end(), [&](const Entry &target) {
                        return entry.is_type_namespace == target.is_type_namespace &&
                               entry.declaration.location == target.declaration.location &&
                               entry.declaration.identity == target.declaration.identity;
                    })) {
                    result.push_back(query::occurrence(host, name, entry));
                }
            }
        }

        return result;
    }

    std::set<std::string> Frontend::dependents(
        rust::Slice<const rust::String> candidates, const std::set<std::string> &roots,
        const std::vector<std::string_view> &properties
    ) {
        std::set<std::string> selected;

        if (roots.size() == 1) {
            const auto module = host.getHumanReadableModuleName(*roots.begin());
            const auto contexts = host.contexts(module);

            if (!contexts.empty() && std::all_of(contexts.begin(), contexts.end(), [&](const auto &identity) {
                    return has_scalar_interface(*frontend, identity);
                })) {
                if (std::any_of(candidates.begin(), candidates.end(), [&](const auto &candidate) {
                        return std::string_view(candidate.data(), candidate.size()) == module;
                    })) {
                    selected.insert(module);
                }

                return selected;
            }
        }

        for (const auto &candidate : candidates) {
            const auto [module, inserted] = selected.emplace(std::string(candidate));

            if (inserted) {
                trace(*module, nullptr);
            }
        }

        std::set<std::string> visited;
        std::set<std::string> reachable;

        for (const auto &root : roots) {
            if (!frontend->sourceNodes.count(root)) {
                return selected;
            }

            for (const auto &identity : host.contexts(host.getHumanReadableModuleName(root))) {
                frontend->traverseDependents(identity, [&](const Luau::SourceNode &node) {
                    if (!visited.insert(node.name).second) {
                        return false;
                    }

                    auto module = host.getHumanReadableModuleName(node.name);

                    if (!selected.count(module)) {
                        return true;
                    }

                    const auto *source = frontend->getSourceModule(node.name);

                    if (!properties.empty() && source && source->root && source->parseErrors.empty()) {
                        auto found = keys.find(node.name);

                        if (found == keys.end()) {
                            found = keys.emplace(node.name, property_names(*source)).first;
                        }

                        if (std::none_of(properties.begin(), properties.end(), [&](auto property) {
                                return found->second.count(property);
                            })) {
                            return true;
                        }
                    }

                    reachable.insert(std::move(module));
                    return true;
                });
            }
        }

        return reachable;
    }

    rust::Vec<SourceLocation> Frontend::callers(
        rust::Slice<const rust::String> candidates, rust::Str module, std::uint32_t line, std::uint32_t column
    ) {
        const std::string target(module);
        const auto roots = prepare(module);
        rust::Vec<SourceLocation> result;

        for (const auto &dependent : dependents(candidates, {roots.begin(), roots.end()}, {})) {
            for (const auto &identity : host.contexts(dependent)) {
                prepare(identity);
                const auto [checked, source] = checked_module(*frontend, identity);
                Calls calls(*checked, host, target, {line, column}, result);
                source.root->visit(&calls);
            }
        }

        return result;
    }

    rust::Vec<Occurrence>
    Frontend::references(rust::Slice<const rust::String> candidates, rust::Slice<const Occurrence> declarations) {
        std::set<std::string> roots;
        std::vector<std::string_view> properties;

        for (const auto &target : declarations) {
            roots.emplace(std::string(target.declaration.identity));
            const auto &entries = indexed(std::string(target.location.identity)).entries;
            const auto &start = target.location.range.start;
            const auto *entry = at(entries, {start.line, start.column});

            if (entry && entry->kind == BindingKind::Property) {
                properties.emplace_back(entry->name);
            }
        }

        if (properties.size() != declarations.size()) {
            properties.clear();
        }

        rust::Vec<Occurrence> result;

        for (const auto &module : dependents(candidates, roots, properties)) {
            for (const auto &name : host.contexts(module)) {
                if (options.cancellationToken->requested()) {
                    throw Interrupted();
                }

                const auto &entries = indexed(name).entries;

                for (const auto &target : declarations) {
                    const auto &range = target.declaration.range;
                    const std::string module_name(target.declaration.module);

                    const Luau::Location location{{range.start.line, range.start.column},
                        {range.end.line, range.end.column}};

                    for (const auto &entry : entries) {
                        if (entry.is_type_namespace == target.is_type_namespace &&
                            entry.declaration.location == location &&
                            host.getHumanReadableModuleName(entry.declaration.identity) == module_name) {
                            result.push_back(query::occurrence(host, name, entry));
                        }
                    }
                }
            }
        }

        return result;
    }

    rust::Vec<Highlight> Frontend::highlights(rust::Str module) {
        rust::Vec<Highlight> result;

        for (const auto &name : host.contexts(std::string(module))) {
            if (options.cancellationToken->requested()) {
                throw Interrupted();
            }

            const auto &symbols = indexed(name);
            result.reserve(result.size() + symbols.entries.size() + symbols.builtins.size());

            for (const auto &entry : symbols.entries) {
                if (entry.role != OccurrenceRole::Read || entry.is_type_namespace) {
                    result.push_back({query::range(entry.location), entry.role, entry.is_type_namespace, false, false});
                }
            }

            for (const auto &builtin : symbols.builtins) {
                result.push_back(
                    {query::range(builtin.location), OccurrenceRole::Read, false, true, builtin.is_library}
                );
            }
        }

        return result;
    }

    const Index &Frontend::indexed(const std::string &name) {
        auto found = indexes.find(name);

        if (found == indexes.end()) {
            prepare(name);

            const auto [checked, source] = checked_module(*frontend, name);
            found = indexes.try_emplace(name, *frontend, *checked, source).first;
        }

        return found->second;
    }

    rust::Vec<Occurrence> Frontend::rename(
        rust::Str module, std::uint32_t line, std::uint32_t column, rust::Str replacement,
        rust::Slice<const rust::String> candidates
    ) {
        const std::string name(replacement);
        query::validate_identifier(name);
        std::optional<Entry> target;

        for (const auto &identity : host.contexts(std::string(module))) {
            const auto &symbols = indexed(identity);
            auto entry = query::target(symbols, semantic_text(identity), {line, column});

            if (target) {
                const auto &previous = *target;

                if (previous.kind != entry.kind || previous.name != entry.name ||
                    previous.is_type_namespace != entry.is_type_namespace) {
                    throw std::invalid_argument("Rename target differs between module contexts.");
                }

                if (host.getHumanReadableModuleName(previous.declaration.identity) !=
                        host.getHumanReadableModuleName(entry.declaration.identity) ||
                    previous.declaration.location != entry.declaration.location) {
                    throw std::invalid_argument("Rename declaration differs between module contexts.");
                }
            }

            target = std::move(entry);
        }

        rust::Vec<Occurrence> result;

        if (!target) {
            return result;
        }

        const auto root = host.getHumanReadableModuleName(target->declaration.identity);
        std::vector<std::string_view> properties;

        if (target->kind == BindingKind::Property) {
            properties = {target->name, name};
        }

        auto sources = dependents(candidates, {target->declaration.identity}, properties);
        sources.emplace(std::string(module));
        sources.insert(root);
        bool declared = false;

        for (const auto &source : sources) {
            for (const auto &identity : host.contexts(source)) {
                const auto &symbols = indexed(identity);
                const auto [checked, syntax] = checked_module(*frontend, identity);
                const auto &text = semantic_text(identity);
                bool has_declaration = false;

                for (auto &value :
                    query::rename(symbols, host, {*checked, syntax, text}, name, *target, has_declaration)) {
                    result.push_back(std::move(value));
                }

                if (source == root && !has_declaration) {
                    throw std::invalid_argument("Native rename validation requires an editable source declaration.");
                }

                declared = declared || has_declaration;
            }
        }

        if (!declared) {
            throw std::invalid_argument("Native rename validation requires an editable source declaration.");
        }

        return result;
    }

    rust::Vec<NativeHint> Frontend::hints_range(rust::Str module, Position start, Position end, bool is_expanded) {
        rust::Vec<NativeHint> result;
        PresentationBudget budget{options.cancellationToken};

        auto names = prepare(module);
        std::sort(names.begin(), names.end());

        for (const auto &name : names) {
            const auto [checked, source] = checked_module(*frontend, name);

            for (auto &value : query::hints(
                     *frontend,
                     host,
                     *checked,
                     source,
                     budget,
                     is_expanded,
                     {start.line, start.column},
                     {end.line, end.column}
                 )) {
                result.push_back(std::move(value));
            }
        }

        budget.check();

        return result;
    }

    rust::Vec<NativeHint> Frontend::hint_subjects(rust::Slice<const HintSelector> selectors) {
        rust::Vec<NativeHint> result;
        PresentationBudget budget{options.cancellationToken};

        for (const auto &selector : selectors) {
            budget.check();
            const std::string identity(selector.identity);

            for (const auto &name : prepare(identity)) {
                if (name != identity) {
                    continue;
                }

                const auto [checked, source] = checked_module(*frontend, name);
                const Luau::Position position{selector.position.line, selector.position.column};

                for (auto &value :
                    query::hints(*frontend, host, *checked, source, budget, true, position, position, selector.kind)) {
                    result.push_back(std::move(value));
                }
            }
        }

        budget.check();

        return result;
    }

    rust::Vec<Import> Frontend::imports(rust::Str module) {
        rust::Vec<Import> result;
        trace(std::string(module), &result);

        return result;
    }

    void Frontend::trace(const std::string &module, rust::Vec<Import> *imports) {
        try {
            if (options.cancellationToken->requested()) {
                throw Interrupted();
            }

            for (const auto &name : host.contexts(module)) {
                const auto node = frontend->sourceNodes.find(name);

                if (!imports && node != frontend->sourceNodes.end() && !node->second->hasDirtySourceModule()) {
                    continue;
                }

                if (options.cancellationToken->requested() ||
                    !callbacks.progress(host.getHumanReadableModuleName(name), false)) {
                    throw Interrupted();
                }

                frontend->parseModules({name});
                const auto *source = frontend->getSourceModule(name);

                if (!source) {
                    throw std::runtime_error("Source is unavailable for import resolution.");
                }

                if (const auto trace = frontend->requireTrace.find(name);
                    imports && trace != frontend->requireTrace.end()) {
                    for (auto &value : query::imports(host, name, trace->second)) {
                        imports->push_back(std::move(value));
                    }
                }

                if (options.cancellationToken->requested() ||
                    !callbacks.progress(host.getHumanReadableModuleName(name), true)) {
                    throw Interrupted();
                }
            }
        } catch (const Interrupted &) {
            throw;
        } catch (const DeclarationFailure &failure) {
            const auto message =
                failure.diagnostics.empty() ? "Import resolution failed." : std::string(failure.diagnostics[0].message);

            clear();
            throw std::runtime_error(message);
        } catch (...) {
            clear();
            throw;
        }
    }

    rust::String Frontend::require_path(rust::Str module, rust::Str target) {
        std::optional<std::vector<std::string>> shared;

        for (const auto &name : host.modules(std::string(module))) {
            auto paths = host.require_paths(Luau::ModuleInfo{name}, std::string(target));

            if (shared) {
                shared->erase(
                    std::remove_if(
                        shared->begin(),
                        shared->end(),
                        [&](const std::string &path) {
                            return std::find(paths.begin(), paths.end(), path) == paths.end();
                        }
                    ),
                    shared->end()
                );
            } else {
                shared = std::move(paths);
            }
        }

        if (!shared || shared->empty()) {
            return {};
        }

        return *std::min_element(shared->begin(), shared->end(), [](const std::string &left, const std::string &right) {
            return std::make_pair(left.size(), left) < std::make_pair(right.size(), right);
        });
    }

    Exports Frontend::exports(rust::Str module) {
        PresentationBudget budget{options.cancellationToken};
        const auto names = prepare(module, false);

        return instar::luau::exports(*frontend, host, names, budget);
    }

    std::shared_ptr<Luau::FrontendCancellationToken> Frontend::cancellation() const {
        return options.cancellationToken;
    }

    void Frontend::initialize() {
        auto initialization = options;
        initialization.cancellationToken.reset();
        auto initialized = std::make_unique<Luau::Frontend>(Luau::SolverMode::New, &host, &host, initialization);
        Luau::registerBuiltinGlobals(*initialized, initialized->globals);
        Luau::freeze(initialized->globals.globalTypes);
        initialized->options = options;

        initialized->prepareModuleScope = [this](const Luau::ModuleName &name, const Luau::ScopePtr &scope, bool) {
            if (!callbacks.progress(host.getHumanReadableModuleName(name), false)) {
                throw Interrupted();
            }

            host.bind(*frontend, name, scope);
        };

        frontend = std::move(initialized);
    }

    void Frontend::dirty(const std::string &name) {
        if (name == text_module) {
            text_module.clear();
        }

        std::vector<std::string> changed;
        frontend->markDirty(name, &changed);
        host.invalidate(name);
        keys.erase(name);

        for (const auto &identity : changed) {
            indexes.erase(identity);
        }
    }

    std::vector<std::string> Frontend::prepare(rust::Str module, bool needs_internal_types) {
        if (needs_internal_types && !options.retainFullTypeGraphs) {
            throw std::runtime_error("Semantic queries require retained full type graphs.");
        }

        std::vector<std::string> names;
        const auto diagnostics = analyze(module, names, false);

        if (!diagnostics.empty()) {
            throw std::runtime_error(std::string(diagnostics[0].message));
        }

        for (const auto &name : names) {
            const auto checked = frontend->moduleResolver.getModule(name);
            const auto *source = frontend->getSourceModule(name);

            if (!checked || !source || !source->root || frontend->isDirty(name)) {
                throw std::runtime_error("Module is unavailable for the semantic query.");
            }

            if (checked->cancelled || options.cancellationToken->requested()) {
                throw Interrupted();
            }

            if (checked->timeout) {
                throw std::runtime_error("Semantic analysis timed out.");
            }
        }

        return names;
    }

    rust::Vec<NativeCompletion> Frontend::complete(
        rust::Str module, std::uint32_t line, std::uint32_t column, std::optional<std::size_t> selected,
        bool should_defer
    ) {
        rust::Vec<NativeCompletion> result;
        PresentationBudget budget{options.cancellationToken};
        std::size_t candidate_index = 0;
        std::vector<CompletionType> types;

        auto names = prepare(module);
        std::sort(names.begin(), names.end());

        for (const auto &name : names) {
            const auto [checked, source] = checked_module(*frontend, name);
            const auto &text = semantic_text(name);

            auto candidates = query::completion(
                *frontend,
                host,
                {*checked, source, text},
                {line, column},
                budget,
                names.size() > 1 && !selected ? &types : nullptr,
                candidate_index,
                selected,
                should_defer
            );

            if (result.empty()) {
                result = std::move(candidates);
            } else {
                for (auto &value : candidates) {
                    result.push_back(std::move(value));
                }
            }
        }

        budget.check();

        return result;
    }

    std::unique_ptr<Frontend> create(const Context &host, bool should_retain_types) {
        const auto flags = host.flags();
        Luau::FrontendOptions options;
        options.retainFullTypeGraphs = should_retain_types;
        options.cancellationToken = std::make_shared<Luau::FrontendCancellationToken>();
        options.cancellationToken->cancelled.store(false);

        return std::make_unique<Frontend>(host, rust::Slice<const Flag>{flags.data(), flags.size()}, options);
    }
}
