#include "tree.hpp"

#include "Luau/BuiltinDefinitions.h"
#include "Luau/Type.h"
#include "Luau/TypeUtils.h"
#include "instar-types/src/bridge.rs.h"

#include <initializer_list>
#include <stdexcept>
#include <string>
#include <utility>

namespace instar {
    struct Node final : Luau::ClassUserData {
        std::string name;
        Luau::TypeId base;
        Tree *tree;
        std::size_t index;
        const Node *parent = nullptr;
        std::vector<const Node *> children;
        mutable Luau::TypeId reference = nullptr;

        const Luau::ExternType &declaration() const {
            return *Luau::get<Luau::ExternType>(base);
        }

        bool declares(const std::string &member) const {
            return Luau::lookupExternTypeProp(&declaration(), member) ||
                   Luau::hasTag(base, "instar.property." + member);
        }

        const Node *find(Relation relation, std::string_view target) const {
            switch (relation) {
            case Relation::Ancestor: {
                const auto *ancestor = parent;

                while (ancestor && ancestor->name != target) {
                    ancestor = ancestor->parent;
                }

                return ancestor;
            }

            case Relation::Descendant: {
                std::vector<const Node *> found;
                descend(target, found);

                return found.size() == 1 ? found.front() : nullptr;
            }

            case Relation::Child:
                return only([&](const Node &child) { return child.name == target; });

            case Relation::Service:
                return only([&](const Node &child) { return child.declaration().name == target; });
            }

            return nullptr;
        }

    private:
        template <typename Test> const Node *only(Test test) const {
            const Node *found = nullptr;

            for (const auto *child : children) {
                if (test(*child)) {
                    if (found) {
                        return nullptr;
                    }

                    found = child;
                }
            }

            return found;
        }

        void descend(std::string_view target, std::vector<const Node *> &found) const {
            const auto count = found.size();

            for (const auto *child : children) {
                if (child->name == target) {
                    found.push_back(child);
                }
            }

            if (found.size() == count) {
                for (const auto *child : children) {
                    child->descend(target, found);
                }
            }
        }
    };

    Tree::Tree(rust::Slice<const Instance> instances, const Luau::Scope &scope, Luau::BuiltinTypes &builtins)
        : nil(builtins.nilType) {
        const auto root = scope.lookupType("Instance");

        if (!root) {
            throw std::invalid_argument("Roblox declarations have no class `Instance`.");
        }

        const auto instance = Luau::follow(root->type);
        const auto *base = Luau::get<Luau::ExternType>(instance);

        nodes.reserve(instances.size());

        for (const auto &described : instances) {
            const auto declared = scope.lookupType(std::string(described.class_name));
            const auto type = declared ? Luau::follow(declared->type) : instance;
            const auto *external = Luau::get<Luau::ExternType>(type);

            auto node = std::make_shared<Node>();
            node->name = std::string(described.name);
            node->base = external && Luau::isSubclass(external, base) ? type : instance;
            node->tree = this;
            node->index = nodes.size();

            if (node->index != 0) {
                auto &parent = nodes.at(described.parent);
                node->parent = parent.get();
                parent->children.push_back(node.get());
            }

            nodes.push_back(std::move(node));
        }
    }

    void Tree::bind(Luau::Scope &scope, std::size_t script) {
        const auto bind = [&](const char *name, const Node *node) {
            if (node) {
                scope.bindings[Luau::AstName(name)] =
                    Luau::Binding{type(*node), {}, false, {}, std::string("@roblox/global/") + name};
            }
        };

        const auto &root = *nodes.front();
        const auto &name = root.declaration().name;
        const bool is_game = name == "DataModel";

        bind("script", nodes.at(script).get());
        bind("game", is_game ? &root : nullptr);

        bind("workspace", is_game ? root.find(Relation::Service, "Workspace") : name == "Workspace" ? &root : nullptr);
    }

    std::optional<Luau::TypeId> Tree::find(Luau::TypeId origin, Relation relation, std::string_view name) {
        const auto *external = Luau::get<Luau::ExternType>(Luau::follow(origin));
        const auto *node = external ? dynamic_cast<const Node *>(external->userData.get()) : nullptr;
        const auto *found = node ? node->find(relation, name) : nullptr;

        return found ? std::optional(found->tree->type(*found)) : std::nullopt;
    }

    std::vector<std::string> Tree::names(const Luau::ExternType &origin, Relation relation) {
        const auto *node = dynamic_cast<const Node *>(origin.userData.get());
        std::vector<std::string> names;

        if (node && relation == Relation::Ancestor) {
            for (const auto *ancestor = node->parent; ancestor; ancestor = ancestor->parent) {
                names.push_back(ancestor->name);
            }
        } else if (node) {
            for (const auto *child : node->children) {
                names.push_back(child->name);
            }
        }

        return names;
    }

    Luau::TypeId Tree::type(const Node &node) {
        Luau::TypeId found;

        {
            const std::lock_guard<std::mutex> lock(mutex);
            found = reference(node);
        }

        return Luau::follow(found);
    }

    Luau::TypeId Tree::reference(const Node &node) {
        if (!node.reference) {
            node.reference = arena.addTV(
                Luau::Type{Luau::LazyType{[&node](Luau::LazyType &lazy) {
                               const std::lock_guard<std::mutex> lock(node.tree->mutex);

                               if (!lazy.unwrapped.load()) {
                                   lazy.unwrapped.store(node.tree->make(node));
                               }
                           }},
                    true}
            );
        }

        return node.reference;
    }

    Luau::TypeId Tree::make(const Node &node) {
        const auto &base = node.declaration();

        Luau::ExternType external{base.name,
            {},
            node.base,
            base.metatable,
            {},
            nodes[node.index],
            base.definitionModuleName,
            base.definitionLocation};

        const auto *parent = Luau::lookupExternTypeProp(&base, "Parent");

        if (parent && parent->readTy && (node.parent || base.name == "DataModel")) {
            external.props.emplace(
                "Parent",
                Luau::Property::create(node.parent ? reference(*node.parent) : nil, parent->writeTy)
            );
        }

        for (const auto *child : node.children) {
            if (node.declares(child->name)) {
                continue;
            }

            const auto type = reference(*child);
            const auto [property, is_new] = external.props.emplace(child->name, Luau::Property::readonly(type));

            if (!is_new) {
                const auto either = Luau::UnionType{{property->second.readTy.value_or(type), type}};
                property->second = Luau::Property::readonly(arena.addTV(Luau::Type{either, true}));
            }
        }

        if (base.name == "DataModel") {
            for (const auto &[member, service] : {
                     std::pair{"Workspace", "Workspace"},
                     std::pair{"workspace", "Workspace"},
                     std::pair{"lighting", "Lighting"},
                     std::pair{"RunService", "RunService"},
                 }) {
                const auto *declared = Luau::lookupExternTypeProp(&base, member);
                const auto *found = node.find(Relation::Service, service);

                if (declared && declared->readTy && found) {
                    auto property = *declared;
                    property.readTy = reference(*found);
                    external.props.insert_or_assign(member, std::move(property));
                }
            }
        }

        const auto type = arena.addTV(Luau::Type{std::move(external), true});
        Luau::asMutable(type)->documentationSymbol = node.base->documentationSymbol;

        return type;
    }
}
