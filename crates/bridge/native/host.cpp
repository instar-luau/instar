#include "host.hpp"

#include "Luau/Ast.h"
#include "Luau/RequireNavigator.h"
#include "frontend.hpp"
#include "instar-bridge/src/bridge.rs.h"

#include <algorithm>
#include <stdexcept>
#include <utility>

namespace instar::luau {
    namespace {
        class Navigation final : public Luau::Require::NavigationContext, public Luau::RequireNode {
        public:
            Navigation(const Context &context, Frontend &frontend, const Host &host, const Luau::ModuleInfo &requirer)
                : current(host.getHumanReadableModuleName(requirer.name)), context(context), host(host),
                  source(current), instance(host.instance(requirer.name)),
                  hierarchy(frontend.hierarchy(requirer.name)) {
                if (instance) {
                    current = *instance;
                }
            }

            NavigateResult resetToRequirer() override {
                if (hierarchy) {
                    return move(instance);
                }

                current = source;

                return NavigateResult::Success;
            }

            NavigateResult jumpToAlias(const std::string &) override {
                return NavigateResult::NotFound;
            }

            NavigateResult toAliasOverride(const std::string &name) override {
                if (hierarchy) {
                    return name == "game" ? move(hierarchy->global(InstanceQuery::Game, std::nullopt))
                                          : NavigateResult::NotFound;
                }

                rust::String destination;
                const Status status = context.alias(source, name, destination);

                return move(status, destination);
            }

            NavigateResult toParent() override {
                if (hierarchy) {
                    return move(hierarchy->resolve(current, InstanceQuery::Parent, {}));
                }

                rust::String destination;
                const Status status = context.parent(current, destination);

                return move(status, destination);
            }

            NavigateResult toChild(const std::string &name) override {
                if (hierarchy) {
                    return move(hierarchy->resolve(current, InstanceQuery::Child, name));
                }

                rust::String destination;
                const Status status = context.child(current, name, destination);

                return move(status, destination);
            }

            std::string getPathComponent() const override {
                return component;
            }

            std::unique_ptr<Luau::RequireNode> resolvePathToNode(const std::string &path) const override {
                auto navigation = std::make_unique<Navigation>(*this);
                Luau::Require::ErrorHandler errors;
                Luau::Require::Navigator navigator(*navigation, errors);

                const auto target = path == "." || path == ".." ? path + "/" : path;

                if (navigator.navigate(target) != Luau::Require::Navigator::Status::Success) {
                    return nullptr;
                }

                return navigation;
            }

            std::vector<std::unique_ptr<Luau::RequireNode>> getChildren() const override {
                std::vector<std::unique_ptr<Luau::RequireNode>> result;
                std::size_t budget = 4096;

                for (const auto &name : names()) {
                    if (name.rfind('.', 0) == 0) {
                        continue;
                    }

                    auto child = std::make_unique<Navigation>(*this);

                    if (child->toChild(name) == NavigateResult::Success && child->current != requirer() &&
                        child->is_requirable(budget)) {
                        child->component = name;
                        result.push_back(std::move(child));
                    }
                }

                return result;
            }

            std::string requirer() const {
                return instance ? *instance : source;
            }

            std::vector<std::string> names() const {
                if (hierarchy) {
                    return hierarchy->children(current);
                }

                std::vector<std::string> names;

                for (const auto &name : context.children(current)) {
                    names.emplace_back(name);
                }

                return names;
            }

            bool is_requirable(std::size_t &budget) const {
                if (budget == 0) {
                    return false;
                }

                --budget;

                if (const auto code = host.source(current); code && code->type == Luau::SourceCode::Module) {
                    return true;
                }

                for (const auto &name : names()) {
                    Navigation child(*this);

                    if (name.rfind('.', 0) != 0 && child.toChild(name) == NavigateResult::Success &&
                        child.is_requirable(budget)) {
                        return true;
                    }
                }

                return false;
            }

            std::vector<Luau::RequireAlias> getAvailableAliases() const override {
                std::vector<Luau::RequireAlias> aliases;

                if (hierarchy) {
                    aliases.emplace_back("game");
                    Navigation ancestor(*this);
                    Luau::Config configuration;

                    if (ancestor.resetToRequirer() == NavigateResult::Success) {
                        while (ancestor.toParent() == NavigateResult::Success) {
                            if (const auto text = ancestor.configuration()) {
                                Luau::extractLuauConfig(
                                    *text,
                                    configuration,
                                    Luau::ConfigOptions::AliasOptions{std::nullopt, false},
                                    {}
                                );
                            }
                        }
                    }

                    for (const auto &[name, alias] : configuration.aliases) {
                        if (name != "game") {
                            aliases.emplace_back(alias.originalCase);
                        }
                    }
                } else {
                    for (const auto &name : context.aliases(source)) {
                        aliases.emplace_back(std::string(name));
                    }
                }

                return aliases;
            }

