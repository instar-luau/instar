#ifndef INSTAR_LOOKUPS
#define INSTAR_LOOKUPS

#include "Luau/GlobalTypes.h"
#include "catalog.hpp"

#include <memory>

namespace instar {
    void type_lookups(Luau::GlobalTypes &globals, const std::shared_ptr<const Catalog> &catalog);
}

#endif
