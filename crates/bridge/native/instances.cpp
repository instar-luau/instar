#include "instances.hpp"

#include "Luau/BuiltinDefinitions.h"
#include "Luau/Type.h"
#include "Luau/TypeUtils.h"
#include "identity.hpp"
#include "instar-bridge/src/bridge.rs.h"

#include <memory>
#include <stdexcept>
#include <utility>

namespace instar::luau {
    struct InstanceNode final : Luau::ClassUserData {
        std::string name;
        std::string identity;
        Luau::TypeId base;
        Instances *owner;
        size_t index;
        mutable Luau::TypeId type = nullptr;
        const InstanceNode *parent = nullptr;
        std::vector<const InstanceNode *> children;

        Luau::TypeId resolved() const {
            Luau::TypeId value;

            {
                std::lock_guard<std::mutex> lock(owner->mutex);
                value = owner->reference(*this);
            }

            return Luau::follow(value);
        }

        void descendants(std::string_view target, std::vector<const InstanceNode *> &found) const {
            const auto previous = found.size();

            for (const auto *child : children) {
                if (child->name == target) {
                    found.push_back(child);
                }
            }

            if (previous == found.size()) {
                for (const auto *child : children) {
                    child->descendants(target, found);
                }
            }
        }

        const InstanceNode *lookup(InstanceQuery query, std::string_view target) const {
            if (query == InstanceQuery::Parent) {
                return parent;
            }

            if (query == InstanceQuery::Ancestor) {
                for (auto *current = parent; current; current = current->parent) {
                    if (current->name == target) {
                        return current;
                    }
                }

                return nullptr;
            }

            if (query == InstanceQuery::Descendant) {
                std::vector<const InstanceNode *> found;
                descendants(target, found);

                return found.size() == 1 ? found.front() : nullptr;
            }

            const InstanceNode *result = nullptr;

            for (const auto *child : children) {
                const auto &value = query == InstanceQuery::Service ? child->class_name() : child->name;

                if (value == target) {
                    if (result) {
                        return nullptr;
                    }

                    result = child;
                }
            }

            return result;
        }

        const std::string &class_name() const {
            return Luau::get<Luau::ExternType>(base)->name;
        }

        std::vector<std::string> names() const {
            std::vector<std::string> result;
            result.reserve(children.size());

            for (const auto *child : children) {
                result.push_back(child->name);
            }

            return result;
        }
    };

    namespace {
        bool has_property(Luau::TypeId type, const std::string &name) {
            return Luau::lookupExternTypeProp(Luau::get<Luau::ExternType>(type), name) ||
                   Luau::hasTag(type, "instar.property." + name);
        }

        const InstanceNode *metadata(const Luau::ExternType &type) {
            return dynamic_cast<const InstanceNode *>(type.userData.get());
        }
    }

    Instances::Instances(
        const std::string &hierarchy, const Luau::ScopePtr &scope, rust::Slice<const Instance> instances,
        Luau::NotNull<Luau::BuiltinTypes> builtins
    )
        : nil(builtins->nilType) {
        const auto instance = scope->lookupType("Instance");
        const auto *base_instance = instance ? Luau::get<Luau::ExternType>(Luau::follow(instance->type)) : nullptr;
        nodes.reserve(instances.size());
        identities.reserve(instances.size());

        for (size_t index = 0; index < instances.size(); ++index) {
            const auto &node = instances[index];

            if ((index == 0 && node.has_parent) || (index != 0 && (!node.has_parent || node.parent >= index))) {
                throw std::invalid_argument("Instance hierarchy must contain one root with parents before children.");
            }

            const auto declared = scope->lookupType(std::string(node.class_name));
            const auto base = declared ? Luau::follow(declared->type) : nullptr;
            const auto *external = base ? Luau::get<Luau::ExternType>(base) : nullptr;

            if (!external || !base_instance || !Luau::isSubclass(external, base_instance)) {
                throw std::invalid_argument(
                    "Instance class `" + std::string(node.class_name) +
                    "` has no supported `Instance` subclass declaration."
                );
            }

            auto data = std::make_shared<InstanceNode>();
            data->name = std::string(node.name);
            data->base = base;
            data->owner = this;
            data->index = index;
            data->identity = encode(InstanceIdentity{hierarchy, index, std::nullopt});

            if (node.has_parent) {
                data->parent = nodes[node.parent].get();
                nodes[node.parent]->children.push_back(data.get());
            }

            identities.emplace(data->identity, data.get());
            nodes.push_back(std::move(data));
        }
    }

    Luau::TypeId Instances::reference(const InstanceNode &node) {
        if (!node.type) {
            auto resolve = [this, index = node.index](Luau::LazyType &lazy) {
                std::lock_guard<std::mutex> lock(mutex);

                if (!lazy.unwrapped.load()) {
                    lazy.unwrapped.store(materialize(nodes[index]));
                }
            };

            node.type = arena.addTV(Luau::Type{Luau::LazyType{std::move(resolve)}, true});
        }

        return node.type;
    }