            ConfigStatus getConfigStatus() const override {
                if (!hierarchy) {
                    return ConfigStatus::Absent;
                }

                const auto names = hierarchy->children(current);

                if (std::count(names.begin(), names.end(), ".config") > 1) {
                    return ConfigStatus::Ambiguous;
                }

                return configuration() ? ConfigStatus::PresentLuau : ConfigStatus::Absent;
            }

            ConfigBehavior getConfigBehavior() const override {
                return ConfigBehavior::GetConfig;
            }

            std::optional<std::string> getConfig() const override {
                return configuration();
            }

            std::string current;

        private:
            std::optional<std::string> configuration() const {
                const auto child = hierarchy->resolve(current, InstanceQuery::Child, ".config");
                const auto code = child ? host.source(*child) : std::nullopt;

                return code ? std::optional<std::string>{code->source} : std::nullopt;
            }

            NavigateResult move(Status status, const rust::String &destination) {
                switch (status) {
                case Status::Found:
                    current = std::string(destination);

                    return NavigateResult::Success;

                case Status::Missing:
                    return NavigateResult::NotFound;

                case Status::Ambiguous:
                    return NavigateResult::Ambiguous;
                }

                throw std::invalid_argument("Invalid Luau navigation status.");
            }

            NavigateResult move(std::optional<std::string> destination) {
                if (!destination) {
                    return NavigateResult::NotFound;
                }

                current = std::move(*destination);

                return NavigateResult::Success;
            }

            const Context &context;
            const Host &host;
            const std::string source;
            const std::optional<std::string> instance;
            const Instances *hierarchy = nullptr;
            std::string component;
        };

        class Suggestions final : public Luau::RequireSuggester {
        public:
            Suggestions(const Context &context, Frontend &frontend, const Host &host)
                : context(context), frontend(frontend), host(host) {}

        private:
            std::unique_ptr<Luau::RequireNode> getNode(const Luau::ModuleName &name) const override {
                return std::make_unique<Navigation>(context, frontend, host, Luau::ModuleInfo{name});
            }

            const Context &context;
            Frontend &frontend;
            const Host &host;
        };
    }

    Host::Host(const Context &context, const Flags &flags, Frontend &frontend)
        : callbacks(context), flags(flags), frontend(frontend) {
        requireSuggester = std::make_shared<Suggestions>(context, frontend, *this);
    }

    std::optional<Luau::SourceCode> Host::readSource(const Luau::ModuleName &name) {
        if (frontend.cancellation()->requested()) {
            throw std::runtime_error("Analysis interrupted.");
        }

        hierarchy = nullptr;

        return source(name);
    }

    std::optional<Luau::SourceCode> Host::source(const Luau::ModuleName &name) const {
        auto type = Luau::SourceCode::Module;
        std::string source_name = name;

        if (const auto found = mappings.find(name); found != mappings.end()) {
            if (!found->second.source) {
                return std::nullopt;
            }

            source_name = *found->second.source;
            type = found->second.type;
        }

        Text source = callbacks.source(source_name);

        if (!source.has_value) {
            return std::nullopt;
        }

        std::string text(source.value);
        std::size_t start = 0;

        if (text.compare(0, 3, "\xef\xbb\xbf") == 0) {
            text.replace(0, 3, "   ");
            start = 3;
        }

        if (text.compare(start, 2, "#!") == 0) {
            const auto length = std::min(text.find('\n', start), text.size()) - start;
            text.replace(start, length, length, ' ');
        }

        return Luau::SourceCode{std::move(text), type};
    }

    std::string Host::getHumanReadableModuleName(const Luau::ModuleName &name) const {
        const auto found = mappings.find(name);

        return found != mappings.end() && found->second.source ? *found->second.source : name;
    }

