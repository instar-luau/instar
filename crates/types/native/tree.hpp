#ifndef INSTAR_TREE
#define INSTAR_TREE

#include "Luau/NotNull.h"
#include "Luau/Scope.h"
#include "Luau/TypeArena.h"
#include "Luau/TypeFwd.h"
#include "rust/cxx.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace instar {
    struct Instance;
    struct Node;

    enum class Relation : std::uint8_t { Child, Descendant, Ancestor, Service };

    class Tree {
    public:
        Tree(rust::Slice<const Instance> instances, const Luau::Scope &scope, Luau::BuiltinTypes &builtins);

        void bind(Luau::Scope &scope, std::size_t script);

        static std::optional<Luau::TypeId> find(Luau::TypeId origin, Relation relation, std::string_view name);

        static std::vector<std::string> names(const Luau::ExternType &origin, Relation relation);

    private:
        friend struct Node;

        Luau::TypeId type(const Node &node);
        Luau::TypeId reference(const Node &node);
        Luau::TypeId make(const Node &node);

        std::vector<std::shared_ptr<Node>> nodes;
        Luau::TypeArena arena;
        Luau::TypeId nil;
        std::mutex mutex;
    };
}

#endif