    Luau::TypeId Instances::materialize(const std::shared_ptr<InstanceNode> &node) {
        const auto *base = Luau::get<Luau::ExternType>(node->base);

        Luau::ExternType external{base->name,
            {},
            node->base,
            base->metatable,
            {},
            node,
            base->definitionModuleName,
            base->definitionLocation};

        if (const auto *parent = Luau::lookupExternTypeProp(base, "Parent"); parent && parent->readTy) {
            external.props.emplace(
                "Parent",
                Luau::Property::create(node->parent ? reference(*node->parent) : nil, parent->writeTy)
            );
        }

        for (const auto *child : node->children) {
            if (has_property(node->base, child->name)) {
                continue;
            }

            const auto type = reference(*child);
            auto [property, inserted] = external.props.emplace(child->name, Luau::Property::readonly(type));

            if (!inserted) {
                const auto readable = property->second.readTy;

                if (!readable) {
                    throw std::logic_error("Instance child property is not readable.");
                }

                const auto alternatives = arena.addTV(Luau::Type{Luau::UnionType{{*readable, type}}, true});
                property->second = Luau::Property::readonly(alternatives);
            }
        }

        if (base->name == "DataModel") {
            for (const std::string name : {"Workspace", "workspace", "lighting", "RunService"}) {
                const auto *property = Luau::lookupExternTypeProp(&external, name);

                const auto *service = node->lookup(
                    InstanceQuery::Service,
                    name == "workspace"  ? "Workspace"
                    : name == "lighting" ? "Lighting"
                                         : name
                );

                if (property && property->readTy && service) {
                    auto specialized = *property;
                    specialized.readTy = reference(*service);
                    external.props.insert_or_assign(name, std::move(specialized));
                }
            }
        }

        auto type = arena.addTV(Luau::Type{std::move(external), true});
        Luau::asMutable(type)->documentationSymbol = node->base->documentationSymbol;

        return type;
    }

    void Instances::bind(Luau::GlobalTypes &globals, const Luau::ScopePtr &scope, std::optional<size_t> script) const {
        if (script && *script >= nodes.size()) {
            throw std::invalid_argument("Script index is outside its instance hierarchy.");
        }

        for (const auto &[query, name] : {
                 std::pair{InstanceQuery::Script, "script"},
                 std::pair{InstanceQuery::Game, "game"},
                 std::pair{InstanceQuery::Workspace, "workspace"},
             }) {
            if (const auto *node = select(query, script)) {
                Luau::addGlobalBinding(globals, scope, name, node->resolved(), "@roblox");
            }
        }
    }

    std::optional<std::string> Instances::global(InstanceQuery query, std::optional<size_t> script) const {
        const auto *node = select(query, script);

        return node ? std::optional<std::string>{node->identity} : std::nullopt;
    }

    std::optional<std::string>
    Instances::resolve(const std::string &context, InstanceQuery query, const std::string &name) const {
        const auto found = identities.find(context);

        if (found == identities.end()) {
            return std::nullopt;
        }

        const auto *node = found->second;

        if (query == InstanceQuery::Property && has_property(node->base, name)) {
            const auto *external = Luau::get<Luau::ExternType>(node->resolved());
            const auto property = external->props.find(name);

            const auto readable = property != external->props.end() ? property->second.readTy : std::nullopt;

            if (readable) {
                const auto *value = Luau::get<Luau::ExternType>(Luau::follow(*readable));

                if (const auto *instance = value ? metadata(*value) : nullptr) {
                    return instance->identity;
                }
            }

            return std::nullopt;
        }

        const auto *result = node->lookup(query, name);

        return result ? std::optional<std::string>{result->identity} : std::nullopt;
    }

    std::vector<std::string> Instances::children(const std::string &context) const {
        const auto found = identities.find(context);

        return found == identities.end() ? std::vector<std::string>{} : found->second->names();
    }

    const InstanceNode *Instances::select(InstanceQuery query, std::optional<size_t> script) const {
        if (query == InstanceQuery::Script) {
            return script && *script < nodes.size() ? nodes[*script].get() : nullptr;
        }

        if (nodes.empty()) {
            return nullptr;
        }

        const auto *root = nodes[0].get();

        if (query == InstanceQuery::Game && root->class_name() == "DataModel") {
            return root;
        }

        if (query == InstanceQuery::Workspace) {
            if (root->class_name() == "Workspace") {
                return root;
            }

            if (root->class_name() == "DataModel") {
                return root->lookup(InstanceQuery::Service, "Workspace");
            }
        }

        return nullptr;
    }

    std::vector<std::string> instance_children(const Luau::ExternType &type) {
        const auto *node = metadata(type);

        return node ? node->names() : std::vector<std::string>{};
    }

    std::vector<std::string> instance_ancestors(const Luau::ExternType &type) {
        std::vector<std::string> names;

        for (auto *node = metadata(type); node && node->parent; node = node->parent) {
            names.push_back(node->parent->name);
        }

        return names;
    }

    std::optional<Luau::TypeId> lookup_instance(Luau::TypeId type, InstanceQuery query, std::string_view name) {
        const auto *external = Luau::get<Luau::ExternType>(Luau::follow(type));
        const auto *node = external ? metadata(*external) : nullptr;
        const auto *found = node ? node->lookup(query, name) : nullptr;

        return found ? std::optional<Luau::TypeId>{found->resolved()} : std::nullopt;
    }
}
