#ifndef INSTAR_LUAU_NATIVE_CAPABILITIES
#define INSTAR_LUAU_NATIVE_CAPABILITIES

#include "Luau/GlobalTypes.h"
#include "Luau/Scope.h"
#include "rust/cxx.h"

#include <string>
#include <vector>

namespace instar::luau {
    struct Class;

    void apply(Luau::GlobalTypes &globals, rust::Slice<const Class> classes);
    void apply_palette(Luau::GlobalTypes &globals, rust::Slice<const rust::String> names);
    const std::vector<std::string> *palette(const Luau::Scope &scope);
}

#endif
