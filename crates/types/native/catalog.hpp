#ifndef INSTAR_CATALOG
#define INSTAR_CATALOG

#include "Luau/GlobalTypes.h"
#include "Luau/TypeFwd.h"
#include "rust/cxx.h"

#include <memory>
#include <string>
#include <unordered_map>

namespace instar {
    struct Class;
    struct Deprecation;
    struct Restriction;

    struct Entry {
        Luau::TypeId type;
        bool is_service;
        bool is_creatable;
    };

    using Catalog = std::unordered_map<std::string, Entry>;

    std::shared_ptr<const Catalog> permit(Luau::GlobalTypes &globals, rust::Slice<const Class> classes);

    void deprecate(Luau::GlobalTypes &globals, rust::Slice<const Deprecation> deprecations);

    void restrict_sides(Luau::GlobalTypes &globals, rust::Slice<const Restriction> restrictions);
}

#endif
