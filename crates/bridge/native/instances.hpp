#ifndef INSTAR_LUAU_NATIVE_INSTANCES
#define INSTAR_LUAU_NATIVE_INSTANCES

#include "Luau/GlobalTypes.h"
#include "Luau/Scope.h"
#include "Luau/TypeArena.h"
#include "rust/cxx.h"

#include <cstdint>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

namespace instar::luau {
    struct Instance;
    struct InstanceNode;

    enum class InstanceQuery : std::uint8_t {
        Game,
        Workspace,
        Script,
        Parent,
        Property,
        Child,
        Descendant,
        Service,
        Ancestor,
    };

    class Instances {
    public:
        Instances(
            const std::string &hierarchy, const Luau::ScopePtr &scope, rust::Slice<const Instance> instances,
            Luau::NotNull<Luau::BuiltinTypes> builtins
        );

        void bind(Luau::GlobalTypes &globals, const Luau::ScopePtr &scope, std::optional<size_t> script) const;
        std::optional<std::string> global(InstanceQuery query, std::optional<size_t> script) const;

        std::optional<std::string>
        resolve(const std::string &context, InstanceQuery query, const std::string &name) const;

        std::vector<std::string> children(const std::string &context) const;

    private:
        const InstanceNode *select(InstanceQuery query, std::optional<size_t> script) const;
        friend struct InstanceNode;
        Luau::TypeId reference(const InstanceNode &node);
        Luau::TypeId materialize(const std::shared_ptr<InstanceNode> &node);

        Luau::TypeId nil;
        std::mutex mutex;
        Luau::TypeArena arena;
        std::vector<std::shared_ptr<InstanceNode>> nodes;
        std::unordered_map<std::string_view, const InstanceNode *> identities;
    };

    std::optional<Luau::TypeId> lookup_instance(Luau::TypeId type, InstanceQuery query, std::string_view name);
    std::vector<std::string> instance_children(const Luau::ExternType &type);
    std::vector<std::string> instance_ancestors(const Luau::ExternType &type);
}

#endif