    std::optional<Luau::ModuleInfo>
    Host::resolveModule(const Luau::ModuleInfo *context, Luau::AstExpr *expression, const Luau::TypeCheckLimits &) {
        if (!context) {
            return std::nullopt;
        }

        if (const auto *literal = expression->as<Luau::AstExprConstantString>()) {
            Navigation navigation(callbacks, frontend, *this, *context);
            Luau::Require::ErrorHandler errors;
            Luau::Require::Navigator navigator(navigation, errors);

            if (navigator.navigate(std::string(literal->value.data, literal->value.size)) !=
                Luau::Require::Navigator::Status::Success) {
                return std::nullopt;
            }

            return Luau::ModuleInfo{
                frontend.hierarchy(context->name) ? navigation.current : filesystem(navigation.current)};
        }

        InstanceQuery query;
        std::string name;

        if (const auto *global = expression->as<Luau::AstExprGlobal>()) {
            if (global->name == "game") {
                query = InstanceQuery::Game;
            } else if (global->name == "workspace") {
                query = InstanceQuery::Workspace;
            } else if (global->name == "script") {
                query = InstanceQuery::Script;
            } else {
                return std::nullopt;
            }

            hierarchy = frontend.hierarchy(context->name);
            const auto destination = hierarchy ? hierarchy->global(query, resolve(context->name).script) : std::nullopt;

            return destination ? std::optional<Luau::ModuleInfo>{Luau::ModuleInfo{*destination}} : std::nullopt;
        } else if (const auto *index = expression->as<Luau::AstExprIndexName>()) {
            name = index->index.value;
            query = name == "Parent" ? InstanceQuery::Parent : InstanceQuery::Property;
        } else if (const auto *index = expression->as<Luau::AstExprIndexExpr>()) {
            const auto *literal = index->index->as<Luau::AstExprConstantString>();

            if (!literal) {
                return std::nullopt;
            }

            name.assign(literal->value.data, literal->value.size);
            query = name == "Parent" ? InstanceQuery::Parent : InstanceQuery::Property;
        } else if (const auto *call = expression->as<Luau::AstExprCall>(); call && call->self && call->args.size > 0) {
            const auto *method = call->func->as<Luau::AstExprIndexName>();
            const auto *literal = call->args.data[0]->as<Luau::AstExprConstantString>();

            if (!method || !literal) {
                return std::nullopt;
            }

            name.assign(literal->value.data, literal->value.size);

            if (method->index == "GetService" && call->args.size == 1) {
                query = InstanceQuery::Service;
            } else if (method->index == "FindFirstAncestor" && call->args.size == 1) {
                query = InstanceQuery::Ancestor;
            } else if ((method->index == "WaitForChild" || method->index == "FindFirstChild") && call->args.size <= 2) {
                query = InstanceQuery::Child;

                if (method->index == "FindFirstChild" && call->args.size == 2) {
                    const auto *recursive = call->args.data[1]->as<Luau::AstExprConstantBool>();

                    if (recursive && recursive->value) {
                        query = InstanceQuery::Descendant;
                    }
                }
            } else {
                return std::nullopt;
            }
        } else {
            return std::nullopt;
        }

        const auto destination = hierarchy ? hierarchy->resolve(context->name, query, name) : std::nullopt;

        return destination ? std::optional<Luau::ModuleInfo>{Luau::ModuleInfo{*destination}} : std::nullopt;
    }

    const Luau::Config &Host::getConfig(const Luau::ModuleName &name, const Luau::TypeCheckLimits &) const {
        return resolve(name).configuration;
    }

    std::optional<std::string> Host::getEnvironmentForModule(const Luau::ModuleName &name) const {
        const auto environment = resolve(name).environment;

        if (environment) {
            frontend.environment(*environment);
        }

        return environment;
    }

    Environment Host::environment(const std::string &name) const {
        return callbacks.environment(name);
    }

    const Instances *Host::instances(Luau::Frontend &native, const Luau::ModuleName &name) const {
        const auto &settings = resolve(name);

        if (!settings.hierarchy) {
            return nullptr;
        }

        const auto key = std::make_pair(settings.environment.value_or(""), *settings.hierarchy);
        auto found = hierarchies.find(key);

        if (found == hierarchies.end()) {
            const auto environment = getEnvironmentForModule(name);
            const auto base = environment ? native.getEnvironmentScope(*environment) : native.globals.globalScope;
            const auto &instances = load(*settings.hierarchy);

            found = hierarchies
                        .emplace(
                            key,
                            std::make_unique<Instances>(
                                *settings.hierarchy,
                                base,
                                rust::Slice<const Instance>{instances.data(), instances.size()},
                                native.builtinTypes
                            )
                        )
                        .first;
        }

        return found->second.get();
    }

    void Host::bind(Luau::Frontend &native, const Luau::ModuleName &name, const Luau::ScopePtr &scope) const {
        if (const auto *hierarchy = instances(native, name)) {
            hierarchy->bind(native.globals, scope, resolve(name).script);
        }
    }

    std::vector<std::string> Host::modules(const Luau::ModuleName &name) const {
        return resolve(name).modules;
    }

    std::vector<std::string> Host::require_paths(const Luau::ModuleInfo &requirer, const std::string &target) const {
        const auto &settings = resolve(requirer.name);

        if (!settings.hierarchy || !settings.script) {
            return {};
        }

        const auto &instances = load(*settings.hierarchy);

        const auto identity = [&](std::size_t index) {
            return encode(InstanceIdentity{*settings.hierarchy, index, std::nullopt});
        };

        const Navigation origin(callbacks, frontend, *this, requirer);

        const auto reaches = [&](const std::string &path, const std::string &destination) {
            Navigation navigation(origin);
            Luau::Require::ErrorHandler errors;
            Luau::Require::Navigator navigator(navigation, errors);

            return navigator.navigate(path) == Luau::Require::Navigator::Status::Success &&
                   navigation.current == destination;
        };

        std::vector<std::pair<std::string, std::string>> prefixes{{"@self", identity(*settings.script)}};
        std::string relative = ".";

        for (auto current = *settings.script; instances[current].has_parent;) {
            current = instances[current].parent;
            prefixes.emplace_back(relative, identity(current));
            relative = relative == "." ? ".." : relative.append("/..");
        }

        for (const auto &alias : origin.getAvailableAliases()) {
            Navigation navigation(origin);
            Luau::Require::ErrorHandler errors;
            Luau::Require::Navigator navigator(navigation, errors);
            auto prefix = "@" + alias.alias;

            if (navigator.navigate(prefix + "/") == Luau::Require::Navigator::Status::Success) {
                prefixes.emplace_back(std::move(prefix), navigation.current);
            }
        }

        std::vector<std::string> result;

        for (std::size_t destination = 0; destination < instances.size(); ++destination) {
            const auto &instance = instances[destination];

            if (instance.class_name != "ModuleScript" || !instance.module.has_value ||
                std::string(instance.module.value) != target) {
                continue;
            }

            std::unordered_map<std::string, std::string> suffixes;
            std::string suffix;

            for (auto current = destination;;) {
                suffixes.emplace(identity(current), suffix);

                if (!instances[current].has_parent) {
                    break;
                }

                std::string component(instances[current].name);
                suffix = suffix.empty() ? std::move(component) : component.append("/").append(suffix);
                current = instances[current].parent;
            }

            for (const auto &[prefix, ancestor] : prefixes) {
                const auto found = suffixes.find(ancestor);

                if (found == suffixes.end()) {
                    continue;
                }

                auto path = prefix;

                if (!found->second.empty()) {
                    path.append("/").append(found->second);
                }

                if (reaches(path, identity(destination))) {
                    result.push_back(std::move(path));
                }
            }
        }

        return result;
    }

    std::vector<std::string> Host::contexts(const Luau::ModuleName &name) const {
        auto result = modules(name);
        const auto identity = encode(FilesystemIdentity{name});

        if (mappings.count(identity) && std::find(result.begin(), result.end(), identity) == result.end()) {
            result.push_back(identity);
        }

        return result;
    }

    bool Host::is_instance(const Luau::ModuleName &name) const {
        const auto found = mappings.find(name);

        return found != mappings.end() && std::holds_alternative<InstanceIdentity>(found->second.identity);
    }

    std::optional<std::string> Host::instance(const Luau::ModuleName &name) const {
        const auto &settings = resolve(name);

        if (!settings.hierarchy || !settings.script) {
            return std::nullopt;
        }

        return encode(InstanceIdentity{*settings.hierarchy, *settings.script, std::nullopt});
    }

    void Host::invalidate(const Luau::ModuleName &name) {
        configurations.erase(name);
    }

    void Host::clear() {
        configurations.clear();
        hierarchies.clear();
        mappings.clear();
        models.clear();
        hierarchy = nullptr;
    }

    const Host::Settings &Host::resolve(const Luau::ModuleName &name) const {
        if (const auto found = configurations.find(name); found != configurations.end()) {
            return found->second;
        }

        if (const auto found = mappings.find(name); found != mappings.end()) {
            const auto mapping = found->second;

            if (!mapping.source) {
                static const Settings settings;

                return settings;
            }

            auto settings = resolve(*mapping.source);

            if (const auto *instance = std::get_if<InstanceIdentity>(&mapping.identity)) {
                if (std::find(settings.modules.begin(), settings.modules.end(), name) != settings.modules.end()) {
                    settings.hierarchy = instance->hierarchy;
                    settings.script = instance->script;
                }
            } else {
                settings.hierarchy.reset();
                settings.script.reset();
            }

            settings.modules = {name};

            return configurations.emplace(name, std::move(settings)).first->second;
        }

        Configuration configuration = callbacks.configuration(name);

        try {
            flags.require({configuration.flags.data(), configuration.flags.size()});
        } catch (const std::invalid_argument &error) {
            throw std::invalid_argument("Invalid Luau flag settings for `" + name + "`. " + error.what());
        }

        Settings settings;
        auto &native = settings.configuration;

        native.typeErrors = configuration.should_report_type_errors;

        native.parseOptions.allowDeclarationSyntax = true;

        switch (configuration.mode) {
        case Mode::NoCheck:
            native.mode = Luau::Mode::NoCheck;
            break;

        case Mode::NonStrict:
            native.mode = Luau::Mode::Nonstrict;
            break;

        case Mode::Strict:
            native.mode = Luau::Mode::Strict;
            break;

        default:
            throw std::invalid_argument("Invalid Luau checking mode.");
        }

        native.globals.reserve(configuration.globals.size());

        for (const rust::String &global : configuration.globals) {
            native.globals.emplace_back(std::string(global));
        }

        if (configuration.environment.has_value) {
            settings.environment = std::string(configuration.environment.value);
        }

        if (!configuration.locations.empty()) {
            const auto &first = configuration.locations[0];

            if (std::all_of(
                    configuration.locations.begin(),
                    configuration.locations.end(),
                    [&](const Location &location) { return location.hierarchy == first.hierarchy; }
                )) {
                settings.hierarchy = std::string(first.hierarchy);
            }

            if (configuration.locations.size() == 1 && first.has_script) {
                settings.script = first.script;
            }

            for (const Location &location : configuration.locations) {
                const auto &instances = load(std::string(location.hierarchy));

                if (!location.has_script) {
                    continue;
                }

                if (location.script >= instances.size()) {
                    throw std::invalid_argument("Script index is outside its instance hierarchy.");
                }

                auto identity =
                    encode(InstanceIdentity{std::string(location.hierarchy), location.script, std::nullopt});

                if (!mappings.at(identity).source) {
                    auto mapping = mappings.at(identity);
                    mapping.source = name;
                    std::get<InstanceIdentity>(mapping.identity).source = name;
                    identity = encode(mapping.identity);
                    mappings.insert_or_assign(identity, std::move(mapping));
                }

                if (std::find(settings.modules.begin(), settings.modules.end(), identity) == settings.modules.end()) {
                    settings.modules.push_back(std::move(identity));
                }
            }
        }

        if (settings.modules.empty()) {
            settings.modules.push_back(filesystem(name));
        }

        return configurations.emplace(name, std::move(settings)).first->second;
    }

    std::string Host::filesystem(const std::string &name) const {
        const FilesystemIdentity context{name};
        const auto identity = encode(context);
        mappings.try_emplace(identity, Mapping{context, name, Luau::SourceCode::Module});

        return identity;
    }

    const rust::Vec<Instance> &Host::load(const std::string &name) const {
        if (const auto found = models.find(name); found != models.end()) {
            return found->second;
        }

        auto instances = callbacks.hierarchy(name);

        for (size_t script = 0; script < instances.size(); ++script) {
            const auto &instance = instances[script];
            const InstanceIdentity context{name, script, std::nullopt};

            mappings.emplace(
                encode(context),
                Mapping{context,
                    instance.module.has_value && instance.class_name == "ModuleScript"
                        ? std::optional<std::string>{std::string(instance.module.value)}
                        : std::nullopt,
                    instance.class_name == "ModuleScript" ? Luau::SourceCode::Module : Luau::SourceCode::Script}
            );
        }

        return models.emplace(name, std::move(instances)).first->second;
    }
}
